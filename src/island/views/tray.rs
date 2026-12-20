//! Tray icons in the footer and the menus they open.

use gpui::prelude::*;
use gpui::{Context, Div, FontWeight, MouseButton, Stateful, div, px};

use crate::event::MenuEntry;
use crate::icons;
use crate::island::{
    Island, MENU_ROW_H, MENU_SEP_H, RED, TrayEntry, glyph, icon_element, menu_level, text, tint,
    white,
};

const TRAY_ICON: f32 = 32.0;
const TRAY_GAP: f32 = 2.0;

impl Island {
    /// The tray items with an icon in the footer.
    fn shown_tray_items(&self) -> impl Iterator<Item = &TrayEntry> {
        self.tray_items
            .iter()
            .filter(|e| self.cfg.tray && !e.item.passive)
    }

    /// The width of `tray_icons`.
    pub(super) fn tray_icons_w(&self) -> f32 {
        let n = self.shown_tray_items().count() as f32;
        if n == 0.0 {
            return 0.0;
        }
        n * TRAY_ICON + (n - 1.0) * TRAY_GAP
    }

    /// The footer's tray icons, which open their menus.
    pub(super) fn tray_icons(&self, cx: &Context<Self>) -> Div {
        let mut tray = div()
            .flex()
            .items_center()
            .gap(px(TRAY_GAP))
            .min_w_0()
            .overflow_hidden();
        for (i, entry) in self.shown_tray_items().enumerate() {
            let key = entry.item.key.clone();
            let mut button = Self::button(
                cx,
                ("tray", i),
                &[MouseButton::Left, MouseButton::Middle, MouseButton::Right],
                move |me, b, _| me.tray_click(&key, b),
            )
            .size(px(TRAY_ICON))
            .flex_shrink_0()
            .rounded(px(10.0))
            .hover(|s| s.bg(white(0.12)))
            .relative()
            .flex()
            .items_center()
            .justify_center()
            .child(icon_element(entry.icon.as_ref(), 20.0, icons::dot));
            if entry.item.needs_attention {
                button = button.child(div().absolute().right(px(4.0)).top(px(4.0)).child(glyph(
                    6.0,
                    6.0,
                    icons::dot,
                    tint(RED, 1.0),
                )));
            }
            tray = tray.child(button);
        }
        tray
    }

    /// One level of a tray item's menu.
    pub(super) fn tray_rows(
        entries: &[MenuEntry],
        path: &[usize],
        mut list: Stateful<Div>,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let level = menu_level(entries, path);
        let has_toggles = level.iter().any(|e| e.toggle.is_some());
        for (i, entry) in level.iter().enumerate() {
            if entry.separator {
                list = list.child(
                    div()
                        .h(px(MENU_SEP_H))
                        .flex_shrink_0()
                        .flex()
                        .items_center()
                        .px(px(10.0))
                        .child(div().w_full().h(px(1.0)).bg(white(0.12))),
                );
                continue;
            }
            let color = white(if entry.enabled { 0.95 } else { 0.35 });
            let mut row = Self::button(
                cx,
                ("menu-row", i),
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
            .when(entry.enabled, |d| d.hover(|s| s.bg(white(0.12))));
            if has_toggles {
                row = row.child(match entry.toggle {
                    Some(true) => glyph(16.0, 13.0, icons::check, color),
                    _ => div().size(px(16.0)).flex_shrink_0().into_any_element(),
                });
            }
            row = row.child(
                text(entry.label.clone(), 13.0, FontWeight::MEDIUM, color)
                    .flex_1()
                    .min_w_0()
                    .truncate(),
            );
            if !entry.children.is_empty() {
                row = row.child(glyph(
                    14.0,
                    12.0,
                    |w, c, s, col| icons::chevron(w, c, s, false, col),
                    white(0.5),
                ));
            }
            list = list.child(row);
        }
        list
    }
}
