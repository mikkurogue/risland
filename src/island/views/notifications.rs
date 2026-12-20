//! Notifications: the popup toast and the panel's list.

use gpui::prelude::*;
use gpui::{AnyElement, Context, Div, FontWeight, MouseButton, Stateful, div, px};

use crate::icons;
use crate::island::{
    FOOTER_BUTTON, INDIGO, Island, NOTE_GAP, NOTE_H, NOTES_BOTTOM, NOTES_HEADER_H, Note,
    PANEL_NOTES, RED, TOAST_ACTIONS_H, TOAST_H, glyph, icon_element, text, tint, white,
};

/// `now`, `5m`, `3h` or `2d`.
fn ago(elapsed: std::time::Duration) -> String {
    let mins = elapsed.as_secs() / 60;
    match mins {
        0 => "now".to_owned(),
        1..60 => format!("{mins}m"),
        60..1440 => format!("{}h", mins / 60),
        _ => format!("{}d", mins / 1440),
    }
}

impl Island {
    /// A notification popup: click runs its default action, right-click hides it.
    pub(super) fn toast_view(&self, cx: &Context<Self>) -> AnyElement {
        let Some(note) = self.toast_note() else {
            return div().into_any_element();
        };
        let id = note.note.id;
        let critical = note.note.urgency == 2;
        let mut root = Self::button(
            cx,
            "toast",
            &[MouseButton::Left, MouseButton::Right],
            move |me, b, _| {
                if b == MouseButton::Left {
                    me.activate_note(id, "default");
                } else {
                    me.toast = None;
                }
            },
        )
        .size_full()
        .flex()
        .flex_col()
        .child(
            div()
                .h(px(TOAST_H))
                .flex()
                .items_center()
                .pl(px(18.0))
                .pr(px(22.0))
                .gap(px(12.0))
                .child(
                    div()
                        .size(px(40.0))
                        .flex_shrink_0()
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(icon_element(note.icon.as_ref(), 36.0, icons::bell)),
                )
                .child(Self::note_texts(note, 2, critical, false)),
        );
        let actions: Vec<(String, String)> = note
            .note
            .actions
            .iter()
            .filter(|(key, _)| key != "default")
            .take(3)
            .cloned()
            .collect();
        if !actions.is_empty() {
            let mut row = div()
                .h(px(TOAST_ACTIONS_H))
                .flex()
                .items_start()
                .gap(px(8.0))
                .px(px(16.0));
            for (i, (key, label)) in actions.into_iter().enumerate() {
                row = row.child(
                    Self::button(
                        cx,
                        ("toast-action", i),
                        &[MouseButton::Left],
                        move |me, _, _| {
                            me.activate_note(id, &key);
                        },
                    )
                    .flex_1()
                    .h(px(28.0))
                    .rounded(px(14.0))
                    .bg(white(0.14))
                    .hover(|s| s.bg(white(0.22)))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(text(label, 12.0, FontWeight::SEMIBOLD, white(0.95)).truncate()),
                );
            }
            root = root.child(row);
        }
        root.into_any_element()
    }

    /// Summary over body, with the app name (and in the panel, the age)
    /// dimmed beside the summary.
    fn note_texts(note: &Note, body_lines: usize, critical: bool, age: bool) -> Div {
        let n = &note.note;
        let title = if n.summary.is_empty() {
            n.app_name.clone()
        } else {
            n.summary.clone()
        };
        let title_color = if critical { tint(RED, 1.0) } else { white(1.0) };
        let mut head = div().flex().items_center().gap(px(6.0)).min_w_0().child(
            text(title, 13.0, FontWeight::SEMIBOLD, title_color)
                .min_w_0()
                .truncate(),
        );
        if !n.summary.is_empty() && !n.app_name.is_empty() {
            head = head.child(
                text(n.app_name.clone(), 11.0, FontWeight::MEDIUM, white(0.45)).flex_shrink_0(),
            );
        }
        if age {
            head = head.child(div().flex_1()).child(
                text(
                    ago(n.received.elapsed()),
                    11.0,
                    FontWeight::MEDIUM,
                    white(0.4),
                )
                .flex_shrink_0(),
            );
        }
        let mut col = div().flex().flex_col().flex_1().min_w_0().child(head);
        if !n.body.is_empty() {
            let body = n.body.replace('\n', " ");
            col = col.child(
                div()
                    .text_size(px(12.0))
                    .line_height(px(15.0))
                    .text_color(white(0.65))
                    .line_clamp(body_lines)
                    .text_ellipsis()
                    .child(body),
            );
        }
        col
    }

