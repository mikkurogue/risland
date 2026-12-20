//! A notification daemon: risland serves org.freedesktop.Notifications.
//!
//! If another daemon (swaync, mako, dunst) holds the name, risland queues for
//! it and takes over as soon as that daemon exits.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Mutex, mpsc};
use std::time::{Duration, Instant};

use async_channel::Sender;
use zbus::blocking::Connection;
use zbus::fdo::{RequestNameFlags, RequestNameReply};
use zbus::zvariant::{OwnedValue, Value};

use crate::event::{Event, IconData, Notification};
use crate::sources::dbus_value::{as_bool, as_bytes, as_i64, as_str, fields};

const NAME: &str = "org.freedesktop.Notifications";
const PATH: &str = "/org/freedesktop/Notifications";
/// Larger embedded images are ignored rather than uploaded.
const MAX_IMAGE_PIXELS: i64 = 1024 * 1024;

/// Why a notification closed, as the spec numbers it.
#[derive(Debug, Clone, Copy)]
pub enum CloseReason {
    Expired = 1,
    Dismissed = 2,
}

enum Signal {
    Closed(u32, u32),
    Action(u32, String),
    /// Give up the daemon's name and close the connection.
    Stop,
}

/// Tells clients what happened to their notifications.
#[derive(Clone)]
pub struct Notifications {
    signals: mpsc::Sender<Signal>,
}

impl Notifications {
    pub fn closed(&self, id: u32, reason: CloseReason) {
        let _ = self.signals.send(Signal::Closed(id, reason as u32));
    }

    /// The user picked `key`; the notification then closes as dismissed.
    pub fn invoke(&self, id: u32, key: &str) {
        let _ = self.signals.send(Signal::Action(id, key.to_owned()));
        self.closed(id, CloseReason::Dismissed);
    }

    /// Stops being the notification daemon, so another one can take over.
    pub fn stop(&self) {
        let _ = self.signals.send(Signal::Stop);
    }
}

struct Server {
    tx: Sender<Event>,
    next_id: AtomicU32,
    signals: Mutex<mpsc::Sender<Signal>>,
}

#[zbus::interface(name = "org.freedesktop.Notifications")]
impl Server {
    fn get_capabilities(&self) -> Vec<String> {
        ["body", "actions", "icon-static", "persistence"]
            .map(str::to_owned)
            .to_vec()
    }

    // The argument list is fixed by the specification, and the interface
    // macro hands over owned values.
    #[allow(clippy::too_many_arguments, clippy::needless_pass_by_value)]
    fn notify(
        &self,
        app_name: String,
        replaces_id: u32,
        app_icon: String,
        summary: String,
        body: String,
        actions: Vec<String>,
        hints: HashMap<String, OwnedValue>,
        expire_timeout: i32,
    ) -> u32 {
        let id = if replaces_id > 0 {
            replaces_id
        } else {
            // Ids start at 1; 0 means "no notification" to clients.
            self.next_id.fetch_add(1, Ordering::Relaxed).max(1)
        };
        let hint = |key: &str| hints.get(key).map(|v| &**v);
        let urgency = hint("urgency")
            .and_then(as_i64)
            .and_then(|u| u8::try_from(u).ok())
            .unwrap_or(1)
            .min(2);
        let icon = hint("image-data")
            .or_else(|| hint("image_data"))
            .and_then(image_data)
            .or_else(|| {
                let path = hint("image-path")
                    .or_else(|| hint("image_path"))
                    .and_then(as_str);
                path.and_then(|p| crate::icon_theme::lookup(p, &[]))
                    .map(IconData::File)
            })
            .or_else(|| crate::icon_theme::lookup(&app_icon, &[]).map(IconData::File))
            .or_else(|| hint("icon_data").and_then(image_data))
            .map(crate::icon_theme::shrink);
        // 0 asks for "never" and -1 for the server's default; the island
        // decides both, from the config.
        let timeout = u64::try_from(expire_timeout)
            .ok()
            .filter(|&ms| ms > 0)
            .map(Duration::from_millis);
        let notification = Notification {
            id,
            app_name,
            summary: strip_markup(&summary),
            body: strip_markup(&body),
            icon,
            actions: actions
                .as_chunks::<2>()
                .0
                .iter()
                .map(|[key, label]| (key.clone(), label.clone()))
                .collect(),
            urgency,
            timeout,
            received: Instant::now(),
        };
        let _ = self.tx.try_send(Event::Notification(notification));
        id
    }

