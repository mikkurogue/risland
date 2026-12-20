//! The media player: album art, the level bars and the panel's player.

use gpui::prelude::*;
use gpui::{
    AnyElement, Context, FontWeight, ImageSource, MouseButton, MouseUpEvent, canvas, div, img,
    point, px, relative, size,
};

use crate::icons;
use crate::island::{
    BAR_COUNT, Island, MediaAction, MediaLayout, PANEL_MEDIA_H, PANEL_W, format_time, glyph, text,
    tint, white,
};

impl Island {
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

    pub(super) fn bars_element(&self, w: f32, h: f32) -> AnyElement {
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

    pub(super) fn media_block(&self, cx: &Context<Self>) -> AnyElement {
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
}
