//! The system tray: a StatusNotifierItem host, with menus over dbusmenu.
//!
//! If no StatusNotifierWatcher runs, risland becomes the watcher. If one runs
//! (Waybar has its own), risland registers as a host with it, and queues for
//! the watcher name so it takes over if that watcher goes away. XEmbed icons
//! appear too when `xembedsniproxy` runs, as it turns them into items.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, mpsc};
use std::time::Duration;

use async_channel::Sender;
use zbus::blocking::{Connection, MessageIterator};
use zbus::fdo::{RequestNameFlags, RequestNameReply};
use zbus::message::{Header, Type as MessageType};
use zbus::zvariant::{OwnedValue, Value};
use zbus::{MatchRule, OwnedMatchRule};

use crate::event::{Event, IconData, MenuEntry, TrayItem};
use crate::sources::dbus_value::{as_bool, as_bytes, as_i64, as_str, dict_get, fields, items};

const WATCHER_NAME: &str = "org.kde.StatusNotifierWatcher";
const WATCHER_PATH: &str = "/StatusNotifierWatcher";
const ITEM_IFACE: &str = "org.kde.StatusNotifierItem";
const MENU_IFACE: &str = "com.canonical.dbusmenu";
const DEFAULT_ITEM_PATH: &str = "/StatusNotifierItem";
const CALL_TIMEOUT: Duration = Duration::from_secs(2);
/// Item signals come in bursts (icon and status together); wait them out.
const SETTLE: Duration = Duration::from_millis(50);

/// What the island asks of the tray.
#[derive(Debug)]
pub enum Command {
    Activate(String),
    SecondaryActivate(String),
    OpenMenu(String),
    MenuClick { key: String, id: i32 },
}

enum Msg {
    Register(String),
    Unregister(String),
    ItemsChanged,
    NameGone(String),
    BecameWatcher,
    Command(Command),
}

/// Sends commands to the tray worker.
#[derive(Clone)]
pub struct Tray {
    tx: mpsc::Sender<Msg>,
}

impl Tray {
    pub fn send(&self, command: Command) {
        let _ = self.tx.send(Msg::Command(command));
    }
}

/// The watcher interface, served for when risland owns the watcher name.
struct Watcher {
    items: Arc<Mutex<Vec<String>>>,
    tx: Mutex<mpsc::Sender<Msg>>,
}

#[zbus::interface(name = "org.kde.StatusNotifierWatcher")]
impl Watcher {
    // The interface macro hands the header over by value.
    #[allow(clippy::needless_pass_by_value)]
    fn register_status_notifier_item(&self, service: String, #[zbus(header)] header: Header<'_>) {
        let sender = header.sender().map(ToString::to_string).unwrap_or_default();
        // Ayatana items pass their object path; KDE items pass a bus name.
        let key = if service.starts_with('/') {
            format!("{sender}{service}")
        } else {
            service
        };
        if let Ok(tx) = self.tx.lock() {
            let _ = tx.send(Msg::Register(key));
        }
    }

    fn register_status_notifier_host(&self, _service: String) {}

    #[zbus(property)]
    fn registered_status_notifier_items(&self) -> Vec<String> {
        self.items.lock().map(|i| i.clone()).unwrap_or_default()
    }

    #[zbus(property)]
    fn is_status_notifier_host_registered(&self) -> bool {
        true
    }

    #[zbus(property)]
    fn protocol_version(&self) -> i32 {
        0
    }
}

/// Splits `busname/path` into its parts; a bare bus name gets the default path.
fn split_key(key: &str) -> (&str, &str) {
    match key.find('/') {
        Some(i) => (&key[..i], &key[i..]),
        None => (key, DEFAULT_ITEM_PATH),
    }
}

fn normalize_key(key: &str) -> String {
    let (bus, path) = split_key(key);
    format!("{bus}{path}")
}

