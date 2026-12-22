//! User configuration, read from `$XDG_CONFIG_HOME/risland/config.toml`.

use std::fs;
use std::path::{Path, PathBuf};

use serde::Deserialize;

/// What the island looks like when nothing is happening.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum IdleStyle {
    /// The clock, and the current track when a player is active.
    #[default]
    Info,
    /// An empty black pill, like the iPhone.
    Pill,
    /// Nothing at all until an activity appears.
    Hidden,
}

/// The layer-shell layer the island lives on.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LayerKind {
    Background,
    Bottom,
    /// Above normal windows, below fullscreen ones.
    #[default]
    Top,
    /// Above everything, fullscreen windows included.
    Overlay,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    /// Output connector names such as `DP-1`: one island on each. Takes one
    /// name or a list. Empty lets the compositor choose one output.
    #[serde(deserialize_with = "one_or_many")]
    pub output: Vec<String>,
    pub layer: LayerKind,
    /// Gap between the top edge of the output and the island, in pixels.
    pub margin_top: i32,
    /// Sit on top of bars instead of below their exclusive zone.
    pub ignore_exclusive_zones: bool,
    /// Reserve a strip at the top of the output for the compact island, like
    /// a bar does, so windows are laid out below it instead of under it.
    /// Unset means yes, unless `ignore_exclusive_zones` is set.
    pub reserve_space: Option<bool>,
    pub idle: IdleStyle,
    pub clock_24h: bool,
    /// strftime format of the date in the expanded panel.
    pub date_format: String,
    /// A month calendar in the expanded panel, opened by clicking the date.
    pub calendar: bool,
    /// Font family. Unset uses fontconfig's `sans-serif`.
    pub font: Option<String>,
    /// How long a transient activity (volume, workspace, ...) stays up.
    pub hud_timeout_ms: u64,
    pub media: bool,
    pub volume: bool,
    pub sink_switching: bool,
    pub brightness: bool,
    pub battery: bool,
    pub workspaces: bool,
    pub keyboard_layout: bool,
    /// Battery levels, in percent, that raise a low-battery activity.
    pub low_battery_levels: Vec<u8>,
    /// Rex server status, shown only when the `rex` CLI is installed.
    pub rex: bool,
    /// System tray in the expanded panel.
    pub tray: bool,
    /// Act as the notification daemon (org.freedesktop.Notifications).
    pub notifications: bool,
    /// Notifications kept in the expanded panel's history.
    pub notification_history: usize,
    /// How long a popup stays when its app does not say, or asks for it to
    /// stay until dismissed.
    pub notification_timeout_ms: u64,
    /// No popup stays longer than this, even under the pointer. It stays in
    /// the panel's history.
    pub notification_max_ms: u64,
    /// Start with Do Not Disturb on: notifications go to the history without
    /// a popup, except critical ones. The panel has a button to toggle it.
    pub dnd: bool,
    /// A countdown timer, set from the expanded panel.
    pub timer: bool,
    /// Play a sound when the timer runs out.
    pub timer_sound: bool,
    /// Show which apps use the microphone, a camera or a screen share.
    pub privacy: bool,
    /// Announce Bluetooth devices connecting and disconnecting.
    pub bluetooth: bool,
    /// Show connected headset and controller batteries in the panel.
    pub devices: bool,
    pub power: crate::sources::power::PowerConfig,
    /// Height of the compact island / bar in pixels.
    pub height: f32,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            output: Vec::new(),
            layer: LayerKind::Top,
            margin_top: 6,
            ignore_exclusive_zones: false,
            reserve_space: None,
            idle: IdleStyle::Info,
            clock_24h: true,
            date_format: "%A, %-d %B".into(),
            calendar: true,
            font: None,
            hud_timeout_ms: 1800,
            media: true,
            volume: true,
            sink_switching: true,
            brightness: true,
            battery: true,
            workspaces: true,
            keyboard_layout: true,
            low_battery_levels: vec![20, 10, 5],
            rex: true,
            tray: true,
            notifications: true,
            notification_history: 20,
            notification_timeout_ms: 5000,
            notification_max_ms: 10000,
            dnd: false,
            timer: true,
            timer_sound: true,
            privacy: true,
            bluetooth: true,
            devices: true,
            power: crate::sources::power::PowerConfig::default(),
            height: 36.0,
        }
    }
}

/// A string, or a list of strings.
fn one_or_many<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Vec<String>, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum OneOrMany {
        One(String),
        Many(Vec<String>),
    }
    Ok(match OneOrMany::deserialize(d)? {
        OneOrMany::One(name) => vec![name],
        OneOrMany::Many(names) => names,
    })
}

impl Config {
    /// Whether the island reserves space for itself.
    pub fn reserves_space(&self) -> bool {
        self.reserve_space.unwrap_or(!self.ignore_exclusive_zones)
    }

    pub fn default_path() -> PathBuf {
        crate::util::config_dir()
            .join("risland")
            .join("config.toml")
    }

