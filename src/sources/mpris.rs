//! Media players over MPRIS, through zbus on background threads.
//!
//! Two listener threads turn D-Bus signals into wake-ups for one worker
//! thread. The worker re-reads every player after a burst of signals, every
//! few seconds while a player exists (players do not signal position
//! changes), and after each command it sends.

use std::collections::HashMap;
use std::sync::mpsc;
use std::time::{Duration, Instant};

use async_channel::Sender;
use zbus::MatchRule;
use zbus::blocking::{Connection, MessageIterator};
use zbus::message::Type as MessageType;
use zbus::zvariant::OwnedValue;

use crate::event::{Event, MediaInfo};
use crate::sources::dbus_value::{as_bool, as_f64, as_i64, as_str, as_strings, dict_get};

const MPRIS_PREFIX: &str = "org.mpris.MediaPlayer2.";
const MPRIS_PATH: &str = "/org/mpris/MediaPlayer2";
const PLAYER_IFACE: &str = "org.mpris.MediaPlayer2.Player";
const PROPERTIES_IFACE: &str = "org.freedesktop.DBus.Properties";
const CALL_TIMEOUT: Duration = Duration::from_secs(2);
const RESYNC_INTERVAL: Duration = Duration::from_secs(3);
/// Signals come in bursts; wait this long for the burst to end.
const SETTLE: Duration = Duration::from_millis(30);

/// A request to the media worker.
#[derive(Debug)]
pub enum Command {
    PlayPause(String),
    Next(String),
    Previous(String),
    /// Seek by this many microseconds.
    Seek(String, i64),
}

enum Msg {
    Changed,
    Command(Command),
}

/// Sends commands to the media worker.
#[derive(Clone)]
pub struct Mpris {
    tx: mpsc::Sender<Msg>,
}

impl Mpris {
    pub fn send(&self, command: Command) {
        // The worker only stops when the bus goes away.
        let _ = self.tx.send(Msg::Command(command));
    }
}

/// Connects to the session bus and starts watching players.
pub fn start(events: Sender<Event>) -> Option<Mpris> {
    let conn = match zbus::blocking::connection::Builder::session()
        .map(|b| b.method_timeout(CALL_TIMEOUT))
        .and_then(zbus::blocking::connection::Builder::build)
    {
        Ok(conn) => conn,
        Err(e) => {
            eprintln!("risland: no session bus, media disabled: {e}");
            return None;
        }
    };

    let (tx, rx) = mpsc::channel();
    let rules = [
        // PropertiesChanged and Seeked, from any player.
        MatchRule::builder()
            .msg_type(MessageType::Signal)
            .path(MPRIS_PATH)
            .map(|b| b.build().to_owned()),
        // Players appearing and disappearing.
        MatchRule::builder()
            .msg_type(MessageType::Signal)
            .sender("org.freedesktop.DBus")
            .and_then(|b| b.interface("org.freedesktop.DBus"))
            .and_then(|b| b.member("NameOwnerChanged"))
            .and_then(|b| b.arg0ns("org.mpris.MediaPlayer2"))
            .map(|b| b.build().to_owned()),
    ];
    for rule in rules {
        let rule = match rule {
            Ok(rule) => rule,
            Err(e) => {
                eprintln!("risland: bad D-Bus match rule: {e}");
                continue;
            }
        };
        let iter = match MessageIterator::for_match_rule(rule, &conn, Some(64)) {
            Ok(iter) => iter,
            Err(e) => {
                eprintln!("risland: cannot watch media players: {e}");
                continue;
            }
        };
        let tx = tx.clone();
        crate::util::spawn("risland-mpris-signals", move || {
            for msg in iter {
                if msg.is_err() || tx.send(Msg::Changed).is_err() {
                    return;
                }
            }
        });
    }

    let worker_conn = conn;
    crate::util::spawn("risland-mpris", move || worker(&worker_conn, &rx, &events));
    // Read the players once at start-up.
    let _ = tx.send(Msg::Changed);
    Some(Mpris { tx })
}

fn worker(conn: &Connection, rx: &mpsc::Receiver<Msg>, events: &Sender<Event>) {
    let mut preferred: Option<String> = None;
    let mut has_media = false;
    loop {
        let msg = if has_media {
            match rx.recv_timeout(RESYNC_INTERVAL) {
                Ok(msg) => Some(msg),
                Err(mpsc::RecvTimeoutError::Timeout) => None,
                Err(mpsc::RecvTimeoutError::Disconnected) => return,
            }
        } else {
            match rx.recv() {
                Ok(msg) => Some(msg),
                Err(_) => return,
            }
        };
        if let Some(Msg::Command(command)) = msg {
            run_command(conn, &command);
        }
        // Let the burst finish, then handle everything that queued up.
        std::thread::sleep(SETTLE);
        while let Ok(msg) = rx.try_recv() {
            if let Msg::Command(command) = msg {
                run_command(conn, &command);
            }
        }

        let chosen = choose(query_all(conn), &mut preferred);
        has_media = chosen.is_some();
        if events.send_blocking(Event::Media(chosen)).is_err() {
            return;
        }
    }
}

fn run_command(conn: &Connection, command: &Command) {
    let result = match command {
        Command::PlayPause(bus) => call(conn, bus, "PlayPause", &()),
        Command::Next(bus) => call(conn, bus, "Next", &()),
        Command::Previous(bus) => call(conn, bus, "Previous", &()),
        Command::Seek(bus, offset) => call(conn, bus, "Seek", &(*offset,)),
    };
    if let Err(e) = result {
        eprintln!("risland: MPRIS {command:?} failed: {e}");
    }
}