pub fn start(events: Sender<Event>) -> Option<Tray> {
    let (tx, rx) = mpsc::channel();
    let registered = Arc::new(Mutex::new(Vec::new()));
    let watcher = Watcher {
        items: Arc::clone(&registered),
        tx: Mutex::new(tx.clone()),
    };
    let conn = zbus::blocking::connection::Builder::session()
        .and_then(|b| b.serve_at(WATCHER_PATH, watcher))
        .map(|b| b.method_timeout(CALL_TIMEOUT))
        .and_then(zbus::blocking::connection::Builder::build);
    let conn = match conn {
        Ok(conn) => conn,
        Err(e) => {
            eprintln!("risland: tray disabled, no session bus: {e}");
            return None;
        }
    };

    // Signals that change the item list or an item's look.
    let rules = [
        MatchRule::builder()
            .msg_type(MessageType::Signal)
            .interface(WATCHER_NAME)
            .map(|b| (b.build().to_owned(), Kind::WatcherSignal)),
        MatchRule::builder()
            .msg_type(MessageType::Signal)
            .interface(ITEM_IFACE)
            .map(|b| (b.build().to_owned(), Kind::ItemSignal)),
        MatchRule::builder()
            .msg_type(MessageType::Signal)
            .sender("org.freedesktop.DBus")
            .and_then(|b| b.member("NameOwnerChanged"))
            .map(|b| (b.build().to_owned(), Kind::NameOwnerChanged)),
        MatchRule::builder()
            .msg_type(MessageType::Signal)
            .sender("org.freedesktop.DBus")
            .and_then(|b| b.member("NameAcquired"))
            .map(|b| (b.build().to_owned(), Kind::NameAcquired)),
    ];
    for rule in rules {
        match rule {
            Ok((rule, kind)) => listen(&conn, rule.into(), kind, tx.clone()),
            Err(e) => eprintln!("risland: bad tray match rule: {e}"),
        }
    }

    // Become the watcher, or wait in line for it and use the current one.
    let owner =
        conn.request_name_with_flags(WATCHER_NAME, RequestNameFlags::AllowReplacement.into());
    let is_watcher = matches!(
        owner,
        Ok(RequestNameReply::PrimaryOwner | RequestNameReply::AlreadyOwner)
    );
    if !is_watcher {
        register_with_watcher(&conn, &tx);
    }

    let worker_tx = tx.clone();
    crate::util::spawn("risland-tray", move || {
        let mut worker = Worker {
            conn,
            events,
            registered,
            is_watcher,
            items: Vec::new(),
        };
        worker.run(&rx);
        drop(worker_tx);
    });
    Some(Tray { tx })
}

#[derive(Clone, Copy)]
enum Kind {
    WatcherSignal,
    ItemSignal,
    NameOwnerChanged,
    NameAcquired,
}

fn listen(conn: &Connection, rule: OwnedMatchRule, kind: Kind, tx: mpsc::Sender<Msg>) {
    let iter = match MessageIterator::for_match_rule(rule, conn, Some(256)) {
        Ok(iter) => iter,
        Err(e) => {
            eprintln!("risland: cannot watch tray signals: {e}");
            return;
        }
    };
    crate::util::spawn("risland-tray-signals", move || {
        for msg in iter {
            let Ok(msg) = msg else { return };
            let header = msg.header();
            let member = header
                .member()
                .map(|m| m.as_str().to_owned())
                .unwrap_or_default();
            let body = msg.body();
            let out = match kind {
                Kind::WatcherSignal => match member.as_str() {
                    "StatusNotifierItemRegistered" => {
                        body.deserialize::<String>().ok().map(Msg::Register)
                    }
                    "StatusNotifierItemUnregistered" => {
                        body.deserialize::<String>().ok().map(Msg::Unregister)
                    }
                    _ => None,
                },
                Kind::ItemSignal => Some(Msg::ItemsChanged),
                Kind::NameOwnerChanged => body
                    .deserialize::<(String, String, String)>()
                    .ok()
                    .filter(|(_, _, new_owner)| new_owner.is_empty())
                    .map(|(name, _, _)| Msg::NameGone(name)),
                Kind::NameAcquired => body
                    .deserialize::<String>()
                    .ok()
                    .filter(|name| name == WATCHER_NAME)
                    .map(|_| Msg::BecameWatcher),
            };
            if let Some(out) = out
                && tx.send(out).is_err()
            {
                return;
            }
        }
    });
}

