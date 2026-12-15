//! `SeekBarSlider.tsx`: the place in the song, as each of the three players shows it.

use gpui_kit::{App, Context, Entity, Window};

use crate::data::clock;
use crate::deck::Deck;
use crate::primitives::Slider;

/// What a turn of the wheel moves the song by (`seekbarScrollInterval`), in seconds.
const WHEEL_SECONDS: f64 = 5.0;

pub struct SeekBar {
    deck: Entity<Deck>,
    /// Where the slider is while the mouse holds it.
    held: Option<f32>,
}

impl SeekBar {
    pub fn new(deck: Entity<Deck>) -> Self {
        Self { deck, held: None }
    }

    /// Where the song is, or will be when the mouse lets go, and its length, in milliseconds.
    pub fn place(&self, cx: &App) -> (i64, i64) {
        let song = self.deck.read(cx).bar().song.as_ref();
        let (position, duration) = song.map_or((0, 0), |song| (song.position_ms, song.duration_ms));
        (self.held.map_or(position, |place| (f64::from(place) * duration as f64) as i64), duration)
    }

    /// The time beside the bar, gone or still to go as the user prefers, and the song's length.
    pub fn times(&self, cx: &App) -> (String, String) {
        let (position, duration) = self.place(cx);
        let now = match self.deck.read(cx).bar().preferences.shows_remaining_time {
            // Both are cut to seconds first, as the view does.
            true => format!("-{}", clock((duration / 1000 - position / 1000) * 1000)),
            false => clock(position),
        };
        (now, clock(duration))
    }

    /// Whoever draws it observes `bar`.
    pub fn slider(bar: &Entity<Self>, id: &'static str, cx: &App) -> Slider {
        let (position, duration) = bar.read(cx).place(cx);
        let progress = if duration > 0 { position as f32 / duration as f32 } else { 0.0 };
        let on = |act: fn(&mut Self, f32, &mut Context<Self>)| {
            let bar = bar.downgrade();
            move |place: f32, _: &mut Window, cx: &mut App| {
                let _ = bar.update(cx, |bar, cx| act(bar, place, cx));
            }
        };
        Slider::new(id, progress)
            .step(if duration > 0 { 1000.0 / duration as f32 } else { 0.0 })
            .on_input(on(|bar, place, cx| {
                bar.held = Some(place);
                cx.notify();
            }))
            .on_commit(on(|bar, place, cx| {
                bar.held = None;
                bar.seek_to(place, cx);
            }))
            .on_wheel(on(|bar, turn, cx| {
                bar.deck.update(cx, |deck, cx| deck.seek_by(f64::from(turn) * WHEEL_SECONDS, cx));
            }))
    }

    fn seek_to(&mut self, place: f32, cx: &mut Context<Self>) {
        self.deck.update(cx, |deck, cx| {
            let Some(song) = &deck.bar().song else { return };
            // The view's range input moves by whole seconds.
            let length = song.duration_ms as f64 / 1000.0;
            deck.seek((f64::from(place) * length).round().min(length), cx);
        });
        cx.notify();
    }
}
