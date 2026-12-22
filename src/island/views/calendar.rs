//! The month calendar in the expanded panel, opened by clicking the date,
//! with the picked day's events underneath.

use gpui::prelude::*;
use gpui::{
    AnyElement, Context, Div, FontWeight, Hsla, KeyDownEvent, MouseButton, MouseUpEvent, Stateful,
    Window, div, px,
};

use crate::calendar::{self, CalendarEvent};
use crate::event::Event;
use crate::icons;
use crate::island::{BLUE, CALENDAR_H, Glyph, Island, glyph, rgba, text, tint, white};

/// The gap above the calendar, below the clock and battery row.
const CALENDAR_TOP_PAD: f32 = 12.0;
/// The month title and arrows, the weekday headings, and the day grid.
const CALENDAR_HEAD_H: f32 = 26.0;
const CALENDAR_WEEKDAY_H: f32 = 18.0;
const CALENDAR_NAV: f32 = 24.0;
/// The picked day's events and the field for adding one.
const CALENDAR_EVENT_HEAD_H: f32 = 22.0;
const CALENDAR_EVENT_ROW_H: f32 = 24.0;
const CALENDAR_EVENT_LIST_H: f32 = 2.0 * CALENDAR_EVENT_ROW_H;
const CALENDAR_INPUT_H: f32 = 28.0;
const CALENDAR_EVENT_GAP: f32 = 8.0;
const CALENDAR_INPUT_GAP: f32 = 4.0;
/// Longest event title, in characters.
const EVENT_TITLE_MAX: usize = 80;

impl Island {
    /// The clickable date in the panel: opens the calendar, or closes it.
    pub(super) fn date_button(
        &self,
        cx: &Context<Self>,
        label: String,
        size: f32,
        weight: FontWeight,
        color: Hsla,
    ) -> Stateful<Div> {
        Self::button(cx, "panel-date", &[MouseButton::Left], |me, _, _| {
            if me.calendar_open {
                me.calendar_open = false;
                me.calendar_input.clear();
                me.calendar_editing = false;
            } else if me.cfg.calendar {
                me.open_calendar();
            }
        })
        .rounded(px(6.0))
        .hover(|s| s.bg(white(0.1)))
        .child(text(label, size, weight, color))
    }

    /// Shows the current month with today picked.
    fn open_calendar(&mut self) {
        let today = calendar::today();
        self.calendar_month = calendar::month_start(today);
        self.calendar_selected = Some(today);
        self.calendar_input.clear();
        self.calendar_open = true;
    }

    /// Moves the calendar to another month.
    fn turn_calendar(&mut self, delta: i32) {
        if let Some(month) = calendar::shift_month(self.calendar_month, delta) {
            self.calendar_month = month;
        }
    }

    /// Saves the events and sends the new list to the other islands.
    fn commit_calendar_events(&self) {
        calendar::save_events(&self.calendar_events);
        let _ = self
            .tx
            .try_send(Event::CalendarEvents(self.calendar_events.clone()));
    }

    /// Adds the typed title to the picked day, if there is one.
    fn add_calendar_event(&mut self) {
        let Some(date) = self.calendar_selected else {
            return;
        };
        let title = self.calendar_input.trim().to_owned();
        if title.is_empty() {
            return;
        }
        self.calendar_events.push(CalendarEvent { date, title });
        self.calendar_input.clear();
        self.commit_calendar_events();
    }

    /// Removes the event at `index`.
    fn delete_calendar_event(&mut self, index: usize) {
        if index < self.calendar_events.len() {
            self.calendar_events.remove(index);
            self.commit_calendar_events();
        }
    }