/// Registers as a host with another watcher and adopts its items.
fn register_with_watcher(conn: &Connection, tx: &mpsc::Sender<Msg>) {
    let host = format!("org.kde.StatusNotifierHost-{}", std::process::id());
    let _ = conn.request_name(host.as_str());
    let _ = conn.call_method(
        Some(WATCHER_NAME),
        WATCHER_PATH,
        Some(WATCHER_NAME),
        "RegisterStatusNotifierHost",
        &(host.as_str(),),
    );
    let items: Option<Vec<String>> = conn
        .call_method(
            Some(WATCHER_NAME),
            WATCHER_PATH,
            Some("org.freedesktop.DBus.Properties"),
            "Get",
            &(WATCHER_NAME, "RegisteredStatusNotifierItems"),
        )
        .ok()
        .and_then(|reply| reply.body().deserialize::<OwnedValue>().ok())
        .map(|v| {
            items(&v)
                .iter()
                .filter_map(as_str)
                .map(str::to_owned)
                .collect()
        });
    for key in items.unwrap_or_default() {
        let _ = tx.send(Msg::Register(key));
    }
}

struct Worker {
    conn: Connection,
    events: Sender<Event>,
    /// The keys served as our watcher's `RegisteredStatusNotifierItems`.
    registered: Arc<Mutex<Vec<String>>>,
    is_watcher: bool,
    items: Vec<TrayItem>,
}

impl Worker {
    fn run(&mut self, rx: &mpsc::Receiver<Msg>) {
        while let Ok(first) = rx.recv() {
            // Gather the whole burst, then refresh once.
            std::thread::sleep(SETTLE);
            let mut dirty = false;
            for msg in std::iter::once(first).chain(rx.try_iter()) {
                dirty |= self.handle(msg);
            }
            if dirty {
                self.refresh_all();
                if self
                    .events
                    .send_blocking(Event::Tray(self.items.clone()))
                    .is_err()
                {
                    return;
                }
            }
        }
    }

    /// Applies one message. Returns whether the items need refreshing.
    fn handle(&mut self, msg: Msg) -> bool {
        match msg {
            Msg::Register(key) => {
                let key = normalize_key(&key);
                if self.items.iter().any(|i| i.key == key) {
                    return false;
                }
                if self.is_watcher {
                    self.emit_watcher("StatusNotifierItemRegistered", &key);
                }
                self.items.push(TrayItem {
                    key,
                    title: String::new(),
                    icon: None,
                    has_menu: false,
                    item_is_menu: false,
                    needs_attention: false,
                    passive: true,
                });
                true
            }
            Msg::Unregister(key) => self.remove(|i| i.key == normalize_key(&key)),
            Msg::NameGone(name) => self.remove(|i| split_key(&i.key).0 == name),
            Msg::ItemsChanged => true,
            Msg::BecameWatcher => {
                // Items re-register with the new watcher; keep the current ones meanwhile.
                self.is_watcher = true;
                false
            }
            Msg::Command(command) => {
                self.command(command);
                false
            }
        }
    }

    fn remove(&mut self, gone: impl Fn(&TrayItem) -> bool) -> bool {
        let before = self.items.len();
        let removed: Vec<String> = self
            .items
            .iter()
            .filter(|i| gone(i))
            .map(|i| i.key.clone())
            .collect();
        self.items.retain(|i| !gone(i));
        if self.is_watcher {
            for key in &removed {
                self.emit_watcher("StatusNotifierItemUnregistered", key);
            }
        }
        self.items.len() != before
    }

