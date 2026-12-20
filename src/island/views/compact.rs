//! The compact island: the idle info row, the volume and brightness
//! meters, and the one-line labels.

use gpui::prelude::*;
use gpui::{AnyElement, FontWeight, Hsla, canvas, div, px, relative};

use crate::config::IdleStyle;
use crate::icons;
use crate::island::{
    BLUE, COMPACT_GAP, COMPACT_ITEM_GAP, COMPACT_PAD, GREEN, Glyph, Hud, INDIGO, Island, ORANGE,
    PRIVACY_ICON, PRIVACY_ICON_GAP, RED, View, glyph, hud_texts, text, tint, white,
};

impl Island {
    /// Workspace and layout left, the clock centred, status dots right.
    pub(super) fn info_view(&self) -> AnyElement {
        if self.cfg.idle != IdleStyle::Info {
            return div().into_any_element();
        }
        let clock = text(self.clock_text(), 13.0, FontWeight::SEMIBOLD, white(1.0));
        let side = self.compact.side();
        if side <= 0.0 {
            return div()
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .child(clock)
                .into_any_element();
        }
        let group = || {
            div()
                .w(px(side))
                .flex()
                .items_center()
                .gap(px(COMPACT_ITEM_GAP))
        };

        let mut left = group().justify_start();
        if let Some(ws) = self.shown_workspace() {
            left = left.child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(5.0))
                    .child(glyph(13.0, 12.0, icons::workspaces, white(0.55)))
                    .child(text(ws.to_owned(), 12.0, FontWeight::SEMIBOLD, white(0.9))),
            );
        }
        if let Some((_, short)) = self.shown_layout() {
            left = left.child(
                div()
                    .px(px(6.0))
                    .rounded(px(6.0))
                    .bg(white(0.14))
                    .child(text(short.clone(), 11.0, FontWeight::BOLD, white(0.85))),
            );
        }

        let mut right = group().justify_end();
        if let (Some(t), Some(left)) = (self.timer, self.timer_text()) {
            let color = if t.paused() {
                white(0.5)
            } else {
                tint(ORANGE, 1.0)
            };
            right = right.child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(4.0))
                    .child(glyph(13.0, 13.0, icons::timer, color))
                    .child(text(left, 12.0, FontWeight::SEMIBOLD, color)),
            );
        }
        if self.media.is_some() {
            right = right.child(self.bars_element(18.0, 14.0));
        }
        if let Some(status) = self.shown_rex() {
            let color = if status.is_some() {
                tint(GREEN, 1.0)
            } else {
                tint(RED, 0.9)
            };
            let mut rex =
                div()
                    .flex()
                    .items_center()
                    .gap(px(4.0))
                    .child(glyph(7.0, 7.0, icons::dot, color));
            if let Some(status) = status.as_ref().filter(|s| !s.clients.is_empty()) {
                rex = rex.child(text(
                    status.clients.len().to_string(),
                    12.0,
                    FontWeight::SEMIBOLD,
                    white(0.9),
                ));
            }
            right = right.child(rex);
        }
        // The moon replaces the bell while Do Not Disturb is on, and shows
        // even with nothing unread so the mode is never forgotten.
        if self.unread > 0 || self.dnd {
            let (icon, color): (Glyph, Hsla) = if self.dnd {
                (icons::moon, tint(INDIGO, 1.0))
            } else {
                (icons::bell, white(0.9))
            };
            let mut bell = div()
                .flex()
                .items_center()
                .gap(px(3.0))
                .child(glyph(13.0, 12.0, icon, color));
            if self.unread > 0 {
                bell = bell.child(text(
                    self.unread.to_string(),
                    12.0,
                    FontWeight::SEMIBOLD,
                    white(0.9),
                ));
            }
            right = right.child(bell);
        }
        let privacy = self.privacy_kinds();
        if !privacy.is_empty() {
            let mut dots = div().flex().items_center().gap(px(PRIVACY_ICON_GAP));
            for (icon, color, ..) in privacy {
                dots = dots.child(glyph(PRIVACY_ICON, PRIVACY_ICON, icon, tint(color, 1.0)));
            }
            right = right.child(dots);
        }

        div()
            .size_full()
            .flex()
            .items_center()
            .justify_between()
            .px(px(COMPACT_PAD))
            .child(left)
            .child(div().px(px(COMPACT_GAP)).child(clock))
            .child(right)
            .into_any_element()
    }

    pub(super) fn meter_view(&self) -> AnyElement {
        let (percent, muted) = match &self.hud {
            Some(Hud::Volume { percent, muted }) => (*percent, *muted),
            Some(Hud::Brightness(percent)) => (*percent, false),
            _ => (0, false),
        };
        let brightness = self.shown == View::Brightness;
        let icon = canvas(
            |_, _, _| {},
            move |bounds, (), window, _| {
                let c = bounds.center();
                if brightness {
                    icons::sun(window, c, 18.0, white(1.0));
                } else {
                    let level = if muted { 0.0 } else { percent as f32 / 100.0 };
                    icons::speaker(window, c, 17.0, level, muted, white(1.0));
                }
            },
        )
        .size(px(22.0))
        .flex_shrink_0();
        let fill = self.meter.value.clamp(0.0, 1.0) as f32;
        let bar = div()
            .flex_1()
            .h(px(6.0))
            .rounded(px(3.0))
            .bg(white(0.2))
            .overflow_hidden()
            .child(
                div()
                    .h_full()
                    .w(relative(fill))
                    .bg(white(if muted { 0.35 } else { 1.0 })),
            );
        div()
            .size_full()
            .flex()
            .items_center()
            .pl(px(15.0))
            .pr(px(18.0))
            .gap(px(12.0))
            .child(icon)
            .child(bar)
            .child(
                text(
                    format!("{percent}%"),
                    13.0,
                    FontWeight::SEMIBOLD,
                    white(1.0),
                )
                .w(px(36.0))
                .flex()
                .justify_end(),
            )
            .into_any_element()
    }

    pub(super) fn label_view(&self) -> AnyElement {
        let Some(hud) = self.hud.clone() else {
            return div().into_any_element();
        };
        let (label, value) = hud_texts(&hud);
        let color = match hud {
            Hud::Charging(_) => tint(GREEN, 1.0),
            Hud::LowBattery(_) | Hud::Config(Some(_)) => tint(RED, 1.0),
            _ => white(1.0),
        };
        let label_color = match hud {
            Hud::Charging(_) | Hud::LowBattery(_) => color,
            _ => white(0.6),
        };
        let icon = canvas(
            |_, _, _| {},
            move |bounds, (), window, _| {
                let c = bounds.center();
                match &hud {
                    Hud::Workspace(_) => icons::workspaces(window, c, 15.0, white(1.0)),
                    Hud::Layout(_) => icons::keyboard(window, c, 18.0, white(1.0)),
                    Hud::Charging(_) => icons::bolt(window, c, 18.0, color),
                    Hud::LowBattery(p) => {
                        let level = f32::from(*p) / 100.0;
                        icons::battery(window, c, 22.0, level, white(0.5), color);
                    }
                    Hud::Bluetooth { connected, .. } => {
                        let color = if *connected {
                            tint(BLUE, 1.0)
                        } else {
                            white(0.5)
                        };
                        icons::bluetooth(window, c, 18.0, color);
                    }
                    Hud::Config(None) => icons::check(window, c, 18.0, tint(GREEN, 1.0)),
                    Hud::Config(Some(_)) => icons::close(window, c, 16.0, tint(RED, 1.0)),
                    Hud::Volume { .. } | Hud::Brightness(_) => {}
                }
            },
        )
        .size(px(22.0))
        .flex_shrink_0();
        div()
            .size_full()
            .flex()
            .items_center()
            .pl(px(15.0))
            .pr(px(20.0))
            .gap(px(10.0))
            .child(icon)
            .child(text(label, 13.0, FontWeight::MEDIUM, label_color).flex_shrink_0())
            .child(div().flex_1())
            .child(
                text(value, 13.0, FontWeight::BOLD, color)
                    .min_w_0()
                    .truncate(),
            )
            .into_any_element()
    }
}
