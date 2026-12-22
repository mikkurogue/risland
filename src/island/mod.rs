//! The island: what it shows, how it morphs between shapes, and how it reacts
//! to the pointer.
//!
//! The layer surface has a fixed size, big enough for the largest shape. The
//! island is drawn inside it and the surface's input region follows the drawn
//! shape, so clicks next to the island reach the windows below.

mod views;

use std::collections::HashMap;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use async_channel::{Receiver, Sender};
use gpui::prelude::*;
use gpui::{
    AnyElement, App, BoxShadow, Context, Div, ElementId, FocusHandle, Focusable, FontWeight, Hsla,
    ImageSource, MouseButton, MouseUpEvent, Pixels, Point, RenderImage, Rgba, ScrollDelta,
    ScrollEvent, SharedString, Stateful, Subscription, TextRun, Window, canvas, div, img, point,
    px, size,
};

use crate::calendar::CalendarEvent;
use crate::config::{Config, IdleStyle};
use crate::event::{
    ArtImage, AudioSink, BluetoothDevice, Event, IconData, MediaInfo, MenuEntry, Notification,
    PeripheralBattery, PowerAction, PowerNotice, Privacy, RexStatus, TrayItem,
};
use crate::icons;
use crate::sources::audio::Backend as AudioBackend;
use crate::sources::mpris::{Command, Mpris};
use crate::sources::notifications::{CloseReason, Notifications};
use crate::sources::tray::{Command as TrayCommand, Tray};
use crate::sources::{Handles, art, audio_sink, power};
use crate::spring::Spring;
use crate::timer::{self, Timer};

// ------------------------------------------------------------ geometry

const PILL_W: f32 = 120.0;
const CLOCK_W: f32 = 108.0;
const METER_W: f32 = 300.0;
const LABEL_MIN_W: f32 = 220.0;
const LABEL_MAX_W: f32 = 400.0;
/// Padding at the ends of the compact island, and the gap around the clock.
const COMPACT_PAD: f32 = 14.0;
const COMPACT_GAP: f32 = 12.0;
const COMPACT_ITEM_GAP: f32 = 8.0;
/// The microphone, camera and screen icons in the compact island.
const PRIVACY_ICON: f32 = 12.0;
const PRIVACY_ICON_GAP: f32 = 4.0;

/// The panel's narrowest width; it grows to fit its footer and privacy row,
/// up to `PANEL_MAX_W`.
const PANEL_W: f32 = 420.0;
const PANEL_MAX_W: f32 = 600.0;
const PANEL_R: f32 = 36.0;
const PANEL_MEDIA_H: f32 = 176.0;
const PANEL_CLOCK_H: f32 = 104.0;
/// The time, date and battery row above the media player.
const PANEL_HEADER_H: f32 = 30.0;
/// The month calendar and its selected day's events, in place of the media
/// player or the clock.
const CALENDAR_H: f32 = 300.0;
const NOTES_HEADER_H: f32 = 30.0;
const NOTE_H: f32 = 58.0;
const NOTE_GAP: f32 = 6.0;
const NOTES_BOTTOM: f32 = 8.0;
const PANEL_NOTES: usize = 3;
const FOOTER_H: f32 = 56.0;
/// Padding at the footer's ends, and the gap between its items.
const FOOTER_PAD: f32 = 14.0;
const FOOTER_GAP: f32 = 10.0;
/// A round footer button.
const FOOTER_BUTTON: f32 = 34.0;
/// The row naming the apps that use the microphone, camera or screen.
const PRIVACY_H: f32 = 38.0;

const MENU_W: f32 = 300.0;
const MENU_R: f32 = 28.0;
const MENU_TITLE_H: f32 = 44.0;
const MENU_ROW_H: f32 = 34.0;
const MENU_SEP_H: f32 = 9.0;
const MENU_PAD: f32 = 10.0;
const MENU_MAX_LIST_H: f32 = 10.0 * MENU_ROW_H;

const TOAST_W: f32 = 400.0;
const TOAST_H: f32 = 72.0;
const TOAST_ACTIONS_H: f32 = 40.0;
const TOAST_R: f32 = 30.0;

/// The timer menu: two wheels of three rows, a start button, the recents.
const PICKER_ROW_H: f32 = 34.0;
const PICKER_H: f32 = 3.0 * PICKER_ROW_H;
const TIMER_BUTTON_H: f32 = 40.0;
const TIMER_GAP: f32 = 10.0;
const RECENTS_HEADER_H: f32 = 24.0;
const RECENT_ROW_H: f32 = 34.0;
/// The running timer in the menu: the time left above two buttons.
const TIMER_CLOCK_H: f32 = 84.0;
/// The alert when the timer runs out.
const TIMER_DONE_W: f32 = 340.0;
const TIMER_DONE_H: f32 = 64.0;

/// Room around the island for its drop shadow.
const SHADOW_PAD: f32 = 28.0;
const MAX_W: f32 = PANEL_MAX_W;
const MAX_H: f32 = PANEL_HEADER_H
    + CALENDAR_H
    + PRIVACY_H
    + NOTES_HEADER_H
    + PANEL_NOTES as f32 * (NOTE_H + NOTE_GAP)
    + NOTES_BOTTOM
    + FOOTER_H;
pub const CANVAS_W: f32 = MAX_W + 2.0 * SHADOW_PAD + 12.0;
pub const CANVAS_H: f32 = MAX_H + SHADOW_PAD + 4.0;
/// How much the island grows under the pointer.
const HOVER_GROW_W: f32 = 10.0;
const HOVER_GROW_H: f32 = 2.0;

// ------------------------------------------------------------- timings

/// Spring response and damping for the shape. Below 1.0 damping bounces.
const SHAPE_RESPONSE: f64 = 0.34;
const SHAPE_DAMPING: f64 = 0.8;
const CONTENT_FADE_OUT: f64 = 0.06;
const CONTENT_FADE_IN: f64 = 0.14;
const COLLAPSE_DELAY: Duration = Duration::from_millis(450);
/// The expanded view closes by itself if the pointer never comes back.
const EXPANDED_IDLE_TIMEOUT: Duration = Duration::from_secs(6);
/// A notification under the pointer stays up; check again after this long.
const TOAST_HOVER_RECHECK: Duration = Duration::from_secs(1);
const BAR_COUNT: usize = 4;
/// The level bars alone are redrawn at this rate: they read as smooth well
/// below the display's, and a playing track keeps them going for hours.
const BARS_FRAME: Duration = Duration::from_millis(33);

/// A vector icon from `icons`: painted at a centre, a size and a colour.
type Glyph = fn(&mut Window, Point<Pixels>, f32, Hsla);

// --------------------------------------------------------------- colours

fn rgba(r: f32, g: f32, b: f32, a: f32) -> Hsla {
    Rgba { r, g, b, a }.into()
}

fn white(a: f32) -> Hsla {
    rgba(1.0, 1.0, 1.0, a)
}

fn tint(c: [f32; 3], a: f32) -> Hsla {
    rgba(c[0], c[1], c[2], a)
}

const GREEN: [f32; 3] = [0.2, 0.84, 0.29];
const RED: [f32; 3] = [1.0, 0.27, 0.23];
const ORANGE: [f32; 3] = [1.0, 0.62, 0.04];
const BLUE: [f32; 3] = [0.04, 0.52, 1.0];
/// Do Not Disturb.
const INDIGO: [f32; 3] = [0.37, 0.36, 0.9];

// ----------------------------------------------------------------- state

/// A short-lived activity that takes over the compact island.
#[derive(Debug, Clone, PartialEq)]
enum Hud {
    Volume {
        percent: u32,
        muted: bool,
    },
    Brightness(u32),
    Workspace(String),
    Layout(String),
    Charging(u8),
    LowBattery(u8),
    Bluetooth {
        name: String,
        connected: bool,
        battery: Option<u8>,
    },
    /// The config was reloaded, or failed to parse with this error.
    Config(Option<String>),
}

/// Which content is drawn. Changing it cross-fades the content.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum View {
    /// The resting state: workspace, layout, clock and status dots.
    Info,
    Volume,
    Brightness,
    Label,
    /// A notification popup.
    Toast,
    /// The expanded island: media or clock, notifications, tray, power.
    Panel,
    /// A list of choices: the power menu or a tray item's menu.
    Menu,
    /// The timer ran out.
    TimerDone,
}

/// The island's rectangle in window coordinates.
#[derive(Debug, Clone, Copy)]
struct Shape {
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    r: f32,
}

/// Where the parts of the media block go, relative to the island.
struct MediaLayout {
    pad: f32,
    art: f32,
    text_x: f32,
    text_w: f32,
    bars: (f32, f32),
    progress_y: f32,
    progress_x0: f32,
    progress_x1: f32,
    controls_y: f32,
    prev_x: f32,
    play_x: f32,
    next_x: f32,
}