    fn emit_watcher(&self, signal: &str, key: &str) {
        if let Ok(mut registered) = self.registered.lock() {
            registered.retain(|k| k != key);
            if signal == "StatusNotifierItemRegistered" {
                registered.push(key.to_owned());
            }
        }
        let _ = self
            .conn
            .emit_signal(None::<&str>, WATCHER_PATH, WATCHER_NAME, signal, &(key,));
    }

    /// Re-reads every item's properties. An item that does not answer keeps
    /// its last state; it leaves when its bus name does.
    fn refresh_all(&mut self) {
        for item in &mut self.items {
            if let Some(fresh) = read_item(&self.conn, &item.key) {
                *item = fresh;
            }
        }
    }

    fn command(&mut self, command: Command) {
        match command {
            Command::Activate(key) => {
                let item_is_menu = self.items.iter().any(|i| i.key == key && i.item_is_menu);
                if item_is_menu || self.call_item(&key, "Activate").is_err() {
                    self.open_menu(&key);
                }
            }
            Command::SecondaryActivate(key) => {
                let _ = self.call_item(&key, "SecondaryActivate");
            }
            Command::OpenMenu(key) => self.open_menu(&key),
            Command::MenuClick { key, id } => {
                let Some(menu) = self.menu_path(&key) else {
                    return;
                };
                let (bus, _) = split_key(&key);
                let result = self.conn.call_method(
                    Some(bus),
                    menu.as_str(),
                    Some(MENU_IFACE),
                    "Event",
                    &(id, "clicked", Value::from(0_i32), 0_u32),
                );
                if let Err(e) = result {
                    eprintln!("risland: tray menu click failed: {e}");
                }
            }
        }
    }

    fn call_item(&self, key: &str, method: &str) -> zbus::Result<()> {
        let (bus, path) = split_key(key);
        self.conn
            .call_method(Some(bus), path, Some(ITEM_IFACE), method, &(0_i32, 0_i32))
            .map(drop)
    }

    fn menu_path(&self, key: &str) -> Option<String> {
        let (bus, path) = split_key(key);
        let reply = self
            .conn
            .call_method(
                Some(bus),
                path,
                Some("org.freedesktop.DBus.Properties"),
                "Get",
                &(ITEM_IFACE, "Menu"),
            )
            .ok()?;
        let value: OwnedValue = reply.body().deserialize().ok()?;
        as_str(&value).filter(|p| p.len() > 1).map(str::to_owned)
    }

    fn open_menu(&self, key: &str) {
        let Some(menu) = self.menu_path(key) else {
            // No exported menu: let the item show its own.
            let _ = self.call_item(key, "ContextMenu");
            return;
        };
        let (bus, _) = split_key(key);
        let _ = self.conn.call_method(
            Some(bus),
            menu.as_str(),
            Some(MENU_IFACE),
            "AboutToShow",
            &(0_i32,),
        );
        type RawMenuNode = (i32, HashMap<String, OwnedValue>, Vec<OwnedValue>);

        let layout = self
            .conn
            .call_method(
                Some(bus),
                menu.as_str(),
                Some(MENU_IFACE),
                "GetLayout",
                &(0_i32, -1_i32, Vec::<&str>::new()),
            )
            .and_then(|reply| reply.body().deserialize::<(u32, RawMenuNode)>());
        let entries = match layout {
            Ok((_, (_, _, children))) => children.iter().filter_map(|c| menu_entry(c)).collect(),
            Err(e) => {
                eprintln!("risland: cannot read tray menu: {e}");
                return;
            }
        };
        let title = self
            .items
            .iter()
            .find(|i| i.key == key)
            .map(|i| i.title.clone())
            .unwrap_or_default();
        let _ = self.events.send_blocking(Event::TrayMenu {
            key: key.to_owned(),
            title,
            entries,
        });
    }
}

