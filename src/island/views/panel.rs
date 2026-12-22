//! The expanded panel: the clock or header, the blocks under it and the
//! footer.

use gpui::prelude::*;
use gpui::{AnyElement, Context, Div, FontWeight, Window, canvas, div, px};

use crate::event::DeviceKind;
use crate::icons;
use crate::island::{
    FOOTER_BUTTON, FOOTER_GAP, FOOTER_H, FOOTER_PAD, GREEN, Glyph, Island, PANEL_CLOCK_H,
    PANEL_HEADER_H, RED, glyph, text, tint, white,
};

/// The Rex chip: padding, the gap between its parts and its status icon.
const REX_CHIP_PAD: f32 = 10.0;
const REX_CHIP_GAP: f32 = 6.0;
const REX_ICON: f32 = 14.0;
/// A device chip: icon, gap and percent; gap between chips; icon size
/// relative to the row's icon size (the system battery glyph).
const CHIP_GAP: f32 = 4.0;
const CHIPS_GAP: f32 = 8.0;
const DEVICE_ICON_SCALE: f32 = 0.65;
const TOP_RIGHT_GAP: f32 = 6.0;

/// The icon a BlueZ device gets, from its alias/name.
fn bluetooth_kind(name: &str) -> DeviceKind {
    let lower = name.to_ascii_lowercase();
    if [
        "controller",
        "gamepad",
        "game pad",
        "dualshock",
        "dualsense",
    ]
    .iter()
    .any(|word| lower.contains(word))
    {
        DeviceKind::Controller
    } else {
        DeviceKind::Headset
    }
}

impl Island {
    pub(super) fn panel_view(&self, window: &Window, cx: &Context<Self>) -> AnyElement {
        let mut root = div().size_full().flex().flex_col();
        let calendar = self.calendar_shown();
        root = if self.media.is_some() {
            let top = if calendar {
                self.calendar_block(window, cx)
            } else {
                self.media_block(cx)
            };
            root.child(self.header_block(cx)).child(top)
        } else if calendar {
            root.child(self.calendar_block(window, cx))
        } else {
            root.child(self.clock_block(cx))
        };
        if self.privacy_shown() {
            root = root.child(self.privacy_block());
        }
        if !self.notes.is_empty() {
            root = root.child(self.notes_block(cx));
        }
        root.child(self.footer(cx)).into_any_element()
    }

    /// The time, date and battery in one row, above the media player.
    fn header_block(&self, cx: &Context<Self>) -> AnyElement {
        let mut root = div()
            .w_full()
            .h(px(PANEL_HEADER_H))
            .flex_shrink_0()
            .flex()
            .items_end()
            .justify_between()
            .px(px(28.0))
            .child(
                div()
                    .flex()
                    .items_baseline()
                    .gap(px(8.0))
                    .child(text(self.clock_text(), 15.0, FontWeight::BOLD, white(1.0)))
                    .child(self.date_button(
                        cx,
                        self.date_text(),
                        13.0,
                        FontWeight::MEDIUM,
                        white(0.6),
                    )),
            );
        if let Some(row) = self.top_right(12.0, 22.0) {
            root = root.child(row);
        }
        root.into_any_element()
    }

    fn clock_block(&self, cx: &Context<Self>) -> AnyElement {
        let mut root = div()
            .w_full()
            .h(px(PANEL_CLOCK_H))
            .flex_shrink_0()
            .relative()
            .child(div().absolute().left(px(28.0)).top(px(20.0)).child(text(
                self.clock_text(),
                34.0,
                FontWeight::BOLD,
                white(1.0),
            )))
            .child(
                div()
                    .absolute()
                    .left(px(28.0))
                    .top(px(68.0))
                    .child(self.date_button(
                        cx,
                        self.date_text(),
                        13.0,
                        FontWeight::MEDIUM,
                        white(0.6),
                    )),
            );
        if let Some(row) = self.top_right(14.0, 26.0) {
            root = root.child(div().absolute().right(px(24.0)).top(px(32.0)).child(row));
        }
        root.into_any_element()
    }