impl MediaLayout {
    fn new(w: f32) -> Self {
        let pad = 22.0;
        let art = 62.0;
        let text_x = pad + art + 14.0;
        let cx = w / 2.0;
        Self {
            pad,
            art,
            text_x,
            text_w: (w - pad - 40.0 - text_x).max(0.0),
            bars: (w - pad - 14.0, pad + art / 2.0),
            progress_y: 108.0,
            progress_x0: pad + 44.0,
            progress_x1: w - pad - 44.0,
            controls_y: 144.0,
            prev_x: cx - 70.0,
            play_x: cx,
            next_x: cx + 70.0,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum MediaAction {
    Previous,
    PlayPause,
    Next,
    Seek(f64),
}

/// An image ready to draw: decoded pixels, or a file GPUI loads itself.
#[derive(Clone)]
enum IconImage {
    Render(Arc<RenderImage>),
    Path(PathBuf),
}

impl IconImage {
    fn new(data: &IconData) -> Option<Self> {
        match data {
            IconData::File(path) => Some(Self::Path(path.clone())),
            IconData::Rgba {
                width,
                height,
                rgba,
            } => render_image(*width, *height, rgba.to_vec()).map(Self::Render),
        }
    }
}

/// Uploads straight RGBA as a GPUI image, which wants BGRA.
fn render_image(width: u32, height: u32, mut pixels: Vec<u8>) -> Option<Arc<RenderImage>> {
    for px in pixels.as_chunks_mut::<4>().0 {
        px.swap(0, 2);
    }
    let buffer = image::RgbaImage::from_raw(width, height, pixels)?;
    Some(Arc::new(RenderImage::new(vec![image::Frame::new(buffer)])))
}

struct Art {
    image: Arc<RenderImage>,
    accent: [f32; 3],
}

impl Art {
    fn new(img: ArtImage) -> Option<Self> {
        Some(Self {
            image: render_image(img.width, img.height, img.rgba)?,
            accent: img.accent,
        })
    }
}

/// A received notification and its decoded icon.
struct Note {
    note: Notification,
    icon: Option<IconImage>,
}

/// A tray item and its decoded icon.
struct TrayEntry {
    item: TrayItem,
    icon: Option<IconImage>,
}

enum Menu {
    /// The power menu; empty while the actions load.
    Power {
        actions: Vec<PowerAction>,
        /// The action waiting for a confirming second click.
        armed: Option<usize>,
    },
    Tray {
        key: String,
        title: String,
        entries: Vec<MenuEntry>,
        /// Indices of the submenus opened, outermost first.
        path: Vec<usize>,
    },
    /// Setting, or watching, the timer.
    Timer,
    /// Choosing the default audio sink.
    Sinks,
}

/// Widths of the compact island's parts, measured each frame.
#[derive(Debug, Clone, Copy, Default)]
struct Compact {
    workspace: f32,
    layout: f32,
    clock: f32,
    rex: f32,
    bell: f32,
    bars: f32,
    timer: f32,
    privacy: f32,
}

impl Compact {
    fn group(widths: &[f32]) -> f32 {
        let shown: Vec<f32> = widths.iter().copied().filter(|w| *w > 0.0).collect();
        shown.iter().sum::<f32>() + COMPACT_ITEM_GAP * shown.len().saturating_sub(1) as f32
    }

    fn left(&self) -> f32 {
        Self::group(&[self.workspace, self.layout])
    }

    fn right(&self) -> f32 {
        Self::group(&[self.timer, self.bars, self.rex, self.bell, self.privacy])
    }

    /// Both sides are as wide as the wider one, so the clock stays centred.
    fn side(&self) -> f32 {
        self.left().max(self.right())
    }

    fn width(&self) -> f32 {
        let side = self.side();
        if side <= 0.0 {
            return CLOCK_W;
        }
        2.0 * (COMPACT_PAD + side + COMPACT_GAP) + self.clock
    }
}

pub struct Island {
    cfg: Config,
    font: SharedString,
    tx: Sender<Event>,
    mpris: Option<Mpris>,
    audio: Option<AudioBackend>,
    tray: Option<Tray>,
    notifier: Option<Notifications>,
    rex_installed: bool,
    /// The output this island is on; `None` follows the focused output.
    output: Option<String>,
    /// The first island does the work that must happen once: fetching art
    /// and telling clients about notifications dropped from the history.
    primary: bool,
    /// A tray item was clicked here, so its menu should open here.
    awaiting_tray_menu: bool,

    width: Spring,
    height: Spring,
    radius: Spring,
    hover: Spring,
    visibility: Spring,
    meter: Spring,

    shown: View,
    content_alpha: f64,
    bars: [f64; BAR_COUNT],
    bars_phase: f64,
    last_frame: Option<Instant>,
    /// A bars-only frame is already scheduled.
    bars_frame_pending: bool,
    applied_input: Option<Option<[i32; 4]>>,
    compact: Compact,
    /// The panel's width, measured each frame to fit its contents.
    panel_w: f32,
    /// Where the content's top-left corner sits inside the island.
    content_origin: (f32, f32),

    hovered: bool,
    expanded: bool,
    collapse_serial: u64,
    hud: Option<Hud>,
    hud_serial: u64,
    scroll_acc: f32,
    menu: Option<Menu>,
    /// The calendar replaces the media player or clock in the panel.
    calendar_open: bool,
    /// The month the calendar shows, as its first day.
    calendar_month: jiff::civil::Date,
    /// The day picked in the calendar.
    calendar_selected: Option<jiff::civil::Date>,
    /// The saved events, in the order they were added.
    calendar_events: Vec<CalendarEvent>,
    /// The event title being typed for the picked day.
    calendar_input: String,
    /// The event field has keyboard focus; do not auto-collapse while typing.
    calendar_editing: bool,
    focus_handle: FocusHandle,
    _focus_subscription: Subscription,

    media: Option<MediaInfo>,
    art_url: Option<String>,
    art: Option<Art>,
    /// Images to free from the GPU atlas at the next frame.
    stale_images: Vec<Arc<RenderImage>>,
    battery: Option<(u8, bool)>,
    /// The connected Bluetooth devices with their battery, for the panel.
    bluetooth_devices: Vec<BluetoothDevice>,
    /// The connected peripherals with a readable battery, for the panel.
    peripheral_batteries: Vec<PeripheralBattery>,
    workspace: Option<String>,
    /// The layout's long and short name.
    layout: Option<(String, String)>,
    /// `None` before the first answer; `Some(None)` while the server is down.
    rex: Option<Option<RexStatus>>,
    tray_items: Vec<TrayEntry>,
    /// Newest first.
    notes: Vec<Note>,
    unread: usize,
    /// Do Not Disturb: new notifications get no popup unless critical.
    dnd: bool,
    toast: Option<u32>,
    toast_serial: u64,

    timer: Option<Timer>,
    /// Durations started most recently, newest first.
    timer_recents: Vec<Duration>,
    /// Hours and minutes on the timer menu's wheels.
    picker: [u32; 2],
    picker_acc: f32,
    /// Bumped on every timer change, so stale ticks stop.
    timer_serial: u64,
    /// The current timer has run out and been announced.
    timer_rang: bool,
    /// The available audio sinks, in the order the backend lists them.
    sinks: Vec<AudioSink>,
    /// The name of the default audio sink.
    default_sink: Option<String>,
    privacy: Privacy,
}

/// Everything the island needs from `main`.
pub struct Setup {
    pub cfg: Config,
    pub font: SharedString,
    pub events: Receiver<Event>,
    pub tx: Sender<Event>,
    pub handles: Handles,
    pub audio: Option<AudioBackend>,
    pub output: Option<String>,
    pub primary: bool,
}

impl Island {
    pub fn new(setup: Setup, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let Setup {
            cfg,
            font,
            events,
            tx,
            handles:
                Handles {
                    mpris,
                    tray,
                    notifier,
                    rex_installed,
                },
            audio,
            output,
            primary,
        } = setup;

        // Data sources report through the channel; apply each event in turn.
        cx.spawn(async move |this, cx| {
            while let Ok(event) = events.recv().await {
                if this.update(cx, |me, cx| me.handle(event, cx)).is_err() {
                    break;
                }
            }
        })
        .detach();

        // Repaint once a second while a clock is visible.
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_secs(1)).await;
                let alive = this.update(cx, |me, cx| {
                    if me.shows_time() {
                        cx.notify();
                    }
                });
                if alive.is_err() {
                    break;
                }
            }
        })
        .detach();

        let timer_recents = if cfg.timer {
            timer::load_recents()
        } else {
            Vec::new()
        };
        let picker = timer_recents.first().map_or([0, 5], |d| {
            let mins = (d.as_secs() / 60) as u32;
            [(mins / 60).min(23), mins % 60]
        });

