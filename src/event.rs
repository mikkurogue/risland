//! Messages from the data sources to the island.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// The currently chosen MPRIS player.
#[derive(Debug, Clone)]
pub struct MediaInfo {
    pub bus_name: String,
    pub title: String,
    pub artist: String,
    pub art_url: Option<String>,
    pub playing: bool,
    /// Position in microseconds at `sampled_at`.
    pub position_us: i64,
    pub sampled_at: Instant,
    pub length_us: Option<i64>,
    pub rate: f64,
    pub can_go_next: bool,
    pub can_go_previous: bool,
    pub can_seek: bool,
    pub can_control: bool,
}

impl MediaInfo {
    /// The position now, extrapolated from the last sample while playing.
    pub fn position_now(&self) -> i64 {
        let mut pos = self.position_us;
        if self.playing {
            let elapsed = self.sampled_at.elapsed().as_secs_f64() * 1e6 * self.rate;
            pos = pos.saturating_add(elapsed as i64);
        }
        let pos = pos.max(0);
        match self.length_us {
            Some(len) if len > 0 => pos.min(len),
            _ => pos,
        }
    }

    /// Freezes the extrapolated position into a new sample.
    pub fn resample(&mut self) {
        self.position_us = self.position_now();
        self.sampled_at = Instant::now();
    }
}

/// Decoded album art, ready to upload as a texture.
#[derive(Debug, Clone)]
pub struct ArtImage {
    pub width: u32,
    pub height: u32,
    /// Straight (not premultiplied) RGBA, 4 bytes a pixel, no row padding.
    pub rgba: Vec<u8>,
    /// A colour from the art that reads well on black.
    pub accent: [f32; 3],
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PowerNotice {
    /// A charger was just connected.
    Charging,
    /// The battery just dropped to one of the configured low levels.
    Low,
}

/// An icon as pixels, or a file to load it from (PNG or SVG).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum IconData {
    /// Straight RGBA, 4 bytes a pixel, no row padding.
    Rgba {
        width: u32,
        height: u32,
        rgba: Arc<[u8]>,
    },
    File(PathBuf),
}

/// The Rex server, when it answers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RexStatus {
    pub sessions: Vec<String>,
}

/// A StatusNotifierItem in the tray.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrayItem {
    /// `busname/objectpath`, unique per item.
    pub key: String,
    pub title: String,
    pub icon: Option<IconData>,
    pub has_menu: bool,
    /// The item only has a menu: a click should open it, not activate.
    pub item_is_menu: bool,
    pub needs_attention: bool,
    /// The item asks not to be shown for now.
    pub passive: bool,
}

/// One entry of a tray item's menu (com.canonical.dbusmenu).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MenuEntry {
    pub id: i32,
    pub label: String,
    pub enabled: bool,
    pub separator: bool,
    /// `Some(checked)` for check and radio items.
    pub toggle: Option<bool>,
    pub children: Vec<MenuEntry>,
}

/// A notification sent through org.freedesktop.Notifications.
#[derive(Debug, Clone)]
pub struct Notification {
    pub id: u32,
    pub app_name: String,
    pub summary: String,
    /// Plain text: markup is stripped on arrival.
    pub body: String,
    pub icon: Option<IconData>,
    /// `(key, label)` pairs; the `default` key is invoked by a click.
    pub actions: Vec<(String, String)>,
    /// 0 low, 1 normal, 2 critical.
    pub urgency: u8,
    /// How long the sender wants the popup up; `None` when it left that to
    /// the server or asked for it to stay.
    pub timeout: Option<Duration>,
    pub received: Instant,
}

/// An available audio output.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AudioSink {
    /// The backend's numeric id (`wpctl`); also the pactl sink index.
    pub id: String,
    /// The stable node name, e.g. `alsa_output.usb-…`.
    pub name: String,
    /// The human-readable description shown in the sink menu.
    pub description: String,
}

/// One entry of the power menu.
#[derive(Debug, Clone, PartialEq, Eq, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PowerAction {
    pub label: String,
    pub command: String,
    /// Ask for a second click before running.
    #[serde(default)]
    pub confirm: bool,
}

/// Apps using the microphone, a camera or a screen share, by name. An
/// empty name stands for an app that could not be named.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Privacy {
    pub mic: Vec<String>,
    pub camera: Vec<String>,
    pub screen: Vec<String>,
}

