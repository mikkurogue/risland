//! The timer: its menu, wheels and the alert when it runs out.

use std::time::Duration;

use gpui::prelude::*;
use gpui::{
    AnyElement, Context, Div, FontWeight, Hsla, MouseButton, ScrollEvent, Stateful, Window, div, px,
};

use crate::icons;
use crate::island::{
    FOOTER_BUTTON, GREEN, Island, MENU_PAD, Menu, ORANGE, PICKER_H, PICKER_ROW_H, RECENT_ROW_H,
    RECENTS_HEADER_H, TIMER_BUTTON_H, TIMER_CLOCK_H, TIMER_GAP, glyph, text, tint, white,
};
use crate::timer;

/// The footer's timer button while a timer runs: icon and time left.
const TIMER_PILL_PL: f32 = 10.0;
const TIMER_PILL_PR: f32 = 12.0;
const TIMER_PILL_GAP: f32 = 5.0;
const TIMER_PILL_ICON: f32 = 16.0;

impl Island {
    /// A pill-shaped text button for the timer.
    fn timer_button(
        cx: &Context<Self>,
        id: &'static str,
        label: &str,
        bg: Hsla,
        fg: Hsla,
        on_click: impl Fn(&mut Self) + 'static,
    ) -> Stateful<Div> {
        Self::button(cx, id, &[MouseButton::Left], move |me, _, _| on_click(me))
            .h(px(TIMER_BUTTON_H))
            .rounded(px(TIMER_BUTTON_H / 2.0))
            .flex()
            .items_center()
            .justify_center()
            .bg(bg)
            .hover(move |s| s.bg(bg.opacity(0.8)))
            .child(text(label.to_owned(), 14.0, FontWeight::SEMIBOLD, fg))
    }

    /// The timer menu's body: wheels to set a time, or the running timer.
    pub(super) fn timer_menu(&self, cx: &Context<Self>) -> AnyElement {
        let body = div()
            .flex()
            .flex_col()
            .gap(px(TIMER_GAP))
            .px(px(MENU_PAD + 6.0));
        let Some(t) = self.timer else {
            return self.timer_setup(cx, body);
        };

        let ringing = self.timer_ringing();
        let caption = if ringing {
            "Done".to_owned()
        } else if t.paused() {
            format!("Paused · {}", timer::describe(t.total))
        } else {
            timer::describe(t.total)
        };
        let clock = div()
            .h(px(TIMER_CLOCK_H))
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .child(text(
                self.timer_text().unwrap_or_default(),
                40.0,
                FontWeight::BOLD,
                if t.paused() { white(0.6) } else { white(1.0) },
            ))
            .child(text(caption, 13.0, FontWeight::MEDIUM, white(0.55)));
        let orange = tint(ORANGE, 1.0);
        let (left, right) = if ringing {
            let total = t.total;
            (
                Self::timer_button(cx, "timer-repeat", "Repeat", white(0.14), white(0.95), {
                    move |me| me.start_timer(total)
                }),
                Self::timer_button(cx, "timer-stop", "Stop", orange, white(1.0), |me| {
                    me.stop_timer()
                }),
            )
        } else {
            let label = if t.paused() { "Resume" } else { "Pause" };
            (
                Self::timer_button(
                    cx,
                    "timer-cancel",
                    "Cancel",
                    white(0.14),
                    white(0.95),
                    |me| me.stop_timer(),
                ),
                Self::timer_button(cx, "timer-pause", label, tint(ORANGE, 0.25), orange, |me| {
                    me.toggle_timer_pause()
                }),
            )
        };
        body.child(clock)
            .child(
                div()
                    .flex()
                    .gap(px(10.0))
                    .child(left.flex_1())
                    .child(right.flex_1()),
            )
            .into_any_element()
    }

    /// Hour and minute wheels, a start button and the recent durations.
    fn timer_setup(&self, cx: &Context<Self>, body: Div) -> AnyElement {
        let wheel = |col: usize, unit: &'static str| {
            let len: i64 = if col == 0 { 24 } else { 60 };
            let value = i64::from(self.picker[col]);
            let mut rows = div()
                .id(("timer-wheel", col))
                .w(px(96.0))
                .flex()
                .flex_col()
                .on_scroll(cx.listener(move |me, event: &ScrollEvent, _, cx| {
                    cx.stop_propagation();
                    me.on_picker_scroll(col, event);
                    cx.notify();
                }));
            for offset in [-1i32, 0, 1] {
                let shown = (value + i64::from(offset)).rem_euclid(len);
                let row = Self::button(
                    cx,
                    ("timer-row", col * 3 + (offset + 1) as usize),
                    &[MouseButton::Left],
                    move |me, _, _| me.turn_picker(col, offset),
                )
                .h(px(PICKER_ROW_H))
                .flex()
                .items_center()
                .justify_center()
                .gap(px(6.0));
                rows = rows.child(if offset == 0 {
                    row.child(text(
                        shown.to_string(),
                        22.0,
                        FontWeight::SEMIBOLD,
                        white(1.0),
                    ))
                    .child(text(unit, 13.0, FontWeight::MEDIUM, white(0.6)))
                } else {
                    row.child(text(
                        shown.to_string(),
                        17.0,
                        FontWeight::MEDIUM,
                        white(0.3),
                    ))
                });
            }
            rows
        };
        let picker = div()
            .h(px(PICKER_H))
            .relative()
            .flex()
            .justify_center()
            .gap(px(12.0))
            // The band behind the chosen values.
            .child(
                div()
                    .absolute()
                    .left_0()
                    .right_0()
                    .top(px(PICKER_ROW_H))
                    .h(px(PICKER_ROW_H))
                    .rounded(px(10.0))
                    .bg(white(0.08)),
            )
            .child(wheel(0, "hours"))
            .child(wheel(1, "min"));

