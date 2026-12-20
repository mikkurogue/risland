//! Reloading the config when its file changes.
//!
//! Most settings apply at once: the islands get the new config as an event.
//! The rest are fixed when the layer-shell surfaces or the data sources are
//! created, so a change to one of them restarts risland in place.

use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::time::Duration;

use async_channel::Sender;

use crate::config::Config;
use crate::event::Event;

/// How often the file is checked. Polling a stat is cheap, and unlike
/// inotify it follows a config symlinked from a dotfiles repository and a
/// directory created after start-up.
const POLL_INTERVAL: Duration = Duration::from_secs(1);
/// Editors write in steps; read again after this long before parsing.
const SETTLE: Duration = Duration::from_millis(150);

pub fn watch(path: PathBuf, config: Config, tx: Sender<Event>) {
    crate::util::spawn("risland-reload", move || {
        let mut current = config;
        let mut last = read(&path);
        loop {
            std::thread::sleep(POLL_INTERVAL);
            if read(&path) == last {
                continue;
            }
            std::thread::sleep(SETTLE);
            last = read(&path);
            let parsed = match &last {
                Some(text) => Config::parse(text),
                None => Ok(Config::default()),
            };
            let new = match parsed {
                Ok(new) => new,
                Err(e) => {
                    eprintln!("risland: bad config {}: {e}", path.display());
                    if tx.send_blocking(Event::ConfigError(e)).is_err() {
                        return;
                    }
                    continue;
                }
            };
            if new == current {
                continue;
            }
            if let Some(key) = restart_reason(&current, &new) {
                eprintln!("risland: {key} changed, restarting");
                restart();
                // Restarting failed: carry on with the old config.
                continue;
            }
            let font = new.font.clone().unwrap_or_else(crate::system_sans_font);
            current = new.clone();
            if tx
                .send_blocking(Event::Config {
                    cfg: Box::new(new),
                    font,
                })
                .is_err()
            {
                return;
            }
        }
    });
}

/// The file's text; `None` when it does not exist, which means the defaults.
/// A file that cannot be read counts as unchanged.
fn read(path: &Path) -> Option<String> {
    match fs::read_to_string(path) {
        Ok(text) => Some(text),
        Err(e) if e.kind() == ErrorKind::NotFound => None,
        Err(_) => Some(String::new()),
    }
}

/// The first setting that cannot change without a restart, if any did.
fn restart_reason(old: &Config, new: &Config) -> Option<&'static str> {
    // Fixed when the layer-shell surfaces are created.
    let surface = [
        ("output", old.output != new.output),
        ("layer", old.layer != new.layer),
        ("margin_top", old.margin_top != new.margin_top),
        ("height", old.height != new.height),
        (
            "reserve_space",
            old.reserves_space() != new.reserves_space(),
        ),
        (
            "ignore_exclusive_zones",
            old.ignore_exclusive_zones != new.ignore_exclusive_zones,
        ),
    ];
    // Read once by a data source when it starts.
    let sources = [
        // The daemon's bus name has to be claimed or given up.
        ("notifications", old.notifications != new.notifications),
        (
            "low_battery_levels",
            old.low_battery_levels != new.low_battery_levels,
        ),
    ];
    // Turning a feature off only hides it, but turning one on that was off
    // at start-up needs its source started.
    let enabled = |was: bool, is: bool| !was && is;
    let started = [
        ("media", enabled(old.media, new.media)),
        ("volume", enabled(old.volume, new.volume)),
        ("brightness", enabled(old.brightness, new.brightness)),
        (
            "workspaces",
            enabled(
                old.workspaces || old.keyboard_layout,
                new.workspaces || new.keyboard_layout,
            ),
        ),
        ("rex", enabled(old.rex, new.rex)),
        ("tray", enabled(old.tray, new.tray)),
        ("privacy", enabled(old.privacy, new.privacy)),
        ("bluetooth", enabled(old.bluetooth, new.bluetooth)),
    ];
    surface
        .into_iter()
        .chain(sources)
        .chain(started)
        .find(|(_, changed)| *changed)
        .map(|(key, _)| key)
}

/// Replaces this process with a fresh risland, with the same arguments.
/// Every file and socket risland opens is close-on-exec, so the instance
/// lock, the Wayland surfaces and the notification daemon's bus name are
/// all let go first. Returns only if both attempts fail.
fn restart() {
    use std::os::unix::process::CommandExt;
    let mut args = std::env::args_os();
    let argv0 = args.next().unwrap_or_else(|| "risland".into());
    let args: Vec<_> = args.collect();
    // By name first, so a newly installed binary is the one that starts.
    let e = std::process::Command::new(&argv0).args(&args).exec();
    eprintln!(
        "risland: cannot restart as {}: {e}",
        argv0.to_string_lossy()
    );
    let e = std::process::Command::new("/proc/self/exe")
        .args(&args)
        .exec();
    eprintln!("risland: cannot restart: {e}");
}

#[cfg(test)]
mod tests {
    use super::restart_reason;
    use crate::config::Config;

    fn parse(text: &str) -> Config {
        toml::from_str(text).expect("test config parses")
    }

    #[test]
    fn live_settings_need_no_restart() {
        let old = Config::default();
        for text in [
            "clock_24h = false",
            "idle = \"pill\"",
            "date_format = \"%d/%m\"",
            "font = \"Inter\"",
            "media = false",
            "tray = false",
            "timer = false",
            "dnd = true",
        ] {
            assert_eq!(restart_reason(&old, &parse(text)), None, "{text}");
        }
    }

    #[test]
    fn surface_and_new_sources_need_a_restart() {
        let old = Config::default();
        assert_eq!(
            restart_reason(&old, &parse("height = 30")),
            Some("height"),
            "surface size"
        );
        assert_eq!(
            restart_reason(&old, &parse("notifications = false")),
            Some("notifications"),
            "the daemon both ways"
        );
        let off = parse("bluetooth = false");
        assert_eq!(restart_reason(&old, &off), None, "turning off is live");
        assert_eq!(
            restart_reason(&off, &old),
            Some("bluetooth"),
            "turning on starts a source"
        );
    }
}