fn read_item(conn: &Connection, key: &str) -> Option<TrayItem> {
    let (bus, path) = split_key(key);
    let props: HashMap<String, OwnedValue> = conn
        .call_method(
            Some(bus),
            path,
            Some("org.freedesktop.DBus.Properties"),
            "GetAll",
            &(ITEM_IFACE,),
        )
        .and_then(|reply| reply.body().deserialize())
        .ok()?;
    let prop = |name: &str| props.get(name).map(|v| &**v);
    let text = |name: &str| prop(name).and_then(as_str).unwrap_or_default().to_owned();

    let status = text("Status");
    let needs_attention = status == "NeedsAttention";
    let theme_path: Vec<std::path::PathBuf> = prop("IconThemePath")
        .and_then(as_str)
        .filter(|p| !p.is_empty())
        .map(|p| vec![p.into()])
        .unwrap_or_default();
    let icon_from = |name_prop: &str, pixmap_prop: &str| {
        prop(name_prop)
            .and_then(as_str)
            .and_then(|name| crate::icon_theme::lookup(name, &theme_path))
            .map(IconData::File)
            .or_else(|| prop(pixmap_prop).and_then(best_pixmap))
    };
    let icon = if needs_attention {
        icon_from("AttentionIconName", "AttentionIconPixmap")
    } else {
        None
    }
    .or_else(|| icon_from("IconName", "IconPixmap"))
    .map(crate::icon_theme::shrink);

    let title = [text("Title"), text("Id")]
        .into_iter()
        .find(|t| !t.is_empty())
        .unwrap_or_else(|| bus.to_owned());
    Some(TrayItem {
        key: key.to_owned(),
        title,
        icon,
        has_menu: prop("Menu").and_then(as_str).is_some_and(|p| p.len() > 1),
        item_is_menu: prop("ItemIsMenu").and_then(as_bool).unwrap_or(false),
        needs_attention,
        // Passive items ask hosts to hide them until they become active.
        passive: status == "Passive",
    })
}

/// The pixmap closest to 64 px from an `a(iiay)` list, as RGBA.
fn best_pixmap(v: &Value<'_>) -> Option<IconData> {
    let candidates = items(v).iter().filter_map(|p| {
        let f = fields(p)?;
        let w = u32::try_from(as_i64(f.first()?)?).ok()?;
        let h = u32::try_from(as_i64(f.get(1)?)?).ok()?;
        let data = as_bytes(f.get(2)?)?;
        let len = usize::try_from(u64::from(w) * u64::from(h) * 4).ok()?;
        (w > 0 && h > 0 && data.len() >= len).then_some((w, h, data))
    });
    let (w, h, argb) = candidates.min_by_key(|(w, _, _)| w.abs_diff(64))?;
    // ARGB32 in network byte order: A, R, G, B.
    let rgba: Vec<u8> = argb
        .as_chunks::<4>()
        .0
        .iter()
        .take((w * h) as usize)
        .flat_map(|[a, r, g, b]| [*r, *g, *b, *a])
        .collect();
    Some(IconData::Rgba {
        width: w,
        height: h,
        rgba: Arc::from(rgba),
    })
}

/// Parses one `(ia{sv}av)` dbusmenu node and its visible children.
fn menu_entry(v: &Value<'_>) -> Option<MenuEntry> {
    let f = fields(v)?;
    let id = i32::try_from(as_i64(f.first()?)?).ok()?;
    let props = f.get(1)?;
    let prop = |name: &str| dict_get(props, name);
    if prop("visible").and_then(as_bool) == Some(false) {
        return None;
    }
    let label = prop("label")
        .and_then(as_str)
        .map(strip_mnemonic)
        .unwrap_or_default();
    let toggle = prop("toggle-type")
        .and_then(as_str)
        .filter(|t| matches!(*t, "checkmark" | "radio"))
        .map(|_| prop("toggle-state").and_then(as_i64) == Some(1));
    Some(MenuEntry {
        id,
        label,
        enabled: prop("enabled").and_then(as_bool).unwrap_or(true),
        separator: prop("type").and_then(as_str) == Some("separator"),
        toggle,
        children: f
            .get(2)
            .map(|c| items(c).iter().filter_map(menu_entry).collect())
            .unwrap_or_default(),
    })
}