        let today = crate::calendar::today();
        let focus_handle = cx.focus_handle();
        let focus_subscription = cx.on_blur(&focus_handle, window, |me, _, cx| {
            me.calendar_editing = false;
            if me.expanded && !me.hovered {
                let delay = if me.menu.is_some() {
                    EXPANDED_IDLE_TIMEOUT
                } else {
                    COLLAPSE_DELAY
                };
                me.schedule_collapse(delay, cx);
            }
            cx.notify();
        });
        let shape = |v: f32| Spring::new(f64::from(v), SHAPE_RESPONSE, SHAPE_DAMPING, 0.05);
        let hidden = cfg.idle == IdleStyle::Hidden;
        let h = cfg.height;
        Self {
            font,
            tx,
            mpris,
            audio,
            tray,
            notifier,
            rex_installed,
            output,
            primary,
            awaiting_tray_menu: false,
            sinks: Vec::new(),
            default_sink: None,
            width: shape(if hidden { h } else { CLOCK_W }),
            height: shape(h),
            radius: shape(h / 2.0),
            hover: Spring::new(0.0, 0.18, 1.0, 0.002),
            visibility: Spring::new(if hidden { 0.0 } else { 1.0 }, 0.22, 1.0, 0.002),
            meter: Spring::new(0.0, 0.18, 1.0, 0.001),
            shown: View::Info,
            content_alpha: 1.0,
            bars: [0.2; BAR_COUNT],
            bars_phase: 0.0,
            last_frame: None,
            bars_frame_pending: false,
            applied_input: None,
            compact: Compact::default(),
            panel_w: PANEL_W,
            content_origin: (0.0, 0.0),
            hovered: false,
            expanded: false,
            collapse_serial: 0,
            hud: None,
            hud_serial: 0,
            scroll_acc: 0.0,
            menu: None,
            calendar_open: false,
            calendar_month: crate::calendar::month_start(today),
            calendar_selected: Some(today),
            calendar_events: crate::calendar::load_events(),
            calendar_input: String::new(),
            calendar_editing: false,
            focus_handle,
            _focus_subscription: focus_subscription,
            media: None,
            art_url: None,
            art: None,
            stale_images: Vec::new(),
            battery: None,
            bluetooth_devices: Vec::new(),
            peripheral_batteries: Vec::new(),
            workspace: None,
            layout: None,
            rex: None,
            tray_items: Vec::new(),
            notes: Vec::new(),
            unread: 0,
            dnd: cfg.dnd,
            toast: None,
            toast_serial: 0,
            timer: None,
            timer_recents,
            picker,
            picker_acc: 0.0,
            timer_serial: 0,
            timer_rang: false,
            privacy: Privacy::default(),
            cfg,
        }
    }

    fn shows_time(&self) -> bool {
        match self.shown {
            View::Info => self.cfg.idle == IdleStyle::Info,
            View::Panel => true,
            View::Volume
            | View::Brightness
            | View::Label
            | View::Toast
            | View::Menu
            | View::TimerDone => false,
        }
    }

    // ------------------------------------------------------------ events

    fn handle(&mut self, event: Event, cx: &mut Context<Self>) {
        match event {
            Event::Media(info) => self.set_media(info),
            Event::Art { url, image } => {
                if self.art_url.as_deref() == Some(url.as_str()) {
                    self.replace_art(image.and_then(Art::new));
                }
            }
            Event::Volume { percent, muted } if self.cfg.volume => {
                self.show_hud(Hud::Volume { percent, muted }, cx);
            }
            Event::Brightness { percent } if self.cfg.brightness => {
                self.show_hud(Hud::Brightness(percent), cx);
            }
            // Kept even while hidden, so turning the feature back on shows
            // it at once: the sources only report changes.
            Event::Workspace {
                output,
                name,
                announce,
            } if output == self.output => {
                self.workspace = Some(name.clone());
                if announce && self.cfg.workspaces {
                    self.show_hud(Hud::Workspace(name), cx);
                }
            }
            Event::KeyboardLayout {
                name,
                short,
                announce,
            } => {
                self.layout = Some((name.clone(), short));
                if announce && self.cfg.keyboard_layout {
                    self.show_hud(Hud::Layout(name), cx);
                }
            }
            Event::Battery {
                percent,
                charging,
                notice,
            } => {
                self.battery = Some((percent, charging));
                match notice {
                    Some(PowerNotice::Charging) if self.cfg.battery => {
                        self.show_hud(Hud::Charging(percent), cx);
                    }
                    Some(PowerNotice::Low) if self.cfg.battery => {
                        self.show_hud(Hud::LowBattery(percent), cx);
                    }
                    _ => {}
                }
            }
            Event::Rex(status) => self.rex = Some(status),
            Event::Tray(items) => self.set_tray(items),
            Event::TrayMenu {
                key,
                title,
                entries,
            } => {
                // Only a menu the user just asked for, from the open panel.
                if self.expanded
                    && self.awaiting_tray_menu
                    && self.menu.is_none()
                    && !entries.is_empty()
                {
                    self.awaiting_tray_menu = false;
                    self.menu = Some(Menu::Tray {
                        key,
                        title,
                        entries,
                        path: Vec::new(),
                    });
                }
            }
            Event::PowerMenu(loaded) => {
                if let Some(Menu::Power { actions, .. }) = &mut self.menu {
                    *actions = loaded;
                }
            }
            Event::Notification(note) => self.add_note(note, cx),
            Event::NotificationClosed(id) => self.drop_note(id),
            Event::NotesSeen => self.unread = 0,
            Event::Dnd(on) => self.dnd = on,
            Event::Privacy(privacy) => self.privacy = privacy,
            Event::Config { cfg, font, handles } => self.apply_config(*cfg, font, handles, cx),
            Event::ConfigError(e) => {
                // The first line names the problem; the rest quotes the file.
                let line = e.lines().next().unwrap_or_default().to_owned();
                self.show_hud(Hud::Config(Some(line)), cx);
            }
            Event::Bluetooth {
                id,
                name,
                connected,
                battery,
                announce,
            } => {
                set_bluetooth_device(&mut self.bluetooth_devices, &id, &name, connected, battery);
                if self.cfg.bluetooth && announce {
                    self.show_hud(
                        Hud::Bluetooth {
                            name,
                            connected,
                            battery,
                        },
                        cx,
                    );
                }
            }
            Event::PeripheralBatteries(devices) => {
                self.peripheral_batteries = devices;
            }
            Event::AudioSinks { sinks, default } => {
                self.sinks = sinks;
                self.default_sink = default;
            }
            Event::Timer { timer, recents } => {
                self.timer = timer;
                self.timer_recents = recents;
                self.timer_serial += 1;
                self.timer_rang = false;
                self.schedule_timer_tick(cx);
            }
            Event::CalendarEvents(events) => self.calendar_events = events,
            Event::Volume { .. } | Event::Brightness { .. } | Event::Workspace { .. } => {}
        }
        cx.notify();
    }

    fn replace_art(&mut self, art: Option<Art>) {
        if let Some(old) = std::mem::replace(&mut self.art, art) {
            self.stale_images.push(old.image);
        }
    }

    fn retire(&mut self, icon: Option<IconImage>) {
        if let Some(IconImage::Render(image)) = icon {
            self.stale_images.push(image);
        }
    }

    fn set_media(&mut self, info: Option<MediaInfo>) {
        let info = info.filter(|_| self.cfg.media);
        let url = info.as_ref().and_then(|m| m.art_url.clone());
        if url != self.art_url {
            self.replace_art(None);
            self.art_url.clone_from(&url);
            if let Some(url) = url.filter(|_| self.primary) {
                art::request(url, self.tx.clone());
            }
        }
        self.media = info;
    }

    fn set_tray(&mut self, items: Vec<TrayItem>) {
        let mut old: HashMap<String, TrayEntry> = self
            .tray_items
            .drain(..)
            .map(|e| (e.item.key.clone(), e))
            .collect();
        let mut entries = Vec::with_capacity(items.len());
        for item in items {
            let icon = match old.remove(&item.key) {
                Some(prev) if prev.item.icon == item.icon => prev.icon,
                Some(prev) => {
                    self.retire(prev.icon);
                    item.icon.as_ref().and_then(IconImage::new)
                }
                None => item.icon.as_ref().and_then(IconImage::new),
            };
            entries.push(TrayEntry { item, icon });
        }
        for (_, gone) in old {
            self.retire(gone.icon);
        }
        self.tray_items = entries;
    }

    fn add_note(&mut self, note: Notification, cx: &mut Context<Self>) {
        let id = note.id;
        let timeout = note.timeout;
        let popup = !self.dnd || note.urgency == 2;
        let entry = Note {
            icon: note.icon.as_ref().and_then(IconImage::new),
            note,
        };
        if let Some(pos) = self.notes.iter().position(|n| n.note.id == id) {
            let old = std::mem::replace(&mut self.notes[pos], entry);
            self.retire(old.icon);
        } else {
            self.notes.insert(0, entry);
            if !self.expanded {
                self.unread += 1;
            }
        }
        self.trim_notes();
        if !self.expanded && popup {
            self.show_toast(id, timeout, cx);
        }
    }

    /// Forgets the oldest notifications past `notification_history`.
    fn trim_notes(&mut self) {
        let keep = self.cfg.notification_history.max(1);
        while self.notes.len() > keep {
            if let Some(old) = self.notes.pop() {
                // Every island drops it; one tells the client.
                if let (true, Some(notifier)) = (self.primary, &self.notifier) {
                    notifier.closed(old.note.id, CloseReason::Expired);
                }
                self.retire(old.icon);
            }
        }
        self.unread = self.unread.min(self.notes.len());
    }

    /// Takes a reloaded config and the sources running under it. Features
    /// turned off are hidden when drawn; this clears what must not linger.
    fn apply_config(
        &mut self,
        cfg: Config,
        font: String,
        handles: Handles,
        cx: &mut Context<Self>,
    ) {
        let old = std::mem::replace(&mut self.cfg, cfg);
        self.font = font.into();
        self.mpris = handles.mpris;
        self.tray = handles.tray;
        self.rex_installed = handles.rex_installed;
        if self.notifier.is_some() && handles.notifier.is_none() {
            // No longer the daemon: these belong to whichever one takes over.
            for note in std::mem::take(&mut self.notes) {
                self.retire(note.icon);
            }
            self.unread = 0;
            self.toast = None;
        }
        self.notifier = handles.notifier;
        if self.cfg.dnd != old.dnd {
            self.dnd = self.cfg.dnd;
        }
        if !self.cfg.media {
            self.set_media(None);
        }
        if !self.cfg.timer {
            self.timer = None;
            self.timer_serial += 1;
            if matches!(self.menu, Some(Menu::Timer)) {
                self.menu = None;
            }
        }
        if !self.cfg.calendar {
            self.calendar_open = false;
            self.calendar_input.clear();
            self.calendar_editing = false;
        }
        // The sinks are kept: the source only reports changes, so turning
        // the feature back on shows them at once.
        if !self.cfg.sink_switching && matches!(self.menu, Some(Menu::Sinks)) {
            self.menu = None;
        }
        self.trim_notes();
        self.show_hud(Hud::Config(None), cx);
    }

    /// Closes a notification here and on every other island. `reason` is told
    /// to its sender; `None` when the sender already knows.
    fn remove_note(&mut self, id: u32, reason: Option<CloseReason>) {
        let known = self.notes.iter().any(|n| n.note.id == id);
        if let (true, Some(reason), Some(notifier)) = (known, reason, &self.notifier) {
            notifier.closed(id, reason);
        }
        self.drop_note(id);
        // The other islands drop it when this comes back around.
        let _ = self.tx.try_send(Event::NotificationClosed(id));
    }

    /// Forgets a notification on this island only.
    fn drop_note(&mut self, id: u32) {
        if let Some(pos) = self.notes.iter().position(|n| n.note.id == id) {
            let old = self.notes.remove(pos);
            self.retire(old.icon);
        }
        if self.toast == Some(id) {
            self.toast = None;
        }
        self.unread = self.unread.min(self.notes.len());
    }

    /// Runs a notification's action (`default` for a click), then closes it.
    fn activate_note(&mut self, id: u32, key: &str) {
        let has_action = self
            .notes
            .iter()
            .find(|n| n.note.id == id)
            .is_some_and(|n| n.note.actions.iter().any(|(k, _)| k == key));
        match (&self.notifier, has_action) {
            (Some(notifier), true) => {
                notifier.invoke(id, key);
                self.remove_note(id, None);
            }
            _ => self.remove_note(id, Some(CloseReason::Dismissed)),
        }
    }

    /// Turns Do Not Disturb on or off on every island.
    fn toggle_dnd(&mut self) {
        self.dnd = !self.dnd;
        let _ = self.tx.try_send(Event::Dnd(self.dnd));
    }

    // -------------------------------------------------------------- timer

    /// Sends a new timer state to every island, this one included.
    fn send_timer(&self, timer: Option<Timer>, recents: Vec<Duration>) {
        let _ = self.tx.try_send(Event::Timer { timer, recents });
    }

    fn start_timer(&mut self, total: Duration) {
        if total.is_zero() {
            return;
        }
        let mut recents = self.timer_recents.clone();
        timer::remember(&mut recents, total);
        timer::save_recents(&recents);
        self.send_timer(Some(Timer::start(total, Instant::now())), recents);
    }

    fn start_picked_timer(&mut self) {
        let [h, m] = self.picker;
        self.start_timer(Duration::from_secs(u64::from(h * 3600 + m * 60)));
    }

    fn toggle_timer_pause(&mut self) {
        let Some(t) = self.timer else { return };
        let now = Instant::now();
        if t.done(now) {
            return;
        }
        let t = if t.paused() {
            t.resume(now)
        } else {
            t.pause(now)
        };
        self.send_timer(Some(t), self.timer_recents.clone());
    }

    /// Cancels the timer, or silences it once it has run out.
    fn stop_timer(&mut self) {
        self.send_timer(None, self.timer_recents.clone());
    }

    fn timer_ringing(&self) -> bool {
        self.timer.is_some_and(|t| t.done(Instant::now()))
    }

    /// Repaints as each second of the countdown passes, and announces the
    /// end once.
    fn schedule_timer_tick(&mut self, cx: &mut Context<Self>) {
        let Some(t) = self.timer else { return };
        let now = Instant::now();
        if t.done(now) {
            if !self.timer_rang {
                self.timer_rang = true;
                if self.primary && self.cfg.timer_sound {
                    timer::play_sound();
                }
                if self.expanded && !matches!(self.menu, Some(Menu::Timer)) {
                    self.set_expanded(false, cx);
                }
            }
            return;
        }
        if t.paused() {
            return;
        }
        // Wake just after the displayed second changes.
        let left = t.left(now);
        let frac = Duration::from_nanos(u64::from(left.subsec_nanos()));
        let delay = if frac.is_zero() {
            Duration::from_secs(1)
        } else {
            frac
        } + Duration::from_millis(5);
        let serial = self.timer_serial;
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(delay).await;
            let _ = this.update(cx, |me, cx| {
                if me.timer_serial == serial {
                    me.schedule_timer_tick(cx);
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// Turns wheel `col` (0 hours, 1 minutes) by `steps`, wrapping around.
    fn turn_picker(&mut self, col: usize, steps: i32) {
        let len = if col == 0 { 24 } else { 60 };
        let v = i64::from(self.picker[col]) + i64::from(steps);
        self.picker[col] = v.rem_euclid(len) as u32;
    }

    fn on_picker_scroll(&mut self, col: usize, event: &ScrollEvent) {
        let lines = match event.delta {
            ScrollDelta::Lines(delta) => delta.y,
            ScrollDelta::Pixels(delta) => f32::from(delta.y) / PICKER_ROW_H,
        };
        self.picker_acc += lines;
        let steps = self.picker_acc.trunc();
        if steps != 0.0 {
            self.picker_acc -= steps;
            // Scrolling down shows the next value, like dragging a wheel up.
            self.turn_picker(col, -(steps as i32));
        }
    }

    /// Height of the timer menu below its title.
    fn timer_menu_h(&self) -> f32 {
        if self.timer.is_some() {
            return TIMER_CLOCK_H + TIMER_GAP + TIMER_BUTTON_H;
        }
        let mut h = PICKER_H + TIMER_GAP + TIMER_BUTTON_H;
        if !self.timer_recents.is_empty() {
            h += TIMER_GAP + RECENTS_HEADER_H + self.timer_recents.len() as f32 * RECENT_ROW_H;
        }
        h
    }

    /// The time left, rounded up to whole seconds, as `m:ss` or `h:mm:ss`.
    fn timer_text(&self) -> Option<String> {
        let left = self.timer?.left(Instant::now());
        let secs = left.as_secs() + u64::from(left.subsec_nanos() > 0);
        Some(format_time(secs as i64 * 1_000_000))
    }

    fn clear_notes(&mut self) {
        let ids: Vec<u32> = self.notes.iter().map(|n| n.note.id).collect();
        for id in ids {
            self.remove_note(id, Some(CloseReason::Dismissed));
        }
    }

    fn show_toast(&mut self, id: u32, requested: Option<Duration>, cx: &mut Context<Self>) {
        self.toast = Some(id);
        self.toast_serial += 1;
        let (life, max) = toast_lifetime(&self.cfg, requested);
        self.schedule_toast_end(life, Instant::now() + max, cx);
    }

    /// Hides the popup after `delay`, or later while the pointer is on it,
    /// but never after `deadline`. The deadline matters with several islands:
    /// one can miss the pointer leaving it for another output, and would
    /// otherwise keep its popup forever.
    fn schedule_toast_end(&mut self, delay: Duration, deadline: Instant, cx: &mut Context<Self>) {
        let serial = self.toast_serial;
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(delay).await;
            let _ = this.update(cx, |me, cx| {
                if me.toast_serial != serial {
                    return;
                }
                let left = deadline.saturating_duration_since(Instant::now());
                if me.hovered && !left.is_zero() {
                    me.schedule_toast_end(TOAST_HOVER_RECHECK.min(left), deadline, cx);
                } else {
                    me.toast = None;
                    cx.notify();
                }
            });
        })
        .detach();
    }

    fn show_hud(&mut self, hud: Hud, cx: &mut Context<Self>) {
        if self.expanded {
            return;
        }
        let level = match hud {
            Hud::Volume { percent, muted } => Some(if muted { 0.0 } else { f64::from(percent) }),
            Hud::Brightness(percent) => Some(f64::from(percent)),
            _ => None,
        };
        let same_kind = matches!(
            (&self.hud, &hud),
            (Some(Hud::Volume { .. }), Hud::Volume { .. })
                | (Some(Hud::Brightness(_)), Hud::Brightness(_))
        );
        if let Some(level) = level {
            let level = (level / 100.0).clamp(0.0, 1.0);
            if same_kind {
                self.meter.set_target(level);
            } else {
                self.meter.snap(level);
            }
        }
        self.hud = Some(hud);
        self.hud_serial += 1;
        let serial = self.hud_serial;
        let timeout = Duration::from_millis(self.cfg.hud_timeout_ms);
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(timeout).await;
            let _ = this.update(cx, |me, cx| {
                if me.hud_serial == serial {
                    me.hud = None;
                    cx.notify();
                }
            });
        })
        .detach();
    }

    fn on_hover(&mut self, hovered: bool, cx: &mut Context<Self>) {
        self.hovered = hovered;
        if hovered {
            self.collapse_serial += 1;
        } else if self.expanded && !self.calendar_editing {
            // A menu is smaller than the panel that opened it, so the
            // pointer is often left outside it: only the idle timeout
            // closes a menu.
            let delay = if self.menu.is_some() {
                EXPANDED_IDLE_TIMEOUT
            } else {
                COLLAPSE_DELAY
            };
            self.schedule_collapse(delay, cx);
        }
        cx.notify();
    }

    fn schedule_collapse(&mut self, delay: Duration, cx: &mut Context<Self>) {
        self.collapse_serial += 1;
        let serial = self.collapse_serial;
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(delay).await;
            let _ = this.update(cx, |me, cx| {
                if me.collapse_serial == serial && !me.hovered && !me.calendar_editing {
                    me.set_expanded(false, cx);
                }
            });
        })
        .detach();
    }

    fn set_expanded(&mut self, expanded: bool, cx: &mut Context<Self>) {
        if self.expanded == expanded {
            return;
        }
        self.expanded = expanded;
        self.collapse_serial += 1;
        self.menu = None;
        if !expanded {
            self.calendar_open = false;
            self.calendar_input.clear();
            self.calendar_editing = false;
        }
        self.awaiting_tray_menu = false;
        if expanded {
            self.hud = None;
            self.hud_serial += 1;
            self.toast = None;
            self.toast_serial += 1;
            if self.unread > 0 {
                self.unread = 0;
                let _ = self.tx.try_send(Event::NotesSeen);
            }
            if !self.hovered {
                self.schedule_collapse(EXPANDED_IDLE_TIMEOUT, cx);
            }
        }
        cx.notify();
    }

    /// A click that no part of the island handled itself.
    fn on_click(&mut self, button: MouseButton, cx: &mut Context<Self>) {
        if !self.expanded && self.timer_ringing() {
            self.stop_timer();
            cx.notify();
            return;
        }
        match button {
            MouseButton::Left if !self.expanded => self.set_expanded(true, cx),
            MouseButton::Left if self.menu.is_none() => self.set_expanded(false, cx),
            MouseButton::Middle if !self.expanded => self.media_action(MediaAction::PlayPause),
            MouseButton::Right if self.menu.is_some() => self.menu_back(),
            MouseButton::Right if self.expanded => self.set_expanded(false, cx),
            _ => {}
        }
        cx.notify();
    }

    fn on_scroll(&mut self, event: &ScrollEvent) {
        if self.expanded {
            return;
        }
        let Some(audio) = self.audio.filter(|_| self.cfg.volume) else {
            return;
        };
        let lines = match event.delta {
            ScrollDelta::Lines(delta) => delta.y,
            // Touchpads report pixels; about 30 px make one step.
            ScrollDelta::Pixels(delta) => f32::from(delta.y) / 30.0,
        };
        self.scroll_acc += lines;
        let steps = self.scroll_acc.trunc();
        if steps == 0.0 {
            return;
        }
        self.scroll_acc -= steps;
        // Scrolling up (a positive delta) raises the volume.
        audio.adjust(steps as i32);
    }

    fn media_action(&mut self, action: MediaAction) {
        let (Some(mpris), Some(media)) = (&self.mpris, self.media.as_mut()) else {
            return;
        };
        let bus = media.bus_name.clone();
        match action {
            MediaAction::PlayPause => {
                // Answer the click at once; the next refresh confirms it.
                media.resample();
                media.playing = !media.playing;
                mpris.send(Command::PlayPause(bus));
            }
            MediaAction::Next if media.can_go_next => mpris.send(Command::Next(bus)),
            MediaAction::Previous if media.can_go_previous => mpris.send(Command::Previous(bus)),
            MediaAction::Seek(frac) if media.can_seek => {
                let Some(len) = media.length_us else { return };
                let target = (len as f64 * frac) as i64;
                let offset = target - media.position_now();
                media.position_us = target;
                media.sampled_at = Instant::now();
                mpris.send(Command::Seek(bus, offset));
            }
            MediaAction::Next | MediaAction::Previous | MediaAction::Seek(_) => {}
        }
    }

    // -------------------------------------------------------------- menus

    fn open_power_menu(&mut self) {
        self.menu = Some(Menu::Power {
            actions: Vec::new(),
            armed: None,
        });
        power::load(&self.cfg.power, self.tx.clone());
    }

    fn tray_click(&mut self, key: &str, button: MouseButton) {
        let Some(tray) = &self.tray else { return };
        // A left click opens the menu of items that only have one.
        self.awaiting_tray_menu = button != MouseButton::Middle;
        let command = match button {
            MouseButton::Left => TrayCommand::Activate(key.to_owned()),
            MouseButton::Middle => TrayCommand::SecondaryActivate(key.to_owned()),
            _ => TrayCommand::OpenMenu(key.to_owned()),
        };
        tray.send(command);
    }

    /// Leaves a submenu, or the menu when at its top.
    fn menu_back(&mut self) {
        match &mut self.menu {
            Some(Menu::Tray { path, .. }) if !path.is_empty() => {
                path.pop();
            }
            Some(Menu::Power { armed, .. }) if armed.is_some() => *armed = None,
            Some(Menu::Power { .. } | Menu::Tray { .. } | Menu::Timer | Menu::Sinks) | None => {
                self.menu = None
            }
        }
    }

    fn menu_pick(&mut self, index: usize, cx: &mut Context<Self>) {
        match &mut self.menu {
            Some(Menu::Power { actions, armed }) => {
                let Some(action) = actions.get(index) else {
                    return;
                };
                if action.confirm && *armed != Some(index) {
                    *armed = Some(index);
                    return;
                }
                power::run(action);
                self.set_expanded(false, cx);
            }
            Some(Menu::Tray {
                key, entries, path, ..
            }) => {
                let Some(entry) = menu_level(entries, path).get(index) else {
                    return;
                };
                if !entry.enabled || entry.separator {
                    return;
                }
                if entry.children.is_empty() {
                    if let Some(tray) = &self.tray {
                        tray.send(TrayCommand::MenuClick {
                            key: key.clone(),
                            id: entry.id,
                        });
                    }
                    self.set_expanded(false, cx);
                } else {
                    path.push(index);
                }
            }
            Some(Menu::Sinks) => {
                let Some(sink) = self.sinks.get(index).cloned() else {
                    return;
                };
                if let Some(backend) = self.audio {
                    audio_sink::set_default(backend, &sink);
                }
                self.set_expanded(false, cx);
            }
            Some(Menu::Timer) | None => {}
        }
    }

    // --------------------------------------------------------- animation

    fn target_view(&self) -> View {
        let timer_menu = matches!(self.menu, Some(Menu::Timer));
        if self.timer_ringing() && !(self.expanded && timer_menu) {
            return View::TimerDone;
        }
        if self.expanded {
            return if self.menu.is_some() {
                View::Menu
            } else {
                View::Panel
            };
        }
        match &self.hud {
            Some(Hud::Volume { .. }) => View::Volume,
            Some(Hud::Brightness(_)) => View::Brightness,
            Some(_) => View::Label,
            None if self.toast_note().is_some() => View::Toast,
            None => View::Info,
        }
    }

    fn toast_note(&self) -> Option<&Note> {
        let id = self.toast?;
        self.notes.iter().find(|n| n.note.id == id)
    }

    /// Whether the calendar replaces the media player or clock in the panel.
    fn calendar_shown(&self) -> bool {
        self.cfg.calendar && self.calendar_open
    }

    /// Height of the panel's top block: header and media, or the clock,
    /// with the calendar in place of the media player or clock.
    fn panel_top_h(&self) -> f32 {
        if self.calendar_shown() {
            if self.media.is_some() {
                PANEL_HEADER_H + CALENDAR_H
            } else {
                CALENDAR_H
            }
        } else if self.media.is_some() {
            PANEL_HEADER_H + PANEL_MEDIA_H
        } else {
            PANEL_CLOCK_H
        }
    }

    fn panel_privacy_h(&self) -> f32 {
        if self.privacy_shown() { PRIVACY_H } else { 0.0 }
    }

    fn privacy_shown(&self) -> bool {
        self.cfg.privacy && self.privacy.any()
    }

    /// The workspace name, while workspaces are shown.
    fn shown_workspace(&self) -> Option<&str> {
        self.workspace.as_deref().filter(|_| self.cfg.workspaces)
    }

    /// The layout's long and short name, while the layout is shown.
    fn shown_layout(&self) -> Option<&(String, String)> {
        self.layout.as_ref().filter(|_| self.cfg.keyboard_layout)
    }

    /// The Rex status, while Rex is shown: `Some(None)` while it is down.
    fn shown_rex(&self) -> Option<&Option<RexStatus>> {
        self.rex
            .as_ref()
            .filter(|_| self.cfg.rex && self.rex_installed)
    }

    fn panel_notes_h(&self) -> f32 {
        let n = self.notes.len().min(PANEL_NOTES);
        if n == 0 {
            return 0.0;
        }
        NOTES_HEADER_H + n as f32 * NOTE_H + (n - 1) as f32 * NOTE_GAP + NOTES_BOTTOM
    }

    fn menu_list_h(&self) -> f32 {
        let rows: f32 = match &self.menu {
            Some(Menu::Power { actions, .. }) => actions.len().max(1) as f32 * MENU_ROW_H,
            Some(Menu::Tray { entries, path, .. }) => menu_level(entries, path)
                .iter()
                .map(|e| if e.separator { MENU_SEP_H } else { MENU_ROW_H })
                .sum(),
            Some(Menu::Timer) => return self.timer_menu_h(),
            Some(Menu::Sinks) => self.sinks.len().max(1) as f32 * MENU_ROW_H,
            None => 0.0,
        };
        rows.min(MENU_MAX_LIST_H)
    }

    fn toast_has_actions(&self) -> bool {
        self.toast_note()
            .is_some_and(|n| n.note.actions.iter().any(|(k, _)| k != "default"))
    }

    /// Width, height and corner radius of `view`.
    fn target_size(&self, view: View, window: &Window) -> (f32, f32, f32) {
        let h = self.cfg.height;
        let pill = |w: f32| (w, h, h / 2.0);
        match view {
            View::Info => match self.cfg.idle {
                IdleStyle::Info => pill(self.compact.width()),
                IdleStyle::Pill => pill(PILL_W),
                IdleStyle::Hidden => pill(h * 2.0),
            },
            View::Volume | View::Brightness => pill(METER_W),
            View::Label => {
                let w = self.hud.as_ref().map_or(LABEL_MIN_W, |hud| {
                    let (label, value) = hud_texts(hud);
                    let lw = self.text_width(window, &label, 13.0, FontWeight::MEDIUM);
                    let vw = self.text_width(window, &value, 13.0, FontWeight::BOLD);
                    lw + vw + 96.0
                });
                pill(w.clamp(LABEL_MIN_W, LABEL_MAX_W))
            }
            View::Toast => {
                let extra = if self.toast_has_actions() {
                    TOAST_ACTIONS_H
                } else {
                    0.0
                };
                (TOAST_W, TOAST_H + extra, TOAST_R)
            }
            View::Panel => (
                self.panel_w,
                self.panel_top_h() + self.panel_privacy_h() + self.panel_notes_h() + FOOTER_H,
                PANEL_R,
            ),
            View::Menu => (MENU_W, MENU_TITLE_H + self.menu_list_h() + MENU_PAD, MENU_R),
            View::TimerDone => (TIMER_DONE_W, TIMER_DONE_H, TIMER_DONE_H / 2.0),
        }
    }

    fn text_width(&self, window: &Window, text: &str, size: f32, weight: FontWeight) -> f32 {
        if text.is_empty() {
            return 0.0;
        }
        let mut font = window.text_style().font();
        font.family = self.font.clone();
        font.weight = weight;
        let run = TextRun {
            len: text.len(),
            font,
            color: white(1.0),
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        let line = window.text_system().shape_line(
            SharedString::from(text.to_owned()),
            px(size),
            &[run],
            None,
        );
        f32::from(line.width)
    }

    /// The panel's width: wide enough for the footer, the privacy row and
    /// the top block's clock/date and battery rows.
    fn measure_panel(&self, window: &Window) -> f32 {
        let privacy = if self.privacy_shown() {
            self.privacy_row_w(window)
        } else {
            0.0
        };
        let header = if self.media.is_some() {
            let left = self.text_width(window, &self.clock_text(), 15.0, FontWeight::BOLD)
                + 8.0
                + self.text_width(window, &self.date_text(), 13.0, FontWeight::MEDIUM);
            2.0 * 28.0 + left + 12.0 + self.top_right_w(window, 12.0, 22.0)
        } else {
            let left = self
                .text_width(window, &self.clock_text(), 34.0, FontWeight::BOLD)
                .max(self.text_width(window, &self.date_text(), 13.0, FontWeight::MEDIUM));
            28.0 + left + 12.0 + self.top_right_w(window, 14.0, 26.0) + 24.0
        };
        self.footer_w(window)
            .max(privacy)
            .max(header)
            .clamp(PANEL_W, PANEL_MAX_W)
    }

    /// Measures the compact island's parts with the current data.
    fn measure_compact(&self, window: &Window) -> Compact {
        let icon_and_text = |icon: f32, gap: f32, text: &str| {
            icon + gap + self.text_width(window, text, 12.0, FontWeight::SEMIBOLD)
        };
        // Digits differ in width; measure zeros so the island does not twitch.
        let clock: String = self
            .clock_text()
            .chars()
            .map(|c| if c.is_ascii_digit() { '0' } else { c })
            .collect();
        Compact {
            workspace: self
                .shown_workspace()
                .map_or(0.0, |ws| icon_and_text(13.0, 5.0, ws)),
            layout: self.shown_layout().map_or(0.0, |(_, short)| {
                self.text_width(window, short, 11.0, FontWeight::BOLD) + 12.0
            }),
            clock: self.text_width(window, &clock, 13.0, FontWeight::SEMIBOLD),
            bars: if self.media.is_some() { 18.0 } else { 0.0 },
            rex: if self.shown_rex().is_some() {
                13.0
            } else {
                0.0
            },
            bell: if self.unread > 0 {
                icon_and_text(13.0, 3.0, &self.unread.to_string())
            } else if self.dnd {
                13.0
            } else {
                0.0
            },
            timer: self.timer_text().map_or(0.0, |t| {
                let zeros: String = t
                    .chars()
                    .map(|c| if c.is_ascii_digit() { '0' } else { c })
                    .collect();
                icon_and_text(13.0, 4.0, &zeros)
            }),
            privacy: {
                let n = self.privacy_kinds().len() as f32;
                if n > 0.0 {
                    n * PRIVACY_ICON + (n - 1.0) * PRIVACY_ICON_GAP
                } else {
                    0.0
                }
            },
        }
    }

    /// The kinds of privacy-sensitive use going on: icon, colour, label
    /// and apps, in the order they are shown.
    fn privacy_kinds(&self) -> Vec<(Glyph, [f32; 3], &'static str, &[String])> {
        if !self.cfg.privacy {
            return Vec::new();
        }
        [
            (icons::mic as Glyph, ORANGE, "Microphone", &self.privacy.mic),
            (icons::camera, GREEN, "Camera", &self.privacy.camera),
            (icons::screen, BLUE, "Screen", &self.privacy.screen),
        ]
        .into_iter()
        .filter(|(.., apps)| !apps.is_empty())
        .map(|(icon, color, label, apps)| (icon, color, label, apps.as_slice()))
        .collect()
    }

    /// Advances every animation and says when the next frame is due.
    fn step(&mut self, window: &Window) -> NextFrame {
        let now = Instant::now();
        let dt = self.last_frame.map_or(1.0 / 60.0, |last| {
            now.duration_since(last).as_secs_f64().min(0.05)
        });
        self.last_frame = Some(now);

        self.compact = self.measure_compact(window);
        self.panel_w = self.measure_panel(window);
        let target = self.target_view();
        let (w, h, r) = self.target_size(target, window);
        self.width.set_target(f64::from(w));
        self.height.set_target(f64::from(h));
        self.radius.set_target(f64::from(r));
        let hidden = target == View::Info && self.cfg.idle == IdleStyle::Hidden;
        self.visibility.set_target(if hidden { 0.0 } else { 1.0 });
        let hover = self.hovered && target == View::Info;
        self.hover.set_target(if hover { 1.0 } else { 0.0 });

        for spring in [
            &mut self.width,
            &mut self.height,
            &mut self.radius,
            &mut self.hover,
            &mut self.visibility,
            &mut self.meter,
        ] {
            spring.step(dt);
        }

        // Fade the old content out, swap, fade the new content in.
        if self.shown == target {
            self.content_alpha = (self.content_alpha + dt / CONTENT_FADE_IN).min(1.0);
        } else {
            self.content_alpha -= dt / CONTENT_FADE_OUT;
            if self.content_alpha <= 0.0 {
                self.content_alpha = 0.0;
                self.shown = target;
            }
        }

        let bars_moving = self.step_bars(dt);
        let springs_settled = [
            &self.width,
            &self.height,
            &self.radius,
            &self.hover,
            &self.visibility,
            &self.meter,
        ]
        .iter()
        .all(|s| s.is_settled());
        let settled = springs_settled && self.shown == target && self.content_alpha >= 1.0;
        if !settled {
            NextFrame::Now
        } else if bars_moving {
            NextFrame::Bars
        } else {
            self.last_frame = None;
            NextFrame::Idle
        }
    }

    /// Redraws after `BARS_FRAME`, unless a redraw is already on its way.
    fn schedule_bars_frame(&mut self, cx: &mut Context<Self>) {
        if self.bars_frame_pending {
            return;
        }
        self.bars_frame_pending = true;
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(BARS_FRAME).await;
            let _ = this.update(cx, |me, cx| {
                me.bars_frame_pending = false;
                cx.notify();
            });
        })
        .detach();
    }

    /// Moves the equaliser bars. Returns whether they still move.
    fn step_bars(&mut self, dt: f64) -> bool {
        let visible = match self.shown {
            View::Info => self.cfg.idle == IdleStyle::Info,
            View::Panel => true,
            _ => false,
        };
        let playing = visible && self.media.as_ref().is_some_and(|m| m.playing);
        if playing {
            self.bars_phase += dt;
        }
        let t = self.bars_phase;
        let mut moving = playing;
        for (i, bar) in self.bars.iter_mut().enumerate() {
            let fi = i as f64;
            let target = if playing {
                let a = (t * (5.1 + fi * 1.7) + fi * 1.3).sin().abs();
                let b = (t * (2.3 + fi * 0.9) + fi * 2.1).sin().abs();
                0.25 + 0.75 * (0.6 * a + 0.4 * b)
            } else {
                0.2
            };
            *bar += (target - *bar) * (dt * 18.0).min(1.0);
            moving |= (target - *bar).abs() > 0.002;
        }
        moving && visible
    }

    fn shape(&self) -> Shape {
        let grow = self.hover.value as f32;
        let w = (self.width.value as f32 + HOVER_GROW_W * grow).max(0.0);
        let h = (self.height.value as f32 + HOVER_GROW_H * grow).max(0.0);
        let r = (self.radius.value as f32 + HOVER_GROW_H * grow / 2.0)
            .min(w / 2.0)
            .min(h / 2.0);
        Shape {
            x: (CANVAS_W - w) / 2.0,
            y: 0.0,
            w,
            h,
            r: r.max(0.0),
        }
    }

    /// Lets input through everywhere except on the island itself.
    fn apply_input_region(&mut self, window: &Window) {
        let hidden = self.visibility.target <= 0.0 && self.visibility.value < 0.1;
        let wanted = (!hidden).then(|| {
            let s = self.shape();
            let x = s.x.floor() as i32;
            let y = s.y.floor() as i32;
            [
                x,
                y,
                ((s.x + s.w).ceil() as i32 - x).max(1),
                ((s.y + s.h).ceil() as i32 - y).max(1),
            ]
        });
        if self.applied_input == Some(wanted) {
            return;
        }
        let rects: Vec<gpui::Bounds<Pixels>> = wanted
            .iter()
            .map(|&[x, y, w, h]| {
                gpui::Bounds::new(
                    point(px(x as f32), px(y as f32)),
                    size(px(w as f32), px(h as f32)),
                )
            })
            .collect();
        window.set_input_region(Some(&rects));
        self.applied_input = Some(wanted);
    }

    fn clock_text(&self) -> String {
        let fmt = if self.cfg.clock_24h {
            "%H:%M"
        } else {
            "%-I:%M"
        };
        jiff::Zoned::now().strftime(fmt).to_string()
    }

    /// Today's date in `date_format`, which `Config::parse` has checked.
    fn date_text(&self) -> String {
        jiff::fmt::strtime::format(&self.cfg.date_format, &jiff::Zoned::now()).unwrap_or_default()
    }

    /// The content-local position of a window position.
    fn local(&self, position: Point<Pixels>) -> (f32, f32) {
        let s = self.shape();
        let (ox, oy) = self.content_origin;
        (
            f32::from(position.x) - s.x - ox,
            f32::from(position.y) - s.y - oy,
        )
    }
}