    fn close_notification(&self, id: u32) {
        let _ = self.tx.try_send(Event::NotificationClosed(id));
        if let Ok(signals) = self.signals.lock() {
            // 3: closed by a call to CloseNotification.
            let _ = signals.send(Signal::Closed(id, 3));
        }
    }

    fn get_server_information(&self) -> (String, String, String, String) {
        (
            "risland".to_owned(),
            "risland".to_owned(),
            env!("CARGO_PKG_VERSION").to_owned(),
            "1.2".to_owned(),
        )
    }
}

/// Serves the notification interface. The name is taken now if it is free,
/// or as soon as the current owner lets go of it.
pub fn start(tx: Sender<Event>) -> Option<Notifications> {
    let (signals_tx, signals_rx) = mpsc::channel();
    let server = Server {
        tx,
        next_id: AtomicU32::new(1),
        signals: Mutex::new(signals_tx.clone()),
    };
    let conn = zbus::blocking::connection::Builder::session()
        .and_then(|b| b.serve_at(PATH, server))
        .and_then(zbus::blocking::connection::Builder::build);
    let conn = match conn {
        Ok(conn) => conn,
        Err(e) => {
            eprintln!("risland: cannot serve notifications: {e}");
            return None;
        }
    };
    // No DoNotQueue: if the name is taken we wait in line for it.
    match conn.request_name_with_flags(NAME, RequestNameFlags::AllowReplacement.into()) {
        Ok(RequestNameReply::PrimaryOwner | RequestNameReply::AlreadyOwner) => {}
        Ok(_) => eprintln!(
            "risland: another notification daemon is running; \
             risland takes over when it exits"
        ),
        Err(e) => {
            eprintln!("risland: cannot claim {NAME}: {e}");
            return None;
        }
    }
    crate::util::spawn("risland-notify-signals", move || {
        emit_signals(&conn, &signals_rx)
    });
    Some(Notifications {
        signals: signals_tx,
    })
}

fn emit_signals(conn: &Connection, rx: &mpsc::Receiver<Signal>) {
    for signal in rx {
        let result = match signal {
            Signal::Closed(id, reason) => conn.emit_signal(
                None::<&str>,
                PATH,
                NAME,
                "NotificationClosed",
                &(id, reason),
            ),
            Signal::Action(id, key) => conn.emit_signal(
                None::<&str>,
                PATH,
                NAME,
                "ActionInvoked",
                &(id, key.as_str()),
            ),
            Signal::Stop => {
                if let Err(e) = conn.release_name(NAME) {
                    eprintln!("risland: cannot release {NAME}: {e}");
                }
                // Returning drops the connection, and the server with it.
                return;
            }
        };
        if let Err(e) = result {
            eprintln!("risland: notification signal failed: {e}");
        }
    }
}