/// `_File` becomes `File`; `__` stays a literal underscore.
fn strip_mnemonic(label: &str) -> String {
    let mut out = String::with_capacity(label.len());
    let mut chars = label.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '_' {
            if chars.peek() == Some(&'_') {
                out.push('_');
                chars.next();
            }
        } else {
            out.push(c);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use zbus::zvariant::{StructureBuilder, Value};

    use super::{best_pixmap, menu_entry, split_key, strip_mnemonic};
    use crate::event::IconData;

    #[test]
    fn splits_item_keys() {
        assert_eq!(
            split_key(":1.5/org/ayatana/x"),
            (":1.5", "/org/ayatana/x"),
            "path"
        );
        assert_eq!(
            split_key("org.kde.StatusNotifierItem-1-1"),
            ("org.kde.StatusNotifierItem-1-1", "/StatusNotifierItem"),
            "bare name"
        );
    }

    #[test]
    fn strips_mnemonics() {
        assert_eq!(strip_mnemonic("_Quit"), "Quit", "mnemonic");
        assert_eq!(strip_mnemonic("snake__case"), "snake_case", "escaped");
    }

    fn node(
        id: i32,
        props: HashMap<&'static str, Value<'static>>,
        children: Vec<Value<'static>>,
    ) -> Value<'static> {
        Value::from(
            StructureBuilder::new()
                .add_field(id)
                .add_field(props)
                .add_field(children)
                .build()
                .expect("valid node"),
        )
    }

    #[test]
    fn parses_menus() {
        let quit = node(2, HashMap::from([("label", Value::from("_Quit"))]), vec![]);
        let hidden = node(3, HashMap::from([("visible", Value::from(false))]), vec![]);
        let check = node(
            4,
            HashMap::from([
                ("label", Value::from("Mute")),
                ("toggle-type", Value::from("checkmark")),
                ("toggle-state", Value::from(1_i32)),
            ]),
            vec![],
        );
        let root = node(
            0,
            HashMap::new(),
            vec![
                Value::Value(Box::new(quit)),
                Value::Value(Box::new(hidden)),
                Value::Value(Box::new(check)),
            ],
        );
        let menu = menu_entry(&root).expect("root parses");
        let labels: Vec<_> = menu.children.iter().map(|c| c.label.as_str()).collect();
        assert_eq!(labels, ["Quit", "Mute"], "hidden entries are dropped");
        assert_eq!(menu.children[1].toggle, Some(true), "checked");
        assert_eq!(menu.children[0].toggle, None, "plain item");
    }

    #[test]
    fn converts_argb_pixmaps() {
        let pixmap = |w: i32, data: Vec<u8>| {
            Value::from(
                StructureBuilder::new()
                    .add_field(w)
                    .add_field(w)
                    .add_field(data)
                    .build()
                    .expect("valid pixmap"),
            )
        };
        let list = Value::from(vec![
            pixmap(1, vec![255, 10, 20, 30]),
            pixmap(2, vec![0; 16]),
        ]);
        let Some(IconData::Rgba { width, rgba, .. }) = best_pixmap(&list) else {
            panic!("pixmap should convert");
        };
        assert_eq!(width, 2, "closest to 64 px wins");
        assert_eq!(rgba.len(), 16, "four RGBA pixels");
        let single = Value::from(vec![pixmap(1, vec![255, 10, 20, 30])]);
        let Some(IconData::Rgba { rgba, .. }) = best_pixmap(&single) else {
            panic!("pixmap should convert");
        };
        assert_eq!(&*rgba, [10, 20, 30, 255], "ARGB to RGBA");
    }
}