/// The entries at the menu level `path` points to.
fn menu_level<'a>(entries: &'a [MenuEntry], path: &[usize]) -> &'a [MenuEntry] {
    path.iter()
        .try_fold(entries, |level, &i| {
            level.get(i).map(|e| e.children.as_slice())
        })
        .unwrap_or(entries)
}

/// When `Island::step` wants the next frame.
enum NextFrame {
    /// The shape or content is animating: every display frame.
    Now,
    /// Only the level bars move: at `BARS_FRAME`.
    Bars,
    /// Nothing moves until something changes.
    Idle,
}

impl Focusable for Island {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Render for Island {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        for image in self.stale_images.drain(..) {
            // An image that never reached the GPU atlas has nothing to free.
            let _ = window.drop_image(image);
        }
        // Hand the keyboard back when the calendar or the panel closes.
        if !self.calendar_shown() && self.focus_handle.is_focused(window) {
            window.blur(cx);
        }
        match self.step(window) {
            NextFrame::Now => window.request_animation_frame(),
            NextFrame::Bars => self.schedule_bars_frame(cx),
            NextFrame::Idle => {}
        }
        self.apply_input_region(window);

        let s = self.shape();
        let lift = ((s.h - self.cfg.height) / 60.0).clamp(0.0, 1.0);
        let mut island = div()
            .id("island")
            .absolute()
            .left(px(s.x))
            .top(px(s.y))
            .w(px(s.w))
            .h(px(s.h))
            .rounded(px(s.r))
            .bg(rgba(0.0, 0.0, 0.0, 1.0))
            .overflow_hidden()
            .opacity(self.visibility.value.clamp(0.0, 1.0) as f32)
            .on_hover(cx.listener(|me, hovered: &bool, _, cx| me.on_hover(*hovered, cx)))
            .on_scroll(cx.listener(|me, event: &ScrollEvent, _, _| me.on_scroll(event)));
        for button in [MouseButton::Left, MouseButton::Middle, MouseButton::Right] {
            island = island.on_mouse_up(
                button,
                cx.listener(move |me, _: &MouseUpEvent, _, cx| me.on_click(button, cx)),
            );
        }
        if lift > 0.01 {
            island = island.shadow(vec![BoxShadow {
                color: rgba(0.0, 0.0, 0.0, 0.45 * lift),
                offset: point(px(0.0), px(6.0)),
                blur_radius: px(22.0),
                spread_radius: px(0.0),
                inset: false,
            }]);
        }
        // Content is laid out at its view's final size, centred in the island
        // and clipped by it, so it does not reflow while the shape springs.
        let (cw, ch, _) = self.target_size(self.shown, window);
        // Wider shapes centre it; a growing panel reveals it from the top.
        let oy = if s.h >= ch { (s.h - ch) / 2.0 } else { 0.0 };
        self.content_origin = ((s.w - cw) / 2.0, oy);
        let content = div()
            .absolute()
            .left(px(self.content_origin.0))
            .top(px(self.content_origin.1))
            .w(px(cw))
            .h(px(ch))
            .opacity(self.content_alpha.clamp(0.0, 1.0) as f32)
            .child(self.content(window, cx));