    pub(super) fn notes_block(&self, cx: &Context<Self>) -> AnyElement {
        let count = self.notes.len();
        let title = if count > PANEL_NOTES {
            format!("Notifications · {count}")
        } else {
            "Notifications".to_owned()
        };
        let header = div()
            .h(px(NOTES_HEADER_H))
            .flex()
            .items_center()
            .justify_between()
            .px(px(8.0))
            .child(text(title, 12.0, FontWeight::SEMIBOLD, white(0.55)))
            .child(
                Self::button(cx, "clear-notes", &[MouseButton::Left], |me, _, _| {
                    me.clear_notes()
                })
                .px(px(10.0))
                .rounded(px(10.0))
                .hover(|s| s.bg(white(0.1)))
                .child(text("Clear all", 12.0, FontWeight::SEMIBOLD, white(0.7))),
            );
        let mut list = div()
            .flex()
            .flex_col()
            .gap(px(NOTE_GAP))
            .px(px(10.0))
            .pb(px(NOTES_BOTTOM))
            .flex_shrink_0()
            .child(header);
        for note in self.notes.iter().take(PANEL_NOTES) {
            let id = note.note.id;
            let close = Self::button(cx, "close", &[MouseButton::Left], move |me, _, _| {
                me.remove_note(
                    id,
                    Some(crate::sources::notifications::CloseReason::Dismissed),
                );
            })
            .size(px(22.0))
            .rounded(px(11.0))
            .flex_shrink_0()
            .hover(|s| s.bg(white(0.14)))
            .child(glyph(22.0, 10.0, icons::close, white(0.6)));
            list = list.child(
                Self::button(
                    cx,
                    ("note", u64::from(id)),
                    &[MouseButton::Left],
                    move |me, _, _| {
                        me.activate_note(id, "default");
                    },
                )
                .h(px(NOTE_H))
                .flex()
                .items_center()
                .gap(px(10.0))
                .pl(px(12.0))
                .pr(px(8.0))
                .rounded(px(18.0))
                .bg(white(0.08))
                .hover(|s| s.bg(white(0.12)))
                .child(icon_element(note.icon.as_ref(), 30.0, icons::bell))
                .child(Self::note_texts(note, 1, note.note.urgency == 2, true))
                .child(close),
            );
        }
        list.into_any_element()
    }

    /// The footer's Do Not Disturb toggle.
    pub(super) fn dnd_button(&self, cx: &Context<Self>) -> Stateful<Div> {
        let (bg, hover, fg) = if self.dnd {
            (tint(INDIGO, 1.0), tint(INDIGO, 0.85), white(1.0))
        } else {
            (white(0.12), white(0.2), white(0.7))
        };
        Self::button(cx, "dnd", &[MouseButton::Left], |me, _, _| me.toggle_dnd())
            .size(px(FOOTER_BUTTON))
            .rounded(px(FOOTER_BUTTON / 2.0))
            .bg(bg)
            .hover(move |s| s.bg(hover))
            .child(glyph(FOOTER_BUTTON, 16.0, icons::moon, fg))
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::ago;

    #[test]
    fn formats_ages() {
        assert_eq!(ago(Duration::from_secs(30)), "now", "seconds");
        assert_eq!(ago(Duration::from_secs(300)), "5m", "minutes");
        assert_eq!(ago(Duration::from_secs(3 * 3600)), "3h", "hours");
        assert_eq!(ago(Duration::from_secs(50 * 3600)), "2d", "days");
    }
}
