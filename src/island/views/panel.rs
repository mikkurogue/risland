//! The expanded panel: the clock or header, the blocks under it and the
//! footer.

use gpui::prelude::*;
use gpui::{AnyElement, Context, Div, FontWeight, Window, canvas, div, px};

use crate::icons;
use crate::island::{
    FOOTER_BUTTON, FOOTER_GAP, FOOTER_H, FOOTER_PAD, GREEN, Island, PANEL_CLOCK_H, PANEL_HEADER_H,
    RED, glyph, text, tint, white,
};

/// The Rex chip: padding, the gap between its parts and its status icon.
const REX_CHIP_PAD: f32 = 10.0;
const REX_CHIP_GAP: f32 = 6.0;
const REX_ICON: f32 = 14.0;

impl Island {
    pub(super) fn panel_view(&self, cx: &Context<Self>) -> AnyElement {
        let mut root = div().size_full().flex().flex_col();
        root = if self.media.is_some() {
            root.child(self.header_block()).child(self.media_block(cx))
        } else {
            root.child(self.clock_block())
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
    fn header_block(&self) -> AnyElement {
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
                    .child(text(self.date_text(), 13.0, FontWeight::MEDIUM, white(0.6))),
            );
        if let Some(row) = self.top_right(12.0, 22.0) {
            root = root.child(row);
        }
        root.into_any_element()
    }

    fn clock_block(&self) -> AnyElement {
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
            .child(div().absolute().left(px(28.0)).top(px(68.0)).child(text(
                self.date_text(),
                13.0,
                FontWeight::MEDIUM,
                white(0.6),
            )));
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

    /// One chip per connected Bluetooth device with a battery: the battery
    /// glyph at the device's level, then the percent.
    fn bluetooth_row(&self, text_size: f32, icon_size: f32) -> Option<Div> {
        if !self.bluetooth_devices.iter().any(|d| d.battery.is_some()) {
            return None;
        }
        let mut row = div().flex().items_center().gap(px(6.0));
        for d in &self.bluetooth_devices {
            if let Some(percent) = d.battery {
                let level = f32::from(percent) / 100.0;
                let fill = if percent <= 20 {
                    tint(RED, 1.0)
                } else {
                    white(1.0)
                };
                let icon = canvas(
                    |_, _, _| {},
                    move |bounds, (), window, _| {
                        icons::battery(window, bounds.center(), icon_size, level, white(0.5), fill);
                    },
                )
                .w(px(icon_size + 4.0))
                .h(px(icon_size * 0.77));
                row = row.child(icon).child(text(
                    format!("{percent}%"),
                    text_size,
                    FontWeight::SEMIBOLD,
                    white(1.0),
                ));
            }
        }
        Some(row)
    }

    /// The rows shown on the top-right of the panel's top block: the system
    /// battery, and the Bluetooth devices' batteries.
    fn top_right(&self, text_size: f32, icon_size: f32) -> Option<Div> {
        let battery = self.battery_row(text_size, icon_size);
        let bluetooth = self.bluetooth_row(text_size, icon_size);
        if battery.is_none() && bluetooth.is_none() {
            return None;
        }
        let mut row = div().flex().items_center().gap(px(6.0));
        if let Some(b) = battery {
            row = row.child(b);
        }
        if let Some(b) = bluetooth {
            row = row.child(b);
        }
        Some(row)
    }

    /// The width `bluetooth_row` needs, as `bluetooth_row` lays it out.
    pub(in crate::island) fn bluetooth_row_w(
        &self,
        window: &Window,
        text_size: f32,
        icon_size: f32,
    ) -> f32 {
        let mut total = 0.0;
        let mut first = true;
        for d in &self.bluetooth_devices {
            if let Some(percent) = d.battery {
                if !first {
                    total += 6.0; // gap between the chips
                }
                first = false;
                // Each chip: the glyph, a gap, and the percent.
                total += (icon_size + 4.0)
                    + 6.0
                    + self.text_width(
                        window,
                        &format!("{percent}%"),
                        text_size,
                        FontWeight::SEMIBOLD,
                    );
            }
        }
        total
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
