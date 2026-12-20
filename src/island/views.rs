//! Drawing the island's content for each view.

use std::rc::Rc;
use std::time::Duration;

use gpui::prelude::*;
use gpui::{
    AnyElement, Context, Div, ElementId, FontWeight, Hsla, ImageSource, MouseButton, MouseUpEvent,
    ScrollEvent, SharedString, Stateful, canvas, div, img, point, px, relative, size,
};

use super::{
    BAR_COUNT, BLUE, COMPACT_GAP, COMPACT_ITEM_GAP, COMPACT_PAD, FOOTER_H, GREEN, Glyph, Hud,
    INDIGO, IconImage, Island, MENU_MAX_LIST_H, MENU_PAD, MENU_ROW_H, MENU_SEP_H, MENU_TITLE_H,
    MediaAction, MediaLayout, Menu, NOTE_GAP, NOTE_H, NOTES_BOTTOM, NOTES_HEADER_H, Note, ORANGE,
    PANEL_CLOCK_H, PANEL_HEADER_H, PANEL_MEDIA_H, PANEL_NOTES, PANEL_W, PICKER_H, PICKER_ROW_H,
    PRIVACY_H, PRIVACY_ICON, PRIVACY_ICON_GAP, RECENT_ROW_H, RECENTS_HEADER_H, RED, TIMER_BUTTON_H,
    TIMER_CLOCK_H, TIMER_GAP, TOAST_ACTIONS_H, TOAST_H, View, format_time, hud_texts, menu_level,
    tint, white,
};
use crate::config::IdleStyle;
use crate::icons;
use crate::timer;

/// A box of `side` pixels with `glyph` painted in its centre.
fn glyph(side: f32, glyph_size: f32, draw: Glyph, color: Hsla) -> AnyElement {
    canvas(
        |_, _, _| {},
        move |bounds, (), window, _| draw(window, bounds.center(), glyph_size, color),
    )
    .size(px(side))
    .flex_shrink_0()
    .into_any_element()
}

fn text(content: impl Into<SharedString>, size: f32, weight: FontWeight, color: Hsla) -> Div {
    div()
        .text_size(px(size))
        .line_height(px(size * 1.3))
        .font_weight(weight)
        .text_color(color)
        .whitespace_nowrap()
        .child(content.into())
}