        div()
            .size_full()
            .font_family(self.font.clone())
            .child(island.child(content))
    }
}

/// How long a popup stays, and the most it may stay under the pointer. The
/// sender's own time counts when it gives one, within the maximum.
fn toast_lifetime(cfg: &Config, requested: Option<Duration>) -> (Duration, Duration) {
    let max = Duration::from_millis(cfg.notification_max_ms);
    let fallback = Duration::from_millis(cfg.notification_timeout_ms);
    (requested.unwrap_or(fallback).min(max), max)
}

/// Adds a connected device with its battery, or updates the one already
/// known under its stable `id`. A disconnect drops it; a battery update
/// without a reading keeps the last known charge.
fn set_bluetooth_device(
    devices: &mut Vec<BluetoothDevice>,
    id: &str,
    name: &str,
    connected: bool,
    battery: Option<u8>,
) {
    if connected {
        if let Some(d) = devices.iter_mut().find(|d| d.id == id) {
            d.name = name.to_owned();
            if battery.is_some() {
                d.battery = battery;
            }
        } else if let Some(b) = battery {
            devices.push(BluetoothDevice {
                id: id.to_owned(),
                name: name.to_owned(),
                battery: Some(b),
            });
        }
    } else {
        devices.retain(|d| d.id != id);
    }
}