    /// Loads the config at `path`. A missing file gives the defaults; a file that
    /// cannot be read or parsed is an error, so typos are not silently ignored.
    pub fn load(path: &Path) -> Result<Self, String> {
        match fs::read_to_string(path) {
            Ok(text) => Self::parse(&text).map_err(|e| format!("{}: {e}", path.display())),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Self::default()),
            Err(e) => Err(format!("{}: {e}", path.display())),
        }
    }

    pub fn parse(text: &str) -> Result<Self, String> {
        let cfg: Self = toml::from_str(text).map_err(|e| e.to_string())?;
        if cfg.reserve_space == Some(true) && cfg.ignore_exclusive_zones {
            return Err(
                "reserve_space and ignore_exclusive_zones cannot both be true: \
                        a surface either reserves space or ignores other surfaces' space"
                    .into(),
            );
        }
        let sample: jiff::Zoned = jiff::Timestamp::UNIX_EPOCH.to_zoned(jiff::tz::TimeZone::UTC);
        jiff::fmt::strtime::format(&cfg.date_format, &sample)
            .map_err(|e| format!("date_format {:?}: {e}", cfg.date_format))?;
        Ok(cfg)
    }
}

#[cfg(test)]
mod tests {
    use super::{Config, IdleStyle, LayerKind};

    #[test]
    fn empty_file_gives_defaults() {
        let cfg: Config = toml::from_str("").expect("empty config parses");
        assert_eq!(cfg.idle, IdleStyle::Info, "idle defaults to info");
        assert_eq!(cfg.layer, LayerKind::Top, "layer defaults to top");
        assert_eq!(cfg.hud_timeout_ms, 1800, "hud timeout default");
        assert!(cfg.calendar, "calendar is on by default");
        assert!(cfg.reserves_space(), "space is reserved by default");
    }

    #[test]
    fn parses_all_fields() {
        let cfg: Config = toml::from_str(
            r#"
            output = "DP-1"
            layer = "overlay"
            margin_top = 0
            ignore_exclusive_zones = true
            reserve_space = false
            idle = "hidden"
            clock_24h = false
            calendar = false
            font = "Inter"
            hud_timeout_ms = 900
            media = false
            volume = false
            brightness = false
            battery = false
            workspaces = false
            keyboard_layout = false
            low_battery_levels = [15]
            rex = false
            tray = false
            notifications = false
            notification_history = 5
            notification_timeout_ms = 3000
            notification_max_ms = 8000
            dnd = true
            timer = false
            timer_sound = false
            privacy = false
            bluetooth = false
            devices = false

            [power]
            actions = [
                { label = "Off", command = "systemctl poweroff", confirm = true },
                { label = "Lock", command = "hyprlock" },
            ]
            "#,
        )
        .expect("full config parses");
        assert_eq!(cfg.output, vec!["DP-1".to_owned()], "one output");
        let actions = cfg.power.actions.unwrap_or_default();
        assert_eq!(actions.len(), 2, "power actions");
        assert!(
            actions[0].confirm && !actions[1].confirm,
            "confirm defaults to false"
        );
        assert_eq!(cfg.layer, LayerKind::Overlay, "layer");
        assert_eq!(cfg.idle, IdleStyle::Hidden, "idle");
        assert!(!cfg.calendar, "calendar");
        assert_eq!(cfg.low_battery_levels, vec![15], "low battery levels");
        assert!(cfg.dnd, "dnd");
        assert_eq!(
            (cfg.notification_timeout_ms, cfg.notification_max_ms),
            (3000, 8000),
            "popup times"
        );
        assert!(!cfg.timer && !cfg.timer_sound, "timer");
        assert!(!cfg.privacy, "privacy");
        assert!(!cfg.bluetooth, "bluetooth");
        assert!(!cfg.devices, "devices");
    }

    #[test]
    fn rejects_conflicting_zone_options() {
        assert!(
            Config::parse("reserve_space = true\nignore_exclusive_zones = true").is_err(),
            "both at once must be rejected"
        );
        let ignoring = Config::parse("ignore_exclusive_zones = true").expect("valid alone");
        assert!(
            !ignoring.reserves_space(),
            "ignoring zones turns the default off"
        );
        assert!(
            Config::parse("reserve_space = true").is_ok(),
            "reserve alone"
        );
    }

    #[test]
    fn output_takes_a_list() {
        let cfg = Config::parse(r#"output = ["DP-2", "DP-3"]"#).expect("a list parses");
        assert_eq!(
            cfg.output,
            vec!["DP-2".to_owned(), "DP-3".to_owned()],
            "list"
        );
        assert!(Config::parse("output = 3").is_err(), "a number is rejected");
    }

    #[test]
    fn validates_date_format() {
        assert!(
            Config::parse(r#"date_format = "%d/%m/%Y""#).is_ok(),
            "valid format"
        );
        assert!(Config::parse(r#"date_format = "%""#).is_err(), "dangling %");
    }

    #[test]
    fn rejects_unknown_keys() {
        assert!(
            toml::from_str::<Config>("colour = 1").is_err(),
            "unknown keys must be rejected"
        );
    }
}