fn icon_element(icon: Option<&IconImage>, side: f32, fallback: Glyph) -> AnyElement {
    match icon {
        Some(IconImage::Render(image)) => img(ImageSource::Render(image.clone()))
            .size(px(side))
            .flex_shrink_0()
            .into_any_element(),
        Some(IconImage::Path(path)) => img(path.clone())
            .size(px(side))
            .flex_shrink_0()
            .into_any_element(),
        None => glyph(side, side * 0.7, fallback, white(0.7)),
    }
}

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
    /// An element that handles its own clicks: they do not reach the island.
    ///
    /// The `id` must be unique among its siblings: GPUI only tracks hover
    /// state, and redraws when it changes, for elements with an id.
    fn button(
        cx: &Context<Self>,
        id: impl Into<ElementId>,
        buttons: &[MouseButton],
        on_click: impl Fn(&mut Self, MouseButton, &mut Context<Self>) + 'static,
    ) -> Stateful<Div> {
        let on_click = Rc::new(on_click);
        let mut el = div().id(id).cursor_pointer();
        for &button in buttons {
            let on_click = Rc::clone(&on_click);
            el = el.on_mouse_up(
                button,
                cx.listener(move |me, _: &MouseUpEvent, _, cx| {
                    cx.stop_propagation();
                    on_click(me, button, cx);
                    cx.notify();
                }),
            );
        }
        el
    }

    pub(super) fn content(&self, cx: &Context<Self>) -> AnyElement {
        match self.shown {
            View::Info => self.info_view(),
            View::Volume | View::Brightness => self.meter_view(),
            View::Label => self.label_view(),
            View::Toast => self.toast_view(cx),
            View::Panel => self.panel_view(cx),
            View::Menu => self.menu_view(cx),
            View::TimerDone => self.timer_done_view(cx),
        }
    }

    fn accent(&self) -> [f32; 3] {
        self.art.as_ref().map_or([0.9, 0.9, 0.9], |a| a.accent)
    }

    fn art_element(&self, side: f32, radius: f32) -> AnyElement {
        match &self.art {
            Some(art) => img(ImageSource::Render(art.image.clone()))
                .size(px(side))
                .rounded(px(radius))
                .flex_shrink_0()
                .into_any_element(),
            None => div()
                .size(px(side))
                .flex_shrink_0()
                .rounded(px(radius))
                .bg(white(0.14))
                .flex()
                .items_center()
                .justify_center()
                .child(glyph(side, side * 0.5, icons::music_note, white(0.6)))
                .into_any_element(),
        }
    }

    fn bars_element(&self, w: f32, h: f32) -> AnyElement {
        let bars = self.bars;
        let color = tint(self.accent(), 1.0);
        canvas(
            |_, _, _| {},
            move |bounds, (), window, _| {
                let bar_w = (h * 0.17).max(2.5);
                let gap = bar_w * 0.8;
                let total = BAR_COUNT as f32 * bar_w + (BAR_COUNT as f32 - 1.0) * gap;
                let c = bounds.center();
                let (cx, cy) = (f32::from(c.x), f32::from(c.y));
                for (i, level) in bars.iter().enumerate() {
                    let bh = (h * *level as f32).max(bar_w);
                    let x = cx - total / 2.0 + i as f32 * (bar_w + gap);
                    let b =
                        gpui::Bounds::new(point(px(x), px(cy - bh / 2.0)), size(px(bar_w), px(bh)));
                    icons::rounded_rect(window, b, bar_w / 2.0, color);
                }
            },
        )
        .w(px(w))
        .h(px(h))
        .flex_shrink_0()
        .into_any_element()
    }

    // ------------------------------------------------------------ compact

    /// Workspace and layout left, the clock centred, status dots right.
    fn info_view(&self) -> AnyElement {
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

    fn meter_view(&self) -> AnyElement {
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

    fn label_view(&self) -> AnyElement {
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

    // -------------------------------------------------------------- toast

    /// A notification popup: click runs its default action, right-click hides it.
    fn toast_view(&self, cx: &Context<Self>) -> AnyElement {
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

    // -------------------------------------------------------------- panel

    fn panel_view(&self, cx: &Context<Self>) -> AnyElement {
        let mut root = div().size_full().flex().flex_col();
        root = if self.media.is_some() {
            root.child(self.header_block()).child(self.media_block(cx))
        } else {
            root.child(self.clock_block())
        };
        if self.privacy_shown() {
            root = root.child(self.privacy_block());
        }
        if !self.notes.is_empty() {
            root = root.child(self.notes_block(cx));
        }
        root.child(self.footer(cx)).into_any_element()
    }

    fn media_block(&self, cx: &Context<Self>) -> AnyElement {
        let Some(media) = &self.media else {
            return div().into_any_element();
        };
        let l = MediaLayout::new(PANEL_W);
        let at = |x: f32, y: f32| div().absolute().left(px(x)).top(px(y));

        let mut root = div()
            .w_full()
            .h(px(PANEL_MEDIA_H))
            .flex_shrink_0()
            .relative()
            .child(at(l.pad, l.pad).child(self.art_element(l.art, 14.0)))
            .child(
                at(l.text_x, l.pad + 6.0)
                    .w(px(l.text_w))
                    .flex()
                    .flex_col()
                    .gap(px(3.0))
                    .child(text(media.title.clone(), 15.0, FontWeight::BOLD, white(1.0)).truncate())
                    .child(
                        text(media.artist.clone(), 13.0, FontWeight::NORMAL, white(0.6)).truncate(),
                    ),
            )
            .child(at(l.bars.0 - 12.0, l.bars.1 - 9.0).child(self.bars_element(24.0, 18.0)));

        if let Some(len) = media.length_us {
            let pos = media.position_now();
            let frac = (pos as f64 / len as f64).clamp(0.0, 1.0) as f32;
            let time = |t: String| text(t, 11.0, FontWeight::MEDIUM, white(0.55));
            let (x0, x1) = (l.progress_x0, l.progress_x1);
            let seek = cx.listener(move |me, event: &MouseUpEvent, _, cx| {
                cx.stop_propagation();
                let (x, _) = me.local(event.position);
                let frac = ((x - x0) / (x1 - x0)).clamp(0.0, 1.0);
                me.media_action(MediaAction::Seek(f64::from(frac)));
                cx.notify();
            });
            root = root
                .child(at(l.pad, l.progress_y - 7.0).child(time(format_time(pos))))
                .child(
                    // A taller hit area than the bar itself.
                    at(x0 - 6.0, l.progress_y - 9.0)
                        .w(px(x1 - x0 + 12.0))
                        .h(px(18.0))
                        .flex()
                        .items_center()
                        .px(px(6.0))
                        .when(media.can_seek, |d| d.cursor_pointer())
                        .on_mouse_up(MouseButton::Left, seek)
                        .child(
                            div()
                                .w_full()
                                .h(px(5.0))
                                .rounded(px(2.5))
                                .bg(white(0.2))
                                .overflow_hidden()
                                .child(div().h_full().w(relative(frac)).bg(white(0.9))),
                        ),
                )
                .child(
                    div()
                        .absolute()
                        .right(px(l.pad))
                        .top(px(l.progress_y - 7.0))
                        .child(time(format!("-{}", format_time(len - pos)))),
                );
        }

        let dim = |enabled: bool| white(if enabled { 1.0 } else { 0.3 });
        let controls = [
            (l.prev_x, MediaAction::Previous, dim(media.can_go_previous)),
            (l.play_x, MediaAction::PlayPause, dim(media.can_control)),
            (l.next_x, MediaAction::Next, dim(media.can_go_next)),
        ];
        let playing = media.playing;
        for (i, (x, action, color)) in controls.into_iter().enumerate() {
            let icon = canvas(
                |_, _, _| {},
                move |bounds, (), window, _| {
                    let c = bounds.center();
                    match action {
                        MediaAction::Previous => icons::skip(window, c, 26.0, false, color),
                        MediaAction::Next => icons::skip(window, c, 26.0, true, color),
                        MediaAction::PlayPause if playing => icons::pause(window, c, 24.0, color),
                        _ => icons::play(window, c, 26.0, color),
                    }
                },
            )
            .size_full();
            root = root.child(
                Self::button(cx, ("media", i), &[MouseButton::Left], move |me, _, _| {
                    me.media_action(action)
                })
                .absolute()
                .left(px(x - 22.0))
                .top(px(l.controls_y - 22.0))
                .size(px(44.0))
                .rounded(px(22.0))
                .hover(|s| s.bg(white(0.1)))
                .child(icon),
            );
        }
        root.into_any_element()
    }

    /// Which apps use the microphone, a camera or a screen share.
    fn privacy_block(&self) -> AnyElement {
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

    /// The time, date and battery in one row, above the media player.
    fn header_block(&self) -> AnyElement {
        let mut root = div()
            .w_full()
            .h(px(PANEL_HEADER_H))
            .flex_shrink_0()
            .flex()
            .items_end()
            .justify_between()
            .px(px(28.0))
            .child(
                div()
                    .flex()
                    .items_baseline()
                    .gap(px(8.0))
                    .child(text(self.clock_text(), 15.0, FontWeight::BOLD, white(1.0)))
                    .child(text(self.date_text(), 13.0, FontWeight::MEDIUM, white(0.6))),
            );
        if let Some(row) = self.battery_row(12.0, 22.0) {
            root = root.child(row);
        }
        root.into_any_element()
    }

    fn clock_block(&self) -> AnyElement {
        let mut root = div()
            .w_full()
            .h(px(PANEL_CLOCK_H))
            .flex_shrink_0()
            .relative()
            .child(div().absolute().left(px(28.0)).top(px(20.0)).child(text(
                self.clock_text(),
                34.0,
                FontWeight::BOLD,
                white(1.0),
            )))
            .child(div().absolute().left(px(28.0)).top(px(68.0)).child(text(
                self.date_text(),
                13.0,
                FontWeight::MEDIUM,
                white(0.6),
            )));
        if let Some(row) = self.battery_row(14.0, 26.0) {
            root = root.child(div().absolute().right(px(24.0)).top(px(32.0)).child(row));
        }
        root.into_any_element()
    }

    /// Battery percentage and icon, with a bolt while charging. `text_size`
    /// sizes the label and bolt, `icon_size` the battery glyph.
    fn battery_row(&self, text_size: f32, icon_size: f32) -> Option<Div> {
        let (percent, charging) = self.battery?;
        let fill = if charging {
            tint(GREEN, 1.0)
        } else if percent <= 20 {
            tint(RED, 1.0)
        } else {
            white(1.0)
        };
        let level = f32::from(percent) / 100.0;
        let icon = canvas(
            |_, _, _| {},
            move |bounds, (), window, _| {
                icons::battery(window, bounds.center(), icon_size, level, white(0.5), fill);
            },
        )
        .w(px(icon_size + 4.0))
        .h(px(icon_size * 0.77));
        let mut row = div().flex().items_center().gap(px(6.0));
        if charging {
            row = row.child(glyph(text_size, text_size, icons::bolt, tint(GREEN, 1.0)));
        }
        Some(
            row.child(text(
                format!("{percent}%"),
                text_size,
                FontWeight::SEMIBOLD,
                white(1.0),
            ))
            .child(icon),
        )
    }

    fn notes_block(&self, cx: &Context<Self>) -> AnyElement {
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

    /// Tray icons, Rex status and the power button.
    fn footer(&self, cx: &Context<Self>) -> AnyElement {
        let mut tray = div()
            .flex()
            .items_center()
            .gap(px(2.0))
            .min_w_0()
            .overflow_hidden();
        for (i, entry) in self
            .tray_items
            .iter()
            .filter(|e| self.cfg.tray && !e.item.passive)
            .enumerate()
        {
            let key = entry.item.key.clone();
            let mut button = Self::button(
                cx,
                ("tray", i),
                &[MouseButton::Left, MouseButton::Middle, MouseButton::Right],
                move |me, b, _| me.tray_click(&key, b),
            )
            .size(px(32.0))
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

        let mut right = div().flex().items_center().gap(px(10.0)).flex_shrink_0();
        if let Some(status) = self.shown_rex() {
            let (color, detail) = match status {
                Some(s) => {
                    let n = s.clients.len();
                    let plural = if n == 1 { "client" } else { "clients" };
                    (tint(GREEN, 1.0), format!("{n} {plural}"))
                }
                None => (tint(RED, 0.9), "offline".to_owned()),
            };
            right = right.child(
                div()
                    .h(px(28.0))
                    .px(px(10.0))
                    .rounded(px(14.0))
                    .bg(white(0.08))
                    .flex()
                    .items_center()
                    .gap(px(6.0))
                    .child(glyph(7.0, 7.0, icons::dot, color))
                    .child(text("Rex", 12.0, FontWeight::SEMIBOLD, white(0.9)))
                    .child(text(detail, 12.0, FontWeight::MEDIUM, white(0.55))),
            );
        }
        if self.cfg.timer {
            let open = Self::button(cx, "timer", &[MouseButton::Left], |me, _, _| {
                me.menu = Some(Menu::Timer);
            })
            .h(px(34.0))
            .rounded(px(17.0))
            .flex()
            .items_center()
            .justify_center();
            right = right.child(match self.timer_text() {
                // A running timer shows its time left on the button.
                Some(left) => open
                    .gap(px(5.0))
                    .pl(px(10.0))
                    .pr(px(12.0))
                    .bg(tint(ORANGE, 0.22))
                    .hover(|s| s.bg(tint(ORANGE, 0.32)))
                    .child(glyph(16.0, 15.0, icons::timer, tint(ORANGE, 1.0)))
                    .child(text(left, 13.0, FontWeight::SEMIBOLD, tint(ORANGE, 1.0))),
                None => open
                    .w(px(34.0))
                    .bg(white(0.12))
                    .hover(|s| s.bg(white(0.2)))
                    .child(glyph(34.0, 17.0, icons::timer, white(0.7))),
            });
        }
        if self.cfg.sink_switching {
            right = right.child(
                Self::button(cx, "sinks", &[MouseButton::Left], |me, _, _| {
                    me.menu = Some(Menu::Sinks);
                })
                .size(px(34.0))
                .rounded(px(17.0))
                .bg(white(0.12))
                .hover(|s| s.bg(white(0.2)))
                .child(glyph(
                    34.0,
                    17.0,
                    |w, c, s, col| icons::speaker(w, c, s, 0.5, false, col),
                    white(0.7),
                )),
            );
        }
        if self.cfg.notifications {
            let (bg, hover, fg) = if self.dnd {
                (tint(INDIGO, 1.0), tint(INDIGO, 0.85), white(1.0))
            } else {
                (white(0.12), white(0.2), white(0.7))
            };
            right = right.child(
                Self::button(cx, "dnd", &[MouseButton::Left], |me, _, _| me.toggle_dnd())
                    .size(px(34.0))
                    .rounded(px(17.0))
                    .bg(bg)
                    .hover(move |s| s.bg(hover))
                    .child(glyph(34.0, 16.0, icons::moon, fg)),
            );
        }
        right = right.child(
            Self::button(cx, "power", &[MouseButton::Left], |me, _, _| {
                me.open_power_menu()
            })
            .size(px(34.0))
            .rounded(px(17.0))
            .bg(white(0.12))
            .hover(|s| s.bg(tint(RED, 0.85)))
            .child(glyph(34.0, 16.0, icons::power, white(1.0))),
        );

        div()
            .h(px(FOOTER_H))
            .flex_shrink_0()
            .flex()
            .items_center()
            .justify_between()
            .gap(px(10.0))
            .pl(px(14.0))
            .pr(px(14.0))
            .child(tray)
            .child(right)
            .into_any_element()
    }

    // --------------------------------------------------------------- menus

    fn menu_view(&self, cx: &Context<Self>) -> AnyElement {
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
                    let is_armed = *armed == Some(i);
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
            }
            Menu::Tray { entries, path, .. } => {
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
            }
            Menu::Sinks => {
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

    // --------------------------------------------------------------- timer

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
    fn timer_menu(&self, cx: &Context<Self>) -> AnyElement {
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
    fn timer_done_view(&self, cx: &Context<Self>) -> AnyElement {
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
