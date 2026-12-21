//! Data sources. Each one reports through `Event`s on a channel the island reads.
//!
//! [`Sources`] starts each one the first time its feature is enabled, at
//! start-up or when the config is reloaded. Turning a feature off only hides
//! it, except for the notification daemon, which gives up its name so another
//! daemon can take over.

pub mod art;
pub mod audio;
pub mod audio_sink;
pub mod bluetooth;
pub mod compositor;
pub mod dbus_value;
pub mod devices;
pub mod mpris;
pub mod notifications;
pub mod power;
pub mod privacy;
pub mod rex;
pub mod sysfs;
pub mod tray;
pub mod xkb;

use std::sync::{Arc, Mutex, PoisonError};

use async_channel::Sender;

use crate::config::Config;
use crate::event::Event;

/// What the islands use to talk back to the sources.
#[derive(Clone, Default)]
pub struct Handles {
    pub mpris: Option<mpris::Mpris>,
    pub tray: Option<tray::Tray>,
    pub notifier: Option<notifications::Notifications>,
    /// Whether the `rex` CLI is installed and watched.
    pub rex_installed: bool,
}

impl std::fmt::Debug for Handles {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Handles")
            .field("mpris", &self.mpris.is_some())
            .field("tray", &self.tray.is_some())
            .field("notifier", &self.notifier.is_some())
            .field("rex_installed", &self.rex_installed)
            .finish()
    }
}

/// Which sources have been started. A source is tried once: one that cannot
/// start (no session bus, no `rex`) is not tried again on every reload.
#[derive(Default)]
struct Started {
    media: bool,
    volume: bool,
    sink_switching: bool,
    brightness: bool,
    compositor: bool,
    rex: bool,
    tray: bool,
    bluetooth: bool,
    devices: bool,
    privacy: bool,
}

pub struct Sources {
    tx: Sender<Event>,
    started: Started,
    handles: Handles,
    low_battery_levels: Arc<Mutex<Vec<u8>>>,
}

impl Sources {
    /// Starts the battery watcher, which always runs, and every source `cfg`
    /// enables.
    pub fn start(cfg: &Config, tx: Sender<Event>) -> Self {
        let low_battery_levels = Arc::new(Mutex::new(cfg.low_battery_levels.clone()));
        // Battery state also feeds the expanded clock, so it is read even
        // when battery activities are off.
        sysfs::start_battery(tx.clone(), Arc::clone(&low_battery_levels));
        let mut sources = Self {
            tx,
            started: Started::default(),
            handles: Handles::default(),
            low_battery_levels,
        };
        sources.apply(cfg);
        sources
    }

    pub fn handles(&self) -> Handles {
        self.handles.clone()
    }

    /// Starts what `cfg` newly enables, and stops or starts the notification
    /// daemon to match it.
    pub fn apply(&mut self, cfg: &Config) {
        let tx = &self.tx;
        let started = &mut self.started;
        let handles = &mut self.handles;
        *self
            .low_battery_levels
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = cfg.low_battery_levels.clone();

        if cfg.media && !started.media {
            started.media = true;
            handles.mpris = mpris::start(tx.clone());
        }
        let volume = cfg.volume && !started.volume;
        let sinks = cfg.sink_switching && !started.sink_switching;
        if volume || sinks {
            started.volume |= volume;
            started.sink_switching |= sinks;
            match audio::Backend::detect() {
                Some(backend) => {
                    if volume {
                        audio::start(backend, tx.clone());
                    }
                    if sinks {
                        audio_sink::start(backend, tx.clone());
                    }
                }
                None => {
                    eprintln!("risland: neither wpctl nor pactl found, audio features disabled");
                }
            }
        }
        if cfg.brightness && !started.brightness {
            started.brightness = true;
            sysfs::start_backlight(tx.clone());
        }
        if (cfg.workspaces || cfg.keyboard_layout) && !started.compositor {
            started.compositor = true;
            compositor::start(tx.clone());
        }
        if cfg.rex && !started.rex {
            started.rex = true;
            handles.rex_installed = rex::start(tx.clone());
        }
        if cfg.tray && !started.tray {
            started.tray = true;
            handles.tray = tray::start(tx.clone());
        }
        if cfg.bluetooth && !started.bluetooth {
            started.bluetooth = true;
            bluetooth::start(tx.clone());
        }
        if cfg.devices && !started.devices {
            started.devices = true;
            devices::start(tx.clone());
        }
        if cfg.privacy && !started.privacy {
            started.privacy = true;
            privacy::start(tx.clone());
        }
        match (cfg.notifications, &handles.notifier) {
            (true, None) => handles.notifier = notifications::start(tx.clone()),
            (false, Some(notifier)) => {
                notifier.stop();
                handles.notifier = None;
            }
            _ => {}
        }
    }
}
