//! The panel's row naming what uses the microphone, camera or screen.

use gpui::prelude::*;
use gpui::{AnyElement, FontWeight, Window, div, px};

use crate::island::{Island, PRIVACY_H, glyph, text, tint, white};

/// Padding at the row's ends and between its chips.
const ROW_PAD: f32 = 14.0;
const ROW_GAP: f32 = 6.0;
/// A chip: padding, its icon, and the gap between icon and text.
const CHIP_PAD: f32 = 10.0;
const CHIP_ICON: f32 = 13.0;
const CHIP_GAP: f32 = 6.0;

impl Island {
    /// Which apps use the microphone, a camera or a screen share.
    pub(super) fn privacy_block(&self) -> AnyElement {
        let mut row = div()
            .h(px(PRIVACY_H))
            .flex_shrink_0()
            .flex()
            .items_center()
            .gap(px(ROW_GAP))
            .px(px(ROW_PAD));
        for (icon, color, label) in self.privacy_chips() {
            row = row.child(
                div()
                    .h(px(28.0))
                    .min_w_0()
                    .flex()
                    .items_center()
                    .gap(px(CHIP_GAP))
                    .px(px(CHIP_PAD))
                    .rounded(px(14.0))
                    .bg(tint(color, 0.18))
                    .child(glyph(CHIP_ICON, CHIP_ICON, icon, tint(color, 1.0)))
                    .child(
                        text(label, 12.0, FontWeight::SEMIBOLD, white(0.95))
                            .min_w_0()
                            .truncate(),
                    ),
            );
        }
        row.into_any_element()
    }

    /// The width `privacy_block` needs to show every chip in full.
    pub(in crate::island) fn privacy_row_w(&self, window: &Window) -> f32 {
        let chips: Vec<f32> = self
            .privacy_chips()
            .into_iter()
            .map(|(.., label)| {
                2.0 * CHIP_PAD
                    + CHIP_ICON
                    + CHIP_GAP
                    + self.text_width(window, &label, 12.0, FontWeight::SEMIBOLD)
            })
            .collect();
        if chips.is_empty() {
            return 0.0;
        }
        2.0 * ROW_PAD + chips.iter().sum::<f32>() + (chips.len() - 1) as f32 * ROW_GAP
    }

    /// Each kind in use: its icon, colour, and the apps using it, or the
    /// kind's name when no app is named.
    fn privacy_chips(&self) -> Vec<(crate::island::Glyph, [f32; 3], String)> {
        self.privacy_kinds()
            .into_iter()
            .map(|(icon, color, label, apps)| {
                let names: Vec<&str> = apps
                    .iter()
                    .map(String::as_str)
                    .filter(|n| !n.is_empty())
                    .collect();
                let text = if names.is_empty() {
                    label.to_owned()
                } else {
                    names.join(", ")
                };
                (icon, color, text)
            })
            .collect()
    }
}
