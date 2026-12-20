//! risland: an iOS-style dynamic island for niri and Hyprland, built on GPUI.

mod config;
mod event;
mod icon_theme;
mod icons;
mod island;
mod sources;
mod spring;
mod util;

use std::fs::{File, TryLockError};
use std::path::PathBuf;
use std::process::{Command, ExitCode};

use gpui::layer_shell::{Anchor, KeyboardInteractivity, Layer, LayerShellOptions};
use gpui::{
    App, AppContext, Bounds, DisplayId, SharedString, WindowBackgroundAppearance, WindowBounds,
    WindowKind, WindowOptions, point, px, size,
};

use crate::config::{Config, LayerKind};
use crate::event::Event;
use crate::island::{Island, Setup};
use crate::sources::{audio, compositor, mpris, notifications, rex, sysfs, tray};

const USAGE: &str = "\
Usage: risland [-c FILE]

An iOS-style dynamic island for niri and Hyprland.

Options:
  -c, --config FILE  Read the config from FILE
                     (default: $XDG_CONFIG_HOME/risland/config.toml)
  -h, --help         Print this help
  -V, --version      Print the version";

fn main() -> ExitCode {
    let mut config_path = None;
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "-c" | "--config" => match args.next() {
                Some(path) => config_path = Some(PathBuf::from(path)),
                None => {
                    eprintln!("risland: {arg} needs a file\n\n{USAGE}");
                    return ExitCode::from(2);
                }
            },
            "-h" | "--help" => {
                println!("{USAGE}");
                return ExitCode::SUCCESS;
            }
            "-V" | "--version" => {
                println!("risland {}", env!("CARGO_PKG_VERSION"));
                return ExitCode::SUCCESS;
            }
            _ => {
                eprintln!("risland: unknown argument {arg}\n\n{USAGE}");
                return ExitCode::from(2);
            }
        }
    }

    let path = config_path.unwrap_or_else(Config::default_path);
    let config = match Config::load(&path) {
        Ok(config) => config,
        Err(e) => {
            eprintln!("risland: bad config {e}");
            return ExitCode::FAILURE;
        }
    };

    if std::env::var_os("WAYLAND_DISPLAY").is_none() {
        eprintln!("risland: needs a Wayland session (niri or Hyprland)");
        return ExitCode::FAILURE;
    }
    // Held until exit: a second risland on the same session quits instead of
    // stacking a second island on top of the first.
    let _lock = match acquire_lock() {
        Ok(lock) => lock,
        Err(e) => {
            eprintln!("risland: {e}");
            return ExitCode::FAILURE;
        }
    };

    let font = config.font.clone().unwrap_or_else(system_sans_font);
    gpui_platform::application().run(move |cx: &mut App| open(cx, config, font.into()));
    ExitCode::SUCCESS
}

fn acquire_lock() -> Result<File, String> {
    let dir = std::env::var_os("XDG_RUNTIME_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    let display = std::env::var("WAYLAND_DISPLAY").unwrap_or_default();
    let path = dir.join(format!("risland-{display}.lock"));
    let file = File::create(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    match file.try_lock() {
        Ok(()) => Ok(file),
        Err(TryLockError::WouldBlock) => Err("already running".into()),
        Err(TryLockError::Error(e)) => Err(format!("{}: {e}", path.display())),
    }
}

/// The family fontconfig picks for `sans-serif`. GPUI's default font name is
/// a macOS one that Linux does not have.
fn system_sans_font() -> String {
    Command::new("fc-match")
        .args(["--format=%{family[0]}", "sans-serif"])
        .output()
        .ok()
        .filter(|out| out.status.success())
        .and_then(|out| String::from_utf8(out.stdout).ok())
        .map(|family| family.trim().to_owned())
        .filter(|family| !family.is_empty())
        .unwrap_or_else(|| "DejaVu Sans".to_owned())
}

/// The display whose connector is `name`. GPUI exposes a Wayland output's
/// name only as a UUID derived from it, so derive the same UUID and compare.
fn find_display(cx: &App, name: &str) -> Option<DisplayId> {
    let wanted = uuid::Uuid::new_v5(&uuid::Uuid::NAMESPACE_DNS, name.as_bytes());
    cx.displays()
        .into_iter()
        .find(|d| d.uuid().is_ok_and(|id| id == wanted))
        .map(|d| d.id())
}

fn open(cx: &mut App, config: Config, font: SharedString) {
    let (tx, events) = async_channel::unbounded::<Event>();
    let player = if config.media {
        mpris::start(tx.clone())
    } else {
        None
    };
    let audio_backend = audio::Backend::detect();
    if config.volume {
        match audio_backend {
            Some(backend) => audio::start(backend, tx.clone()),
            None => eprintln!("risland: neither wpctl nor pactl found, volume disabled"),
        }
    }
    if config.brightness {
        sysfs::start_backlight(tx.clone());
    }
    // Battery state also feeds the expanded clock, so it is read even when
    // battery activities are off.
    sysfs::start_battery(tx.clone(), config.low_battery_levels.clone());
    if config.workspaces || config.keyboard_layout {
        compositor::start(tx.clone());
    }
    let rex_installed = config.rex && rex::start(tx.clone());
    let tray = if config.tray {
        tray::start(tx.clone())
    } else {
        None
    };
    let notifier = if config.notifications {
        notifications::start(tx.clone())
    } else {
        None
    };

    let display_id = config.output.as_deref().and_then(|name| {
        let id = find_display(cx, name);
        if id.is_none() {
            eprintln!("risland: no output named {name}, using the default one");
        }
        id
    });
    let layer = match config.layer {
        LayerKind::Background => Layer::Background,
        LayerKind::Bottom => Layer::Bottom,
        LayerKind::Top => Layer::Top,
        LayerKind::Overlay => Layer::Overlay,
    };
    // -1 ignores other surfaces' zones; 0 sits below them; a positive zone
    // also reserves that much, from the top edge, below the top margin.
    let exclusive_zone = if config.ignore_exclusive_zones {
        -1.0
    } else if config.reserves_space() {
        island::RESERVED_H
    } else {
        0.0
    };
    let options = WindowOptions {
        titlebar: None,
        window_bounds: Some(WindowBounds::Windowed(Bounds::new(
            point(px(0.0), px(0.0)),
            size(px(island::CANVAS_W), px(island::CANVAS_H)),
        ))),
        focus: false,
        display_id,
        app_id: Some("risland".to_owned()),
        window_background: WindowBackgroundAppearance::Transparent,
        is_movable: false,
        is_resizable: false,
        is_minimizable: false,
        kind: WindowKind::LayerShell(LayerShellOptions {
            namespace: "risland".to_owned(),
            layer,
            anchor: Anchor::TOP,
            exclusive_zone: Some(px(exclusive_zone)),
            exclusive_edge: None,
            margin: Some((px(config.margin_top as f32), px(0.0), px(0.0), px(0.0))),
            keyboard_interactivity: KeyboardInteractivity::None,
        }),
        ..Default::default()
    };

    let setup = Setup {
        cfg: config,
        font,
        events,
        tx,
        mpris: player,
        audio: audio_backend,
        tray,
        notifier,
        rex_installed,
    };
    let window = cx.open_window(options, move |_, cx| cx.new(|cx| Island::new(setup, cx)));
    cx.spawn(async move |cx| {
        if let Err(e) = window.await {
            eprintln!("risland: cannot open the island: {e:#}");
            cx.update(|cx| cx.quit());
        }
    })
    .detach();
}
