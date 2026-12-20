//! The audio sink menu and the footer button that opens it.

use gpui::prelude::*;
use gpui::{Context, Div, FontWeight, MouseButton, Stateful, div, px};

use crate::icons;
use crate::island::{FOOTER_BUTTON, GREEN, Island, MENU_ROW_H, Menu, glyph, text, tint, white};

impl Island {
    /// The footer button that opens the sink menu.
    pub(super) fn sinks_footer_button(cx: &Context<Self>) -> Stateful<Div> {
        Self::button(cx, "sinks", &[MouseButton::Left], |me, _, _| {
            me.menu = Some(Menu::Sinks);
        })
        .size(px(FOOTER_BUTTON))
        .rounded(px(FOOTER_BUTTON / 2.0))
        .bg(white(0.12))
        .hover(|s| s.bg(white(0.2)))
        .child(glyph(
            FOOTER_BUTTON,
            17.0,
            |w, c, s, col| icons::speaker(w, c, s, 0.5, false, col),
            white(0.7),
        ))
    }

    /// The audio sinks, the default one checked.
    pub(super) fn sink_rows(&self, mut list: Stateful<Div>, cx: &Context<Self>) -> Stateful<Div> {
        if self.sinks.is_empty() {
            list = list.child(
                div()
                    .h(px(MENU_ROW_H))
                    .flex()
                    .items_center()
                    .px(px(10.0))
                    .child(text(
                        "No audio sinks found",
                        13.0,
                        FontWeight::MEDIUM,
                        white(0.5),
                    )),
            );
        }
        for (i, sink) in self.sinks.iter().enumerate() {
            let is_default = self.default_sink.as_deref() == Some(sink.name.as_str());
            let mut row = Self::button(
                cx,
                ("sink-row", i),
                &[MouseButton::Left],
                move |me, _, cx| {
                    me.menu_pick(i, cx);
                },
            )
            .h(px(MENU_ROW_H))
            .flex_shrink_0()
            .flex()
            .items_center()
            .gap(px(6.0))
            .px(px(10.0))
            .rounded(px(10.0))
            .when(is_default, |d| d.bg(white(0.12)))
            .when(!is_default, |d| d.hover(|s| s.bg(white(0.12))));
            row = row.child(if is_default {
                glyph(16.0, 13.0, icons::check, tint(GREEN, 1.0))
            } else {
                div().size(px(16.0)).flex_shrink_0().into_any_element()
            });
            row = row.child(
                text(
                    sink.description.clone(),
                    13.0,
                    FontWeight::MEDIUM,
                    white(0.95),
                )
                .flex_1()
                .min_w_0()
                .truncate(),
            );
            list = list.child(row);
        }
        list
    }
}