    /// Types into the event field, or acts on Enter, Backspace and Escape.
    fn on_event_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let key = &event.keystroke;
        if key.modifiers.control || key.modifiers.platform {
            return;
        }
        match key.key.as_str() {
            "backspace" => {
                self.calendar_input.pop();
            }
            "enter" => self.add_calendar_event(),
            "escape" => {
                self.calendar_input.clear();
                self.calendar_editing = false;
                window.blur(cx);
            }
            _ => {
                let Some(ch) = &key.key_char else { return };
                if ch.chars().any(char::is_control)
                    || self.calendar_input.chars().count() + ch.chars().count() > EVENT_TITLE_MAX
                {
                    return;
                }
                self.calendar_input.push_str(ch);
            }
        }
        cx.stop_propagation();
        cx.notify();
    }

    /// A small round button in the calendar's title row.
    fn calendar_nav_button(
        cx: &Context<Self>,
        id: &'static str,
        back: bool,
        on_click: fn(&mut Self),
    ) -> Stateful<Div> {
        let draw: Glyph = if back {
            |w, c, s, col| icons::chevron(w, c, s, true, col)
        } else {
            |w, c, s, col| icons::chevron(w, c, s, false, col)
        };
        Self::button(cx, id, &[MouseButton::Left], move |me, _, _| on_click(me))
            .size(px(CALENDAR_NAV))
            .flex_shrink_0()
            .rounded(px(CALENDAR_NAV / 2.0))
            .flex()
            .items_center()
            .justify_center()
            .hover(|s| s.bg(white(0.12)))
            .child(glyph(CALENDAR_NAV, 12.0, draw, white(0.7)))
    }

    /// The month calendar and the picked day's events, in place of the media
    /// player or the clock.
    pub(super) fn calendar_block(&self, window: &Window, cx: &Context<Self>) -> AnyElement {
        let today = calendar::today();
        let title = self.calendar_month.strftime("%B %Y").to_string();
        let head = div()
            .h(px(CALENDAR_HEAD_H))
            .flex_shrink_0()
            .flex()
            .items_center()
            .gap(px(4.0))
            .child(Self::calendar_nav_button(cx, "calendar-prev", true, |me| {
                me.turn_calendar(-1)
            }))
            .child(div().flex_1().flex().justify_center().child(text(
                title,
                13.0,
                FontWeight::SEMIBOLD,
                white(1.0),
            )))
            .child(Self::calendar_nav_button(
                cx,
                "calendar-next",
                false,
                |me| me.turn_calendar(1),
            ))
            .child(
                Self::button(cx, "calendar-today", &[MouseButton::Left], |me, _, _| {
                    me.open_calendar();
                })
                .h(px(22.0))
                .flex_shrink_0()
                .px(px(8.0))
                .rounded(px(11.0))
                .bg(white(0.1))
                .hover(|s| s.bg(white(0.2)))
                .flex()
                .items_center()
                .child(text("Today", 11.0, FontWeight::SEMIBOLD, white(0.8))),
            )
            .child(
                Self::button(cx, "calendar-close", &[MouseButton::Left], |me, _, _| {
                    me.calendar_open = false;
                    me.calendar_input.clear();
                    me.calendar_editing = false;
                })
                .size(px(CALENDAR_NAV))
                .flex_shrink_0()
                .rounded(px(CALENDAR_NAV / 2.0))
                .hover(|s| s.bg(white(0.12)))
                .child(glyph(CALENDAR_NAV, 10.0, icons::close, white(0.6))),
            );

        let mut weekdays = div().h(px(CALENDAR_WEEKDAY_H)).flex_shrink_0().flex();
        for day in calendar::WEEKDAYS {
            weekdays = weekdays.child(div().flex_1().flex().justify_center().child(text(
                day,
                10.0,
                FontWeight::MEDIUM,
                white(0.4),
            )));
        }

        let mut grid = div().flex_1().flex().flex_col().gap(px(1.0));
        for (row, week) in calendar::weeks(self.calendar_month).iter().enumerate() {
            let mut line = div().flex().flex_1().gap(px(2.0));
            for (col, day) in week.iter().enumerate() {
                let cell = match day {
                    Some(date) => self
                        .calendar_day(cx, row * 7 + col, *date, today)
                        .into_any_element(),
                    None => div().flex_1().into_any_element(),
                };
                line = line.child(cell);
            }
            grid = grid.child(line);
        }

        let selected = self.calendar_selected;
        let label = selected
            .map(|date| date.strftime(&self.cfg.date_format).to_string())
            .unwrap_or_default();
        let day_events: Vec<(usize, &CalendarEvent)> = self
            .calendar_events
            .iter()
            .enumerate()
            .filter(|(_, event)| Some(event.date) == selected)
            .collect();

        let mut events = div()
            .flex()
            .flex_col()
            .flex_shrink_0()
            .mt(px(CALENDAR_EVENT_GAP));
        let mut day_head = div()
            .h(px(CALENDAR_EVENT_HEAD_H))
            .flex()
            .items_center()
            .justify_between()
            .px(px(4.0))
            .child(text(label, 12.0, FontWeight::SEMIBOLD, white(0.8)));
        if !day_events.is_empty() {
            day_head = day_head.child(text(
                day_events.len().to_string(),
                11.0,
                FontWeight::MEDIUM,
                white(0.45),
            ));
        }
        events = events.child(day_head);

        let mut list = div()
            .id("calendar-events")
            .h(px(CALENDAR_EVENT_LIST_H))
            .flex_shrink_0()
            .flex()
            .flex_col()
            .overflow_y_scroll();
        if day_events.is_empty() {
            list = list.child(
                div()
                    .h(px(CALENDAR_EVENT_ROW_H))
                    .flex()
                    .items_center()
                    .px(px(10.0))
                    .child(text("No events", 11.0, FontWeight::MEDIUM, white(0.35))),
            );
        }
        for (index, event) in day_events {
            list = list.child(
                div()
                    .h(px(CALENDAR_EVENT_ROW_H))
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .gap(px(6.0))
                    .px(px(8.0))
                    .rounded(px(8.0))
                    .bg(white(0.07))
                    .child(
                        div()
                            .size(px(5.0))
                            .flex_shrink_0()
                            .rounded(px(2.5))
                            .bg(tint(BLUE, 1.0)),
                    )
                    .child(
                        text(event.title.clone(), 12.0, FontWeight::MEDIUM, white(0.9))
                            .flex_1()
                            .min_w_0()
                            .truncate(),
                    )
                    .child(
                        Self::button(
                            cx,
                            ("calendar-event-del", index),
                            &[MouseButton::Left],
                            move |me, _, _| me.delete_calendar_event(index),
                        )
                        .size(px(20.0))
                        .flex_shrink_0()
                        .rounded(px(10.0))
                        .flex()
                        .items_center()
                        .justify_center()
                        .hover(|s| s.bg(white(0.14)))
                        .child(glyph(20.0, 8.0, icons::close, white(0.45))),
                    ),
            );
        }
        events = events.child(list);

        let editing = self.focus_handle.is_focused(window);
        let (input_text, input_color) = if self.calendar_input.is_empty() {
            ("Add event…".to_owned(), white(0.35))
        } else {
            (self.calendar_input.clone(), white(0.95))
        };
        let mut field = div()
            .id("calendar-input")
            .track_focus(&self.focus_handle)
            .flex_1()
            .min_w_0()
            .h(px(CALENDAR_INPUT_H))
            .rounded(px(8.0))
            .bg(white(0.1))
            .px(px(10.0))
            .flex()
            .items_center()
            .gap(px(2.0))
            .cursor_pointer()
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|me, _: &MouseUpEvent, window, cx| {
                    cx.stop_propagation();
                    // Typing is activity: cancel any pending idle collapse.
                    me.calendar_editing = true;
                    me.collapse_serial += 1;
                    window.focus(&me.focus_handle, cx);
                    cx.notify();
                }),
            )
            .on_key_down(cx.listener(|me, event: &KeyDownEvent, window, cx| {
                me.on_event_key(event, window, cx);
            }))
            .child(text(input_text, 12.0, FontWeight::MEDIUM, input_color));
        if editing {
            field = field.child(div().w(px(1.5)).h(px(14.0)).bg(tint(BLUE, 1.0)));
        }
        let can_add = !self.calendar_input.trim().is_empty();
        let add = Self::button(cx, "calendar-add", &[MouseButton::Left], |me, _, _| {
            me.add_calendar_event();
        })
        .h(px(CALENDAR_INPUT_H))
        .flex_shrink_0()
        .px(px(10.0))
        .rounded(px(8.0))
        .bg(if can_add {
            tint(BLUE, 0.85)
        } else {
            white(0.08)
        })
        .flex()
        .items_center()
        .child(text(
            "Add",
            12.0,
            FontWeight::SEMIBOLD,
            white(if can_add { 1.0 } else { 0.35 }),
        ));
        events = events.child(
            div()
                .mt(px(CALENDAR_INPUT_GAP))
                .flex()
                .items_center()
                .gap(px(6.0))
                .child(field)
                .child(add),
        );

        div()
            .w_full()
            .h(px(CALENDAR_H))
            .flex_shrink_0()
            .flex()
            .flex_col()
            .px(px(28.0))
            .pt(px(CALENDAR_TOP_PAD))
            .child(head)
            .child(weekdays)
            .child(grid)
            .child(events)
            .into_any_element()
    }

    /// One day in the calendar grid, highlighted when today or picked.
    fn calendar_day(
        &self,
        cx: &Context<Self>,
        index: usize,
        date: jiff::civil::Date,
        today: jiff::civil::Date,
    ) -> Stateful<Div> {
        let selected = self.calendar_selected == Some(date);
        let is_today = date == today;
        let has_events = self.calendar_events.iter().any(|event| event.date == date);
        let color = if selected {
            rgba(0.0, 0.0, 0.0, 0.9)
        } else if is_today {
            tint(BLUE, 1.0)
        } else {
            white(0.9)
        };
        let weight = if selected || is_today {
            FontWeight::SEMIBOLD
        } else {
            FontWeight::MEDIUM
        };
        let mut cell = Self::button(
            cx,
            ("calendar-day", index),
            &[MouseButton::Left],
            move |me, _, _| {
                me.calendar_selected = Some(date);
            },
        )
        .flex_1()
        .h_full()
        .relative()
        .rounded(px(8.0))
        .flex()
        .items_center()
        .justify_center()
        .when(selected, |d| d.bg(white(0.95)))
        .when(!selected, |d| d.hover(|s| s.bg(white(0.12))))
        .child(text(date.day().to_string(), 12.0, weight, color));
        if has_events {
            // A dot under the number marks a day with events.
            cell = cell.child(
                div()
                    .absolute()
                    .bottom(px(1.0))
                    .size(px(3.0))
                    .rounded(px(1.5))
                    .bg(if selected {
                        rgba(0.0, 0.0, 0.0, 0.7)
                    } else {
                        tint(BLUE, 1.0)
                    }),
            );
        }
        cell
    }
}