    /// Battery percentage and icon, with a bolt while charging. `text_size`
    /// sizes the label and bolt, `icon_size` the battery glyph.
    fn battery_row(&self, text_size: f32, icon_size: f32) -> Option<Div> {
        let (percent, charging) = self.battery?;
        let fill = if charging {
            tint(GREEN, 1.0)
        } else if percent <= 20 {
            tint(RED, 1.0)
        } else {
            white(1.0)
        };
        let level = f32::from(percent) / 100.0;
        let icon = canvas(
            |_, _, _| {},
            move |bounds, (), window, _| {
                icons::battery(window, bounds.center(), icon_size, level, white(0.5), fill);
            },
        )
        .w(px(icon_size + 4.0))
        .h(px(icon_size * 0.77));
        let mut row = div().flex().items_center().gap(px(6.0));
        if charging {
            row = row.child(glyph(text_size, text_size, icons::bolt, tint(GREEN, 1.0)));
        }
        Some(
            row.child(text(
                format!("{percent}%"),
                text_size,
                FontWeight::SEMIBOLD,
                white(1.0),
            ))
            .child(icon),
        )
    }

    /// The connected devices to show as chips, in order.
    fn device_chips(&self) -> Vec<(DeviceKind, u8)> {
        let mut chips = Vec::new();
        if self.cfg.devices {
            chips.extend(
                self.peripheral_batteries
                    .iter()
                    .map(|d| (d.kind, d.battery)),
            );
        }
        if self.cfg.bluetooth {
            chips.extend(
                self.bluetooth_devices
                    .iter()
                    .filter_map(|d| d.battery.map(|percent| (bluetooth_kind(&d.name), percent))),
            );
        }
        chips
    }