/// The dim label and the bright value of a text activity.
fn hud_texts(hud: &Hud) -> (String, String) {
    match hud {
        Hud::Workspace(name) => ("Workspace".into(), name.clone()),
        Hud::Layout(name) => ("Keyboard".into(), name.clone()),
        Hud::Charging(p) => ("Charging".into(), format!("{p}%")),
        Hud::LowBattery(p) => ("Low Battery".into(), format!("{p}%")),
        Hud::Bluetooth {
            name,
            connected,
            battery,
        } => {
            let label = if *connected {
                "Connected"
            } else {
                "Disconnected"
            };
            let value = match battery {
                Some(p) => format!("{name} · {p}%"),
                None => name.clone(),
            };
            (label.into(), value)
        }
        Hud::Config(None) => ("Config".into(), "Reloaded".into()),
        Hud::Config(Some(e)) => ("Config error".into(), e.clone()),
        Hud::Volume { percent, .. } | Hud::Brightness(percent) => {
            (String::new(), format!("{percent}%"))
        }
    }
}

/// `m:ss`, or `h:mm:ss` from an hour up.
fn format_time(us: i64) -> String {
    let secs = us.max(0) / 1_000_000;
    let (h, m, s) = (secs / 3600, secs / 60 % 60, secs % 60);
    if h > 0 {
        format!("{h}:{m:02}:{s:02}")
    } else {
        format!("{m}:{s:02}")
    }
}