fn call<B>(conn: &Connection, bus: &str, method: &str, body: &B) -> zbus::Result<()>
where
    B: serde::Serialize + zbus::zvariant::DynamicType,
{
    conn.call_method(Some(bus), MPRIS_PATH, Some(PLAYER_IFACE), method, body)
        .map(drop)
}

/// The player to show: the preferred one if it plays, else any that plays,
/// else the preferred one, else the first.
fn choose(mut players: Vec<MediaInfo>, preferred: &mut Option<String>) -> Option<MediaInfo> {
    let is_preferred = |p: &MediaInfo| preferred.as_deref() == Some(p.bus_name.as_str());
    let index = players
        .iter()
        .position(|p| p.playing && is_preferred(p))
        .or_else(|| players.iter().position(|p| p.playing))
        .or_else(|| players.iter().position(is_preferred))
        .or(if players.is_empty() { None } else { Some(0) })?;
    let chosen = players.swap_remove(index);
    if chosen.playing {
        *preferred = Some(chosen.bus_name.clone());
    }
    Some(chosen)
}

fn query_all(conn: &Connection) -> Vec<MediaInfo> {
    let names: Vec<String> = match conn
        .call_method(
            Some("org.freedesktop.DBus"),
            "/org/freedesktop/DBus",
            Some("org.freedesktop.DBus"),
            "ListNames",
            &(),
        )
        .and_then(|reply| reply.body().deserialize())
    {
        Ok(names) => names,
        Err(e) => {
            eprintln!("risland: ListNames failed: {e}");
            return Vec::new();
        }
    };
    let mut names: Vec<String> = names
        .into_iter()
        // playerctld mirrors another player; showing it would duplicate that player.
        .filter(|n| n.starts_with(MPRIS_PREFIX) && !n.contains("playerctld"))
        .collect();
    names.sort();
    names
        .into_iter()
        .filter_map(|n| query_player(conn, n))
        .collect()
}

fn query_player(conn: &Connection, bus_name: String) -> Option<MediaInfo> {
    let props: HashMap<String, OwnedValue> = conn
        .call_method(
            Some(bus_name.as_str()),
            MPRIS_PATH,
            Some(PROPERTIES_IFACE),
            "GetAll",
            &(PLAYER_IFACE,),
        )
        .and_then(|reply| reply.body().deserialize())
        .ok()?;
    let sampled_at = Instant::now();
    let prop = |key: &str| props.get(key).map(|v| &**v);

    let playing = match prop("PlaybackStatus").and_then(as_str)? {
        "Playing" => true,
        "Paused" => false,
        // Stopped players have nothing to show.
        _ => return None,
    };

    let meta = prop("Metadata");
    let meta_get = |key: &str| meta.and_then(|m| dict_get(m, key));
    let meta_str = |key: &str| {
        meta_get(key)
            .and_then(as_str)
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
    };
    let artist = meta_get("xesam:artist")
        .map(as_strings)
        .unwrap_or_default()
        .join(", ");
    let length_us = meta_get("mpris:length").and_then(as_i64).filter(|&l| l > 0);
    let flag = |key: &str| prop(key).and_then(as_bool).unwrap_or(false);
    let rate = prop("Rate")
        .and_then(as_f64)
        .filter(|r| r.is_finite() && *r > 0.0)
        .unwrap_or(1.0);

    Some(MediaInfo {
        title: meta_str("xesam:title").unwrap_or_else(|| player_label(&bus_name)),
        artist,
        art_url: meta_str("mpris:artUrl"),
        playing,
        position_us: prop("Position").and_then(as_i64).unwrap_or(0),
        sampled_at,
        length_us,
        rate,
        can_go_next: flag("CanGoNext"),
        can_go_previous: flag("CanGoPrevious"),
        can_seek: flag("CanSeek") && length_us.is_some(),
        can_control: flag("CanControl"),
        bus_name,
    })
}

/// `org.mpris.MediaPlayer2.firefox.instance_1_23` becomes `Firefox`.
fn player_label(bus_name: &str) -> String {
    let short = bus_name
        .strip_prefix(MPRIS_PREFIX)
        .unwrap_or(bus_name)
        .split('.')
        .next()
        .unwrap_or_default();
    let mut chars = short.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => "Unknown".to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use super::{choose, player_label};
    use crate::event::MediaInfo;

    #[test]
    fn labels_players() {
        assert_eq!(
            player_label("org.mpris.MediaPlayer2.firefox.instance_1_2"),
            "Firefox"
        );
        assert_eq!(player_label("org.mpris.MediaPlayer2.spotify"), "Spotify");
        assert_eq!(player_label("org.mpris.MediaPlayer2."), "Unknown");
    }

    fn player(name: &str, playing: bool) -> MediaInfo {
        MediaInfo {
            bus_name: name.into(),
            title: String::new(),
            artist: String::new(),
            art_url: None,
            playing,
            position_us: 0,
            sampled_at: Instant::now(),
            length_us: None,
            rate: 1.0,
            can_go_next: false,
            can_go_previous: false,
            can_seek: false,
            can_control: false,
        }
    }

    #[test]
    fn prefers_the_playing_player() {
        let mut preferred = None;
        let chosen = choose(vec![player("a", false), player("b", true)], &mut preferred);
        assert_eq!(chosen.map(|p| p.bus_name), Some("b".into()), "playing wins");
        assert_eq!(preferred.as_deref(), Some("b"), "remembered");

        let chosen = choose(vec![player("a", false), player("b", false)], &mut preferred);
        assert_eq!(
            chosen.map(|p| p.bus_name),
            Some("b".into()),
            "last playing wins a tie"
        );
        assert!(choose(Vec::new(), &mut preferred).is_none(), "no players");
    }
}