/// Decodes an `(iiibiiay)` image hint into RGBA.
fn image_data(v: &Value<'_>) -> Option<IconData> {
    let f = fields(v)?;
    if f.len() != 7 {
        return None;
    }
    let width = as_i64(&f[0])?;
    let height = as_i64(&f[1])?;
    let stride = usize::try_from(as_i64(&f[2])?).ok()?;
    let alpha = as_bool(&f[3])?;
    let channels = usize::try_from(as_i64(&f[5])?).ok()?;
    let data = as_bytes(&f[6])?;
    if width <= 0 || height <= 0 || width * height > MAX_IMAGE_PIXELS || as_i64(&f[4])? != 8 {
        return None;
    }
    if channels != if alpha { 4 } else { 3 } {
        return None;
    }
    let (w, h) = (usize::try_from(width).ok()?, usize::try_from(height).ok()?);
    let mut rgba = Vec::with_capacity(w * h * 4);
    for y in 0..h {
        for x in 0..w {
            let at = y * stride + x * channels;
            let px = data.get(at..at + channels)?;
            rgba.extend_from_slice(&[px[0], px[1], px[2], if alpha { px[3] } else { 255 }]);
        }
    }
    Some(IconData::Rgba {
        width: u32::try_from(w).ok()?,
        height: u32::try_from(h).ok()?,
        rgba: std::sync::Arc::from(rgba),
    })
}

/// Plain text from a body that may carry the spec's small markup subset.
pub fn strip_markup(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(start) = rest.find('<') {
        out.push_str(&rest[..start]);
        let after = &rest[start..];
        match after.find('>') {
            Some(end) => {
                let tag = after[1..end].trim_start_matches('/').to_ascii_lowercase();
                let name = tag.split(|c: char| c.is_whitespace() || c == '/').next();
                match name {
                    Some("b" | "i" | "u" | "a" | "img" | "span" | "p") => {}
                    Some("br") => out.push('\n'),
                    // Not a tag we know: keep it as text.
                    _ => out.push_str(&after[..=end]),
                }
                rest = &after[end + 1..];
            }
            None => {
                out.push_str(after);
                rest = "";
            }
        }
    }
    out.push_str(rest);
    decode_entities(&out)
}

fn decode_entities(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(start) = rest.find('&') {
        out.push_str(&rest[..start]);
        let after = &rest[start..];
        let decoded = after.find(';').filter(|&end| end <= 10).and_then(|end| {
            let entity = &after[1..end];
            let ch = match entity {
                "amp" => Some('&'),
                "lt" => Some('<'),
                "gt" => Some('>'),
                "quot" => Some('"'),
                "apos" => Some('\''),
                _ => entity
                    .strip_prefix("#x")
                    .and_then(|h| u32::from_str_radix(h, 16).ok())
                    .or_else(|| entity.strip_prefix('#').and_then(|d| d.parse().ok()))
                    .and_then(char::from_u32),
            };
            ch.map(|c| (c, end))
        });
        match decoded {
            Some((c, end)) => {
                out.push(c);
                rest = &after[end + 1..];
            }
            None => {
                out.push('&');
                rest = &after[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use zbus::zvariant::{StructureBuilder, Value};

    use super::{image_data, strip_markup};
    use crate::event::IconData;

    #[test]
    fn strips_markup_and_entities() {
        assert_eq!(
            strip_markup("<b>Hi</b> &amp; <i>bye</i>"),
            "Hi & bye",
            "tags"
        );
        assert_eq!(strip_markup("a<br/>b"), "a\nb", "line break");
        assert_eq!(
            strip_markup("1 < 2 &#65; &bogus"),
            "1 < 2 A &bogus",
            "loose text"
        );
        assert_eq!(strip_markup("<a href=\"x\">link</a>"), "link", "links");
    }

    #[test]
    fn decodes_rgb_image_hints() {
        // 2x1 RGB image with a padded row stride of 8.
        let data: Vec<u8> = vec![255, 0, 0, 0, 255, 0, 9, 9];
        let v = Value::from(
            StructureBuilder::new()
                .add_field(2_i32)
                .add_field(1_i32)
                .add_field(8_i32)
                .add_field(false)
                .add_field(8_i32)
                .add_field(3_i32)
                .add_field(data)
                .build()
                .expect("valid structure"),
        );
        let Some(IconData::Rgba {
            width,
            height,
            rgba,
        }) = image_data(&v)
        else {
            panic!("image hint should decode");
        };
        assert_eq!((width, height), (2, 1), "size");
        assert_eq!(&*rgba, [255, 0, 0, 255, 0, 255, 0, 255], "pixels");
    }
}
