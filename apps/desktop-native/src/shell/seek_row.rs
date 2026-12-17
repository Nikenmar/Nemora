//! `SeekBarContainer.tsx`: the time, the seek bar and the length, with the time under the mouse and
//! the marks of the song's favourite moments.

use gpui_kit::*;

use super::seek_bar::SeekBar;
use crate::css::{css, tw};
use crate::data::clock;
use crate::deck::Deck;
use crate::layers::shadow_float;
use crate::motion::{CLEAR, Curve, Timing, appear, ms};
use crate::primitives::{tabular, text};
use crate::theme::Tokens;

/// The moments that are marked, the most visited first.
const MARKS: usize = 5;

pub struct SeekRow {
    deck: Entity<Deck>,
    seek_bar: Entity<SeekBar>,
    /// Where the bar is drawn.
    bounds: Bounds<Pixels>,
    /// The part of the bar under the mouse, 0 to 1.
    hovered: Option<f32>,
    /// The song whose moments are marked.
    marked: Option<String>,
    /// Where the user keeps coming back to in it, in milliseconds.
    moments: Vec<i64>,
}

impl SeekRow {
    pub fn new(deck: Entity<Deck>, cx: &mut Context<Self>) -> Self {
        cx.observe(&deck, |row, _, cx| row.follow(cx)).detach();
        let seek_bar = cx.new(|_| SeekBar::new(deck.clone()));
        cx.observe(&seek_bar, |_, _, cx| cx.notify()).detach();
        let mut row =
            Self { deck, seek_bar, bounds: Bounds::default(), hovered: None, marked: None, moments: Vec::new() };
        row.follow(cx);
        row
    }

    /// Takes the moments of the song that plays, while the user wants them marked.
    fn follow(&mut self, cx: &mut Context<Self>) {
        cx.notify();
        let deck = self.deck.read(cx);
        let bar = deck.bar();
        let song = bar.song.as_ref().filter(|_| bar.is_known && bar.preferences.marks_moments);
        let song = song.map(|song| song.id.clone());
        if self.marked == song {
            return;
        }
        self.moments.clear();
        self.marked.clone_from(&song);
        let Some((song, live)) = song.zip(deck.live()) else { return };
        let found = live.moments(song.clone());
        cx.spawn(async move |row, cx| {
            let Ok(moments) = found.recv().await else { return };
            let _ = row.update(cx, |row, cx| {
                if row.marked.as_ref() == Some(&song) {
                    row.moments = moments.into_iter().take(MARKS).collect();
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// The time the song would go on from, over the mouse.
    fn bubble(&self, t: &Tokens, duration_ms: i64) -> Option<Div> {
        let place = self.hovered?;
        let time = clock((f64::from(place) * duration_ms as f64) as i64);
        let words = div()
            .debug_selector(|| "seek-time".into())
            .flex_none()
            .rounded(css(6.0))
            .border(css(1.0))
            .border_color(t.glass_border)
            .bg(t.surface_3)
            .px(tw(1.5))
            .py(tw(0.5))
            .shadow(vec![shadow_float(t)])
            .child(tabular(text(time, 11.5, 14.0, 400.0, t.ink)));
        // Of no width, so the time is centred on the mouse.
        let over = div().absolute().left(relative(place)).bottom_full().mb(tw(1.5)).w_0().flex().justify_center();
        Some(over.child(appear("seek-time", CLEAR, Timing::new(ms(120), Curve::Out), words)))
    }

    fn marks(&self, t: &Tokens, duration_ms: i64) -> impl Iterator<Item = Div> {
        let ink = Rgba { a: 0.8, ..t.echo };
        let moments = if duration_ms > 0 { self.moments.as_slice() } else { &[] };
        moments.iter().map(move |&at| {
            div()
                .debug_selector(|| "moment".into())
                .absolute()
                .left(relative((at as f32 / duration_ms as f32).min(1.0)))
                .ml(css(-1.0))
                .top(css(7.0))
                .w(css(2.0))
                .h(css(10.0))
                .rounded_full()
                .bg(ink)
        })
    }
}

impl Render for SeekRow {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = cx.global::<Tokens>().clone();
        let (now, length) = self.seek_bar.read(cx).times(cx);
        let (_, duration_ms) = self.seek_bar.read(cx).place(cx);
        let time = |time: String| tabular(text(time, 11.5, 14.0, 400.0, t.ink_dim)).flex_none().w(tw(10.0)).flex();
        let slider = SeekBar::slider(&self.seek_bar, "seek-bar", cx).coverage(&[0.91, 1.0, 1.0, 0.236]).echo_on_hover();
        let row = cx.entity();
        let bar = div()
            .id("seek-place")
            .relative()
            .flex_1()
            .min_w_0()
            .on_mouse_move(cx.listener(|row, event: &MouseMoveEvent, _, cx| {
                let bounds = row.bounds;
                let place = (event.position.x - bounds.left()) / bounds.size.width.max(px(1.0));
                row.hovered = Some(place.clamp(0.0, 1.0));
                cx.notify();
            }))
            .on_hover(cx.listener(|row, is_over, _, cx| {
                if !is_over {
                    row.hovered = None;
                    cx.notify();
                }
            }))
            .child(
                canvas(move |bounds, _, cx| row.update(cx, |row, _| row.bounds = bounds), |_, (), _, _| ())
                    .absolute()
                    .size_full(),
            )
            .child(slider)
            .children(self.marks(&t, duration_ms))
            .children(self.bubble(&t, duration_ms));
        div().w_full().flex().items_center().gap(tw(2.5)).child(time(now).justify_end()).child(bar).child(time(length))
    }
}
