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

#[derive(Debug, Clone, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    /// Output connector name such as `DP-1`. Unset lets the compositor choose.
    pub output: Option<String>,
    pub layer: LayerKind,
    /// Gap between the top edge of the output and the island, in pixels.
    pub margin_top: i32,
    /// Sit on top of bars instead of below their exclusive zone.
    pub ignore_exclusive_zones: bool,
    pub idle: IdleStyle,
    pub clock_24h: bool,
    /// Font family. Unset uses fontconfig's `sans-serif`.
    pub font: Option<String>,
    /// How long a transient activity (volume, workspace, ...) stays up.
    pub hud_timeout_ms: u64,
    pub media: bool,
    pub volume: bool,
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
    pub power: crate::sources::power::PowerConfig,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            output: None,
            layer: LayerKind::Top,
            margin_top: 6,
            ignore_exclusive_zones: false,
            idle: IdleStyle::Info,
            clock_24h: true,
            font: None,
            hud_timeout_ms: 1800,
            media: true,
            volume: true,
            brightness: true,
            battery: true,
            workspaces: true,
            keyboard_layout: true,
            low_battery_levels: vec![20, 10, 5],
            rex: true,
            tray: true,
            notifications: true,
            notification_history: 20,
            power: crate::sources::power::PowerConfig::default(),
        }
    }
}

impl Config {
    pub fn default_path() -> PathBuf {
        crate::util::config_dir()
            .join("risland")
            .join("config.toml")
    }

    /// Loads the config at `path`. A missing file gives the defaults; a file that
    /// cannot be read or parsed is an error, so typos are not silently ignored.
    pub fn load(path: &Path) -> Result<Self, String> {
        match fs::read_to_string(path) {
            Ok(text) => toml::from_str(&text).map_err(|e| format!("{}: {e}", path.display())),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Self::default()),
            Err(e) => Err(format!("{}: {e}", path.display())),
        }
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
    }

    #[test]
    fn parses_all_fields() {
        let cfg: Config = toml::from_str(
            r#"
            output = "DP-1"
            layer = "overlay"
            margin_top = 0
            ignore_exclusive_zones = true
            idle = "hidden"
            clock_24h = false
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

            [power]
            actions = [
                { label = "Off", command = "systemctl poweroff", confirm = true },
                { label = "Lock", command = "hyprlock" },
            ]
            "#,
        )
        .expect("full config parses");
        assert_eq!(cfg.output.as_deref(), Some("DP-1"), "output");
        let actions = cfg.power.actions.unwrap_or_default();
        assert_eq!(actions.len(), 2, "power actions");
        assert!(
            actions[0].confirm && !actions[1].confirm,
            "confirm defaults to false"
        );
        assert_eq!(cfg.layer, LayerKind::Overlay, "layer");
        assert_eq!(cfg.idle, IdleStyle::Hidden, "idle");
        assert_eq!(cfg.low_battery_levels, vec![15], "low battery levels");
    }

    #[test]
    fn rejects_unknown_keys() {
        assert!(
            toml::from_str::<Config>("colour = 1").is_err(),
            "unknown keys must be rejected"
        );
    }
}
