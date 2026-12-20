//! The panel's row naming what uses the microphone, camera or screen.

use gpui::prelude::*;
use gpui::{AnyElement, FontWeight, div, px};

use crate::island::{Island, PRIVACY_H, glyph, text, tint, white};

impl Island {
    /// Which apps use the microphone, a camera or a screen share.
    pub(super) fn privacy_block(&self) -> AnyElement {
        let mut row = div()
            .h(px(PRIVACY_H))
            .flex_shrink_0()
            .flex()
            .items_center()
            .gap(px(6.0))
            .px(px(14.0));
        for (icon, color, label, apps) in self.privacy_kinds() {
            let names: Vec<&str> = apps
                .iter()
                .map(String::as_str)
                .filter(|n| !n.is_empty())
                .collect();
            let mut chip = div()
                .h(px(28.0))
                .min_w_0()
                .flex()
                .items_center()
                .gap(px(6.0))
                .px(px(10.0))
                .rounded(px(14.0))
                .bg(tint(color, 0.18))
                .child(glyph(13.0, 13.0, icon, tint(color, 1.0)));
            chip = if names.is_empty() {
                chip.child(text(label, 12.0, FontWeight::SEMIBOLD, white(0.95)))
            } else {
                chip.child(
                    text(names.join(", "), 12.0, FontWeight::SEMIBOLD, white(0.95))
                        .min_w_0()
                        .truncate(),
                )
            };
            row = row.child(chip);
        }
        row.into_any_element()
    }
}