// ------------------------------------------------------ drawing helpers

/// A box of `side` pixels with `glyph` painted in its centre.
fn glyph(side: f32, glyph_size: f32, draw: Glyph, color: Hsla) -> AnyElement {
    canvas(
        |_, _, _| {},
        move |bounds, (), window, _| draw(window, bounds.center(), glyph_size, color),
    )
    .size(px(side))
    .flex_shrink_0()
    .into_any_element()
}

fn text(content: impl Into<SharedString>, size: f32, weight: FontWeight, color: Hsla) -> Div {
    div()
        .text_size(px(size))
        .line_height(px(size * 1.3))
        .font_weight(weight)
        .text_color(color)
        .whitespace_nowrap()
        .child(content.into())
}

fn icon_element(icon: Option<&IconImage>, side: f32, fallback: Glyph) -> AnyElement {
    match icon {
        Some(IconImage::Render(image)) => img(ImageSource::Render(image.clone()))
            .size(px(side))
            .flex_shrink_0()
            .into_any_element(),
        Some(IconImage::Path(path)) => img(path.clone())
            .size(px(side))
            .flex_shrink_0()
            .into_any_element(),
        None => glyph(side, side * 0.7, fallback, white(0.7)),
    }
}

impl Island {
    /// An element that handles its own clicks: they do not reach the island.
    ///
    /// The `id` must be unique among its siblings: GPUI only tracks hover
    /// state, and redraws when it changes, for elements with an id.
    fn button(
        cx: &Context<Self>,
        id: impl Into<ElementId>,
        buttons: &[MouseButton],
        on_click: impl Fn(&mut Self, MouseButton, &mut Context<Self>) + 'static,
    ) -> Stateful<Div> {
        let on_click = Rc::new(on_click);
        let mut el = div().id(id).cursor_pointer();
        for &button in buttons {
            let on_click = Rc::clone(&on_click);
            el = el.on_mouse_up(
                button,
                cx.listener(move |me, _: &MouseUpEvent, _, cx| {
                    cx.stop_propagation();
                    on_click(me, button, cx);
                    cx.notify();
                }),
            );
        }
        el
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::{
        BluetoothDevice, Compact, Hud, MenuEntry, format_time, hud_texts, menu_level,
        set_bluetooth_device, toast_lifetime,
    };
    use crate::config::Config;

    #[test]
    fn formats_times() {
        assert_eq!(format_time(0), "0:00", "zero");
        assert_eq!(format_time(65_000_000), "1:05", "minutes");
        assert_eq!(format_time(3_725_000_000), "1:02:05", "hours");
        assert_eq!(format_time(-5), "0:00", "negative");
    }

    #[test]
    fn popups_always_end() {
        let cfg = Config {
            notification_timeout_ms: 5000,
            notification_max_ms: 10000,
            ..Config::default()
        };
        let secs = Duration::from_secs;
        assert_eq!(toast_lifetime(&cfg, None), (secs(5), secs(10)), "default");
        assert_eq!(
            toast_lifetime(&cfg, Some(secs(2))),
            (secs(2), secs(10)),
            "the sender's time"
        );
        assert_eq!(
            toast_lifetime(&cfg, Some(secs(60))),
            (secs(10), secs(10)),
            "capped"
        );
    }

    #[test]
    fn describes_bluetooth_devices() {
        let hud = |connected, battery| Hud::Bluetooth {
            name: "Headphones".into(),
            connected,
            battery,
        };
        assert_eq!(
            hud_texts(&hud(true, Some(80))),
            ("Connected".into(), "Headphones · 80%".into()),
            "with battery"
        );
        assert_eq!(
            hud_texts(&hud(false, None)),
            ("Disconnected".into(), "Headphones".into()),
            "without battery"
        );
    }

    #[test]
    fn bluetooth_devices_track_events() {
        let mut devices = Vec::new();
        set_bluetooth_device(&mut devices, "dev1", "Headphones", true, Some(80));
        set_bluetooth_device(&mut devices, "dev2", "Mouse", true, None);
        set_bluetooth_device(&mut devices, "dev1", "Headphones", true, Some(65));
        // A later reading with no charge must not erase the known battery.
        set_bluetooth_device(&mut devices, "dev1", "Headphones", true, None);
        // A second device with the same name stays separate.
        set_bluetooth_device(&mut devices, "dev3", "Headphones", true, Some(40));
        assert_eq!(
            devices,
            vec![
                BluetoothDevice {
                    id: "dev1".into(),
                    name: "Headphones".into(),
                    battery: Some(65)
                },
                BluetoothDevice {
                    id: "dev3".into(),
                    name: "Headphones".into(),
                    battery: Some(40)
                }
            ],
            "only devices with a battery are kept, keyed by id"
        );
        set_bluetooth_device(&mut devices, "dev1", "Headphones", false, None);
        assert_eq!(devices.len(), 1, "a disconnect drops only that device");
    }

    #[test]
    fn clock_formats_without_padding() {
        let t: jiff::Zoned = "2026-12-20T09:05:00[UTC]".parse().expect("valid timestamp");
        assert_eq!(t.strftime("%H:%M").to_string(), "09:05", "24 h");
        assert_eq!(t.strftime("%-I:%M").to_string(), "9:05", "12 h");
        assert_eq!(
            t.strftime("%A, %-d %B").to_string(),
            "Sunday, 20 December",
            "date"
        );
    }

    #[test]
    fn compact_keeps_the_clock_centred() {
        let c = Compact {
            workspace: 30.0,
            layout: 20.0,
            clock: 40.0,
            bars: 18.0,
            ..Compact::default()
        };
        assert_eq!(c.left(), 58.0, "two items and a gap");
        assert_eq!(c.right(), 18.0, "one item");
        assert_eq!(
            c.width(),
            2.0 * (14.0 + 58.0 + 12.0) + 40.0,
            "symmetric sides"
        );
        let bare = Compact {
            clock: 40.0,
            ..Compact::default()
        };
        assert_eq!(bare.width(), 108.0, "clock only");
    }

    fn entry(id: i32, children: Vec<MenuEntry>) -> MenuEntry {
        MenuEntry {
            id,
            label: id.to_string(),
            enabled: true,
            separator: false,
            toggle: None,
            children,
        }
    }

    #[test]
    fn walks_menu_levels() {
        let menu = vec![
            entry(1, vec![entry(2, vec![entry(3, vec![])])]),
            entry(4, vec![]),
        ];
        assert_eq!(menu_level(&menu, &[]).len(), 2, "top level");
        assert_eq!(menu_level(&menu, &[0])[0].id, 2, "submenu");
        assert_eq!(menu_level(&menu, &[0, 0])[0].id, 3, "nested");
        assert_eq!(
            menu_level(&menu, &[5]).len(),
            2,
            "bad path falls back to the top"
        );
    }
}
