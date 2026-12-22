//! Reloading the config when its file changes.
//!
//! Most settings apply at once: sources a newly enabled feature needs are
//! started, and the islands get the new config as an event. The settings
//! fixed when the layer-shell surfaces are created restart risland in place.

use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::time::Duration;

use async_channel::Sender;

use crate::config::Config;
use crate::event::Event;
use crate::sources::Sources;

/// How often the file is checked. Polling a stat is cheap, and unlike
/// inotify it follows a config symlinked from a dotfiles repository and a
/// directory created after start-up.
const POLL_INTERVAL: Duration = Duration::from_secs(1);
/// Editors write in steps; read again after this long before parsing.
const SETTLE: Duration = Duration::from_millis(150);

/// `config` is the one risland started with, and `sources` what it started.
pub fn watch(path: PathBuf, config: Config, mut sources: Sources, tx: Sender<Event>) {
    crate::util::spawn("risland-reload", move || {
        let startup = config.clone();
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
            if let Some(key) = restart_reason(&startup, &new) {
                eprintln!("risland: {key} changed, restarting");
                restart();
                // Restarting failed: carry on with the old config.
                continue;
            }
            let font = new.font.clone().unwrap_or_else(crate::system_sans_font);
            sources.apply(&new);
            current = new.clone();
            if tx
                .send_blocking(Event::Config {
                    cfg: Box::new(new),
                    font,
                    handles: sources.handles(),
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

/// The first setting that cannot change without a restart, if any did:
/// those fixed when the layer-shell surfaces are created. `old` is the
/// config the surfaces were made with.
fn restart_reason(old: &Config, new: &Config) -> Option<&'static str> {
    [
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
    ]
    .into_iter()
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
            "keyboard_layout = false",
            "notifications = false",
            "low_battery_levels = [15]",
            "sink_switching = false",
            "tray = false",
            "timer = false",
            "calendar = false",
            "dnd = true",
        ] {
            assert_eq!(restart_reason(&old, &parse(text)), None, "{text}");
        }
        let off = parse("bluetooth = false");
        assert_eq!(
            restart_reason(&off, &old),
            None,
            "turning on starts a source"
        );
        let sinks_off = parse("sink_switching = false");
        assert_eq!(
            restart_reason(&sinks_off, &old),
            None,
            "turning sink switching on starts a source"
        );
    }

    #[test]
    fn surface_settings_need_a_restart() {
        let old = Config::default();
        assert_eq!(
            restart_reason(&old, &parse("height = 30")),
            Some("height"),
            "surface size"
        );
        assert_eq!(
            restart_reason(&old, &parse("layer = \"overlay\"")),
            Some("layer"),
            "layer"
        );
    }
}