        let can_start = self.picker != [0, 0];
        let start = Self::timer_button(
            cx,
            "timer-start",
            "Start",
            if can_start {
                tint(GREEN, 0.9)
            } else {
                white(0.08)
            },
            white(if can_start { 1.0 } else { 0.35 }),
            |me| me.start_picked_timer(),
        );

        let mut body = body.child(picker).child(start);
        if !self.timer_recents.is_empty() {
            let mut recents = div().flex().flex_col().child(
                div()
                    .h(px(RECENTS_HEADER_H))
                    .flex()
                    .items_end()
                    .px(px(4.0))
                    .child(text("Recent", 12.0, FontWeight::SEMIBOLD, white(0.55))),
            );
            for (i, &total) in self.timer_recents.iter().enumerate() {
                recents = recents.child(
                    Self::button(
                        cx,
                        ("timer-recent", i),
                        &[MouseButton::Left],
                        move |me, _, _| me.start_timer(total),
                    )
                    .h(px(RECENT_ROW_H))
                    .flex()
                    .items_center()
                    .justify_between()
                    .px(px(10.0))
                    .rounded(px(10.0))
                    .hover(|s| s.bg(white(0.1)))
                    .child(text(
                        timer::describe(total),
                        14.0,
                        FontWeight::MEDIUM,
                        white(0.95),
                    ))
                    .child(
                        div()
                            .size(px(24.0))
                            .rounded(px(12.0))
                            .bg(tint(GREEN, 0.25))
                            .child(glyph(24.0, 10.0, icons::play, tint(GREEN, 1.0))),
                    ),
                );
            }
            body = body.child(recents);
        }
        body.into_any_element()
    }

    /// The alert when the timer runs out. A click anywhere else stops it.
    pub(super) fn timer_done_view(&self, cx: &Context<Self>) -> AnyElement {
        let total = self.timer.map(|t| t.total).unwrap_or_default();
        let orange = tint(ORANGE, 1.0);
        let pill = |id: &'static str, label: &str, bg: Hsla, on_click: fn(&mut Self, Duration)| {
            Self::button(cx, id, &[MouseButton::Left], move |me, _, _| {
                on_click(me, total);
            })
            .h(px(34.0))
            .px(px(14.0))
            .rounded(px(17.0))
            .flex()
            .items_center()
            .bg(bg)
            .hover(move |s| s.bg(bg.opacity(0.8)))
            .child(text(
                label.to_owned(),
                13.0,
                FontWeight::SEMIBOLD,
                white(1.0),
            ))
        };
        div()
            .size_full()
            .flex()
            .items_center()
            .gap(px(12.0))
            .pl(px(14.0))
            .pr(px(15.0))
            .child(
                div()
                    .size(px(38.0))
                    .rounded(px(19.0))
                    .flex_shrink_0()
                    .bg(tint(ORANGE, 0.22))
                    .child(glyph(38.0, 20.0, icons::timer, orange)),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .child(text("Timer", 14.0, FontWeight::BOLD, white(1.0)))
                    .child(text(
                        timer::describe(total),
                        12.0,
                        FontWeight::MEDIUM,
                        white(0.55),
                    )),
            )
            .child(pill(
                "timer-done-repeat",
                "Repeat",
                white(0.16),
                |me, total| {
                    me.start_timer(total);
                },
            ))
            .child(pill("timer-done-stop", "Stop", orange, |me, _| {
                me.stop_timer()
            }))
            .into_any_element()
    }

    /// The footer button that opens the timer, showing the time left.
    pub(super) fn timer_footer_button(&self, cx: &Context<Self>) -> Stateful<Div> {
        let open = Self::button(cx, "timer", &[MouseButton::Left], |me, _, _| {
            me.menu = Some(Menu::Timer);
        })
        .h(px(FOOTER_BUTTON))
        .rounded(px(FOOTER_BUTTON / 2.0))
        .flex()
        .items_center()
        .justify_center();
        match self.timer_text() {
            // A running timer shows its time left on the button.
            Some(left) => open
                .gap(px(TIMER_PILL_GAP))
                .pl(px(TIMER_PILL_PL))
                .pr(px(TIMER_PILL_PR))
                .bg(tint(ORANGE, 0.22))
                .hover(|s| s.bg(tint(ORANGE, 0.32)))
                .child(glyph(
                    TIMER_PILL_ICON,
                    15.0,
                    icons::timer,
                    tint(ORANGE, 1.0),
                ))
                .child(text(left, 13.0, FontWeight::SEMIBOLD, tint(ORANGE, 1.0))),
            None => open
                .w(px(FOOTER_BUTTON))
                .bg(white(0.12))
                .hover(|s| s.bg(white(0.2)))
                .child(glyph(FOOTER_BUTTON, 17.0, icons::timer, white(0.7))),
        }
    }

    /// The width of `timer_footer_button`. Digits are measured as zeros so
    /// the panel does not twitch as the time counts down.
    pub(super) fn timer_footer_button_w(&self, window: &Window) -> f32 {
        let Some(left) = self.timer_text() else {
            return FOOTER_BUTTON;
        };
        let zeros: String = left
            .chars()
            .map(|c| if c.is_ascii_digit() { '0' } else { c })
            .collect();
        TIMER_PILL_PL
            + TIMER_PILL_ICON
            + TIMER_PILL_GAP
            + self.text_width(window, &zeros, 13.0, FontWeight::SEMIBOLD)
            + TIMER_PILL_PR
    }
}
