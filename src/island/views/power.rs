//! The power menu and the footer button that opens it.

use gpui::prelude::*;
use gpui::{Context, Div, FontWeight, MouseButton, Stateful, div, px};

use crate::event::PowerAction;
use crate::icons;
use crate::island::{FOOTER_BUTTON, Island, MENU_ROW_H, RED, glyph, text, tint, white};

impl Island {
    /// The footer button that opens the power menu.
    pub(super) fn power_button(cx: &Context<Self>) -> Stateful<Div> {
        Self::button(cx, "power", &[MouseButton::Left], |me, _, _| {
            me.open_power_menu()
        })
        .size(px(FOOTER_BUTTON))
        .rounded(px(FOOTER_BUTTON / 2.0))
        .bg(white(0.12))
        .hover(|s| s.bg(tint(RED, 0.85)))
        .child(glyph(FOOTER_BUTTON, 16.0, icons::power, white(1.0)))
    }

    /// The power menu's rows: "Loading…" until the actions are read.
    pub(super) fn power_rows(
        &self,
        actions: &[PowerAction],
        armed: Option<usize>,
        mut list: Stateful<Div>,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        if actions.is_empty() {
            list = list.child(
                div()
                    .h(px(MENU_ROW_H))
                    .flex()
                    .items_center()
                    .px(px(10.0))
                    .child(text("Loading…", 13.0, FontWeight::MEDIUM, white(0.5))),
            );
        }
        for (i, action) in actions.iter().enumerate() {
            let is_armed = armed == Some(i);
            let label = if is_armed {
                format!("Click again to {}", action.label.to_lowercase())
            } else {
                action.label.clone()
            };
            let row = Self::button(
                cx,
                ("power-row", i),
                &[MouseButton::Left],
                move |me, _, cx| {
                    me.menu_pick(i, cx);
                },
            )
            .h(px(MENU_ROW_H))
            .flex_shrink_0()
            .flex()
            .items_center()
            .px(px(10.0))
            .rounded(px(10.0))
            .when(is_armed, |d| d.bg(tint(RED, 0.85)))
            .when(!is_armed, |d| d.hover(|s| s.bg(white(0.12))))
            .child(text(label, 13.0, FontWeight::MEDIUM, white(0.95)).truncate());
            list = list.child(row);
        }
        list
    }
}