impl Privacy {
    pub fn any(&self) -> bool {
        !(self.mic.is_empty() && self.camera.is_empty() && self.screen.is_empty())
    }
}

#[derive(Debug, Clone)]
pub enum Event {
    Media(Option<MediaInfo>),
    Art {
        url: String,
        image: Option<ArtImage>,
    },
    Volume {
        percent: u32,
        muted: bool,
    },
    Brightness {
        percent: u32,
    },
    /// The workspace shown on `output`, or with `output: None`, the focused
    /// workspace. `announce` is set when the user switched to it.
    Workspace {
        output: Option<String>,
        name: String,
        announce: bool,
    },
    /// The active keyboard layout, e.g. `Finnish` and `fi`.
    KeyboardLayout {
        name: String,
        short: String,
        announce: bool,
    },
    Battery {
        percent: u8,
        charging: bool,
        notice: Option<PowerNotice>,
    },
    /// `None` while the Rex server does not answer.
    Rex(Option<RexStatus>),
    Tray(Vec<TrayItem>),
    TrayMenu {
        key: String,
        title: String,
        entries: Vec<MenuEntry>,
    },
    Notification(Notification),
    NotificationClosed(u32),
    PowerMenu(Vec<PowerAction>),
    /// The notifications were seen on one island; the others clear their count.
    NotesSeen,
    /// Do Not Disturb was turned on or off on one island; all of them follow.
    Dnd(bool),
    /// The timer was started, paused, resumed or cleared on one island; all
    /// of them take the new state and the recent durations.
    Timer {
        timer: Option<crate::timer::Timer>,
        recents: Vec<std::time::Duration>,
    },
    /// The calendar events changed on one island; all of them take the new
    /// list. The island that made the change has already saved it.
    CalendarEvents(Vec<crate::calendar::CalendarEvent>),
    Privacy(Privacy),
    /// A Bluetooth device connected or disconnected, or reported its
    /// battery. `battery` is its charge in percent, when it reports one.
    /// `announce` is clear for battery-only updates and for already-connected
    /// devices found at start-up, which should not raise an activity.
    Bluetooth {
        id: String,
        name: String,
        connected: bool,
        battery: Option<u8>,
        announce: bool,
    },
    /// The currently connected peripheral devices with a readable battery.
    /// Each snapshot replaces the last, so a disconnected device disappears.
    PeripheralBatteries(Vec<PeripheralBattery>),
    /// The available audio sinks and the default one's name, if any.
    AudioSinks {
        sinks: Vec<AudioSink>,
        default: Option<String>,
    },
    /// The config file changed to this; `font` is the family it resolves
    /// to, and `handles` reach the sources running under it.
    Config {
        cfg: Box<crate::config::Config>,
        font: String,
        handles: crate::sources::Handles,
    },
    /// The config file changed but does not parse; the old config stays.
    ConfigError(String),
}

/// What kind of peripheral a battery reading belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeviceKind {
    Headset,
    Controller,
}

/// A connected peripheral and its charge, in percent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PeripheralBattery {
    /// Stable identity across polls, so a chip is not duplicated.
    pub id: String,
    pub kind: DeviceKind,
    pub battery: u8,
}

/// A connected Bluetooth device and its charge, in percent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BluetoothDevice {
    /// BlueZ object path, or another stable identity.
    pub id: String,
    pub name: String,
    pub battery: Option<u8>,
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use super::MediaInfo;

    fn info(playing: bool) -> MediaInfo {
        MediaInfo {
            bus_name: "org.mpris.MediaPlayer2.test".into(),
            title: String::new(),
            artist: String::new(),
            art_url: None,
            playing,
            position_us: 1_000_000,
            sampled_at: Instant::now()
                .checked_sub(Duration::from_secs(2))
                .expect("clock"),
            length_us: Some(2_500_000),
            rate: 1.0,
            can_go_next: true,
            can_go_previous: true,
            can_seek: true,
            can_control: true,
        }
    }

    #[test]
    fn paused_position_does_not_move() {
        assert_eq!(
            info(false).position_now(),
            1_000_000,
            "paused position is frozen"
        );
    }

    #[test]
    fn playing_position_is_clamped_to_length() {
        assert_eq!(
            info(true).position_now(),
            2_500_000,
            "position stops at the end"
        );
    }
}
