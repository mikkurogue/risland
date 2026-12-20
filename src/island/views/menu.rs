//! The menu frame: its title row and scrolling list, filled by the menu's
//! feature.

use gpui::prelude::*;
use gpui::{AnyElement, Context, FontWeight, MouseButton, div, px};

use crate::icons;
use crate::island::{
    Glyph, Island, MENU_MAX_LIST_H, MENU_PAD, MENU_TITLE_H, Menu, glyph, text, white,
};

impl Island {
    pub(super) fn menu_view(&self, cx: &Context<Self>) -> AnyElement {
        let Some(menu) = &self.menu else {
            return div().into_any_element();
        };
        let (title, back, icon): (String, bool, Option<Glyph>) = match menu {
            Menu::Power { .. } => ("Power".to_owned(), false, Some(icons::power)),
            Menu::Timer => ("Timer".to_owned(), false, Some(icons::timer)),
            Menu::Sinks => (
                "Audio".to_owned(),
                false,
                Some(|w, c, s, col| icons::speaker(w, c, s, 0.5, false, col)),
            ),
            Menu::Tray { title, path, .. } => {
                let title = if title.is_empty() { "Menu" } else { title };
                (title.to_owned(), !path.is_empty(), None)
            }
        };
        let mut head = div()
            .h(px(MENU_TITLE_H))
            .flex_shrink_0()
            .flex()
            .items_center()
            .gap(px(8.0))
            .px(px(16.0));
        head = if back {
            head.child(
                Self::button(cx, "menu-back", &[MouseButton::Left], |me, _, _| {
                    me.menu_back()
                })
                .size(px(24.0))
                .rounded(px(12.0))
                .hover(|s| s.bg(white(0.12)))
                .child(glyph(
                    24.0,
                    14.0,
                    |w, c, s, col| icons::chevron(w, c, s, true, col),
                    white(0.8),
                )),
            )
        } else if let Some(icon) = icon {
            head.child(glyph(20.0, 15.0, icon, white(0.7)))
        } else {
            head
        };
        head = head
            .child(
                text(title, 14.0, FontWeight::BOLD, white(1.0))
                    .flex_1()
                    .min_w_0()
                    .truncate(),
            )
            .child(
                Self::button(cx, "menu-close", &[MouseButton::Left], |me, _, _| {
                    me.menu = None
                })
                .size(px(24.0))
                .rounded(px(12.0))
                .hover(|s| s.bg(white(0.12)))
                .child(glyph(24.0, 10.0, icons::close, white(0.6))),
            );

        let mut list = div()
            .id("menu-list")
            .flex()
            .flex_col()
            .px(px(MENU_PAD))
            .max_h(px(MENU_MAX_LIST_H))
            .overflow_y_scroll();
        match menu {
            Menu::Power { actions, armed } => {
                list = self.power_rows(actions, *armed, list, cx);
            }
            Menu::Tray { entries, path, .. } => {
                list = Self::tray_rows(entries, path, list, cx);
            }
            Menu::Sinks => {
                list = self.sink_rows(list, cx);
            }
            Menu::Timer => {
                return div()
                    .size_full()
                    .flex()
                    .flex_col()
                    .child(head)
                    .child(self.timer_menu(cx))
                    .into_any_element();
            }
        }
        div()
            .size_full()
            .flex()
            .flex_col()
            .child(head)
            .child(list)
            .into_any_element()
    }
}