    /// One chip per connected device: the device's icon, then the percent.
    fn device_row(&self, text_size: f32, icon_size: f32) -> Option<Div> {
        let chips = self.device_chips();
        if chips.is_empty() {
            return None;
        }
        let side = icon_size * DEVICE_ICON_SCALE;
        let mut row = div().flex().items_center().gap(px(CHIPS_GAP));
        for (kind, percent) in chips {
            let color = if percent <= 20 {
                tint(RED, 1.0)
            } else {
                white(0.9)
            };
            let draw: Glyph = match kind {
                DeviceKind::Headset => icons::headphones,
                DeviceKind::Controller => icons::gamepad,
            };
            row = row.child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(CHIP_GAP))
                    .child(glyph(side, side, draw, color))
                    .child(text(
                        format!("{percent}%"),
                        text_size,
                        FontWeight::SEMIBOLD,
                        white(1.0),
                    )),
            );
        }
        Some(row)
    }

    /// The rows shown on the top-right of the panel's top block: the system
    /// battery, and the connected devices' batteries.
    fn top_right(&self, text_size: f32, icon_size: f32) -> Option<Div> {
        let battery = self.battery_row(text_size, icon_size);
        let devices = self.device_row(text_size, icon_size);
        if battery.is_none() && devices.is_none() {
            return None;
        }
        let mut row = div().flex().items_center().gap(px(TOP_RIGHT_GAP));
        if let Some(b) = battery {
            row = row.child(b);
        }
        if let Some(b) = devices {
            row = row.child(b);
        }
        Some(row)
    }

    fn battery_row_w(&self, window: &Window, text_size: f32, icon_size: f32) -> f32 {
        let Some((percent, charging)) = self.battery else {
            return 0.0;
        };
        let mut total = self.text_width(
            window,
            &format!("{percent}%"),
            text_size,
            FontWeight::SEMIBOLD,
        ) + TOP_RIGHT_GAP
            + (icon_size + 4.0);
        if charging {
            total += text_size + TOP_RIGHT_GAP;
        }
        total
    }

    fn device_row_w(&self, window: &Window, text_size: f32, icon_size: f32) -> f32 {
        let chips = self.device_chips();
        if chips.is_empty() {
            return 0.0;
        }
        let side = icon_size * DEVICE_ICON_SCALE;
        let mut total = 0.0;
        for (i, (_, percent)) in chips.iter().enumerate() {
            if i > 0 {
                total += CHIPS_GAP;
            }
            total += side
                + CHIP_GAP
                + self.text_width(
                    window,
                    &format!("{percent}%"),
                    text_size,
                    FontWeight::SEMIBOLD,
                );
        }
        total
    }

    /// The width `top_right` needs, as `top_right` lays it out.
    pub(in crate::island) fn top_right_w(
        &self,
        window: &Window,
        text_size: f32,
        icon_size: f32,
    ) -> f32 {
        let battery = self.battery_row_w(window, text_size, icon_size);
        let devices = self.device_row_w(window, text_size, icon_size);
        if battery == 0.0 && devices == 0.0 {
            return 0.0;
        }
        if battery > 0.0 && devices > 0.0 {
            battery + TOP_RIGHT_GAP + devices
        } else {
            battery + devices
        }
    }

    /// The footer's width with everything in it, as `footer` lays it out.
    pub(in crate::island) fn footer_w(&self, window: &Window) -> f32 {
        let mut items = Vec::new();
        if let Some(status) = self.shown_rex() {
            let mut chip = 2.0 * REX_CHIP_PAD
                + REX_ICON
                + REX_CHIP_GAP
                + self.text_width(window, "Rex", 12.0, FontWeight::SEMIBOLD);
            if status.is_none() {
                chip += REX_CHIP_GAP + self.text_width(window, "offline", 12.0, FontWeight::MEDIUM);
            }
            items.push(chip);
        }
        if self.cfg.timer {
            items.push(self.timer_footer_button_w(window));
        }
        if self.cfg.sink_switching {
            items.push(FOOTER_BUTTON);
        }
        if self.cfg.notifications {
            items.push(FOOTER_BUTTON);
        }
        items.push(FOOTER_BUTTON); // power
        let tray = self.tray_icons_w();
        if tray > 0.0 {
            items.push(tray);
        }
        let gaps = (items.len() - 1) as f32 * FOOTER_GAP;
        2.0 * FOOTER_PAD + items.iter().sum::<f32>() + gaps
    }

    /// Tray icons, Rex status and each feature's button.
    fn footer(&self, cx: &Context<Self>) -> AnyElement {
        let tray = self.tray_icons(cx);

        let mut right = div()
            .flex()
            .items_center()
            .gap(px(FOOTER_GAP))
            .flex_shrink_0();
        if let Some(status) = self.shown_rex() {
            let color = if status.is_some() {
                tint(GREEN, 1.0)
            } else {
                tint(RED, 0.9)
            };
            let mut chip = div()
                .h(px(28.0))
                .px(px(REX_CHIP_PAD))
                .rounded(px(14.0))
                .bg(white(0.08))
                .flex()
                .items_center()
                .gap(px(REX_CHIP_GAP))
                .child(glyph(REX_ICON, REX_ICON, icons::rex, color))
                .child(text("Rex", 12.0, FontWeight::SEMIBOLD, white(0.9)));
            if status.is_none() {
                chip = chip.child(text("offline", 12.0, FontWeight::MEDIUM, white(0.55)));
            }
            right = right.child(chip);
        }
        if self.cfg.timer {
            right = right.child(self.timer_footer_button(cx));
        }
        if self.cfg.sink_switching {
            right = right.child(Self::sinks_footer_button(cx));
        }
        if self.cfg.notifications {
            right = right.child(self.dnd_button(cx));
        }
        right = right.child(Self::power_button(cx));

        div()
            .h(px(FOOTER_H))
            .flex_shrink_0()
            .flex()
            .items_center()
            .justify_between()
            .gap(px(FOOTER_GAP))
            .px(px(FOOTER_PAD))
            .child(tray)
            .child(right)
            .into_any_element()
    }
}
