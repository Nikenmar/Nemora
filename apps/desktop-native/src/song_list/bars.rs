//! `EqualizerBars.tsx`: the four bars beside the song that plays. They bounce, each in its own time,
//! or follow the song's own bands if the user wants that, and stand where they are while it is paused.

use std::time::Duration;

use gpui_kit::*;

use crate::css::{css, tw};
use crate::motion::{Curve, is_still, ms};
use crate::parts::Parts;
use crate::theme::Tokens;
use crate::timing::Ticker;
use crate::visuals::{Range, follow};

/// How long each bar goes up and down, and how far on its way it begins, so the four never line up.
const BARS: [(Duration, Duration); 4] =
    [(ms(920), ms(350)), (ms(710), ms(600)), (ms(1080), ms(150)), (ms(830), ms(500))];
/// Where the bars stand when nothing moves.
const STILL: [f32; 4] = [0.91, 0.45, 0.42, 0.93];
/// Thirty steps a second are enough for bars this small, as the analysis of the songs has.
const TICK: Duration = ms(33);

/// The bars, the same in every place they are drawn.
pub struct EqualizerBars {
    parts: Parts,
    /// The seconds they have moved so far.
    moved: f64,
    levels: [f64; BARS.len()],
    ranges: [Range; BARS.len()],
    ticker: Ticker,
}

impl EqualizerBars {
    fn new(parts: Parts, cx: &mut Context<Self>) -> Self {
        cx.observe(&parts.deck, |bars, _, cx| bars.keep_up(cx)).detach();
        let mut bars = Self {
            parts,
            moved: 0.0,
            levels: [0.3; BARS.len()],
            ranges: Default::default(),
            ticker: Ticker::default(),
        };
        bars.keep_up(cx);
        bars
    }

    fn is_live(&self, cx: &App) -> bool {
        self.parts.deck.read(cx).bar().preferences.has_live_row_bars
    }

    fn keep_up(&mut self, cx: &mut Context<Self>) {
        let is_playing = self.parts.deck.read(cx).bar().is_playing && !is_still(cx);
        self.ticker.run(is_playing, TICK, Self::step, cx);
    }

    fn step(&mut self, cx: &mut Context<Self>) {
        let elapsed = self.ticker.elapsed(cx);
        self.moved += elapsed;
        if self.is_live(cx) {
            let frame = self.parts.visuals.update(cx, |visuals, cx| visuals.frame(cx));
            if let Some([_, bands @ ..]) = frame.as_deref() {
                self.follow(bands, elapsed);
            }
        }
        cx.notify();
    }

    /// The twelve bands read as four.
    fn follow(&mut self, bands: &[f32], elapsed: f64) {
        for ((level, range), bands) in self.levels.iter_mut().zip(&mut self.ranges).zip(bands.chunks(3)) {
            let mean = bands.iter().copied().map(f64::from).sum::<f64>() / bands.len() as f64;
            *level = follow(*level, range.read(mean, elapsed).max(0.15), elapsed, 0.04, 0.16);
        }
    }

    /// How high the bars are, of 1.
    fn heights(&self, cx: &App) -> [f32; BARS.len()] {
        if self.is_live(cx) {
            return self.levels.map(|level| level as f32);
        }
        if is_still(cx) {
            return STILL;
        }
        BARS.map(|(lasts, ahead)| bounce(((self.moved + ahead.as_secs_f64()) / lasts.as_secs_f64()).fract() as f32))
    }
}

/// `eqBar`: from 0.3 to 1 and back.
fn bounce(part: f32) -> f32 {
    let up = if part < 0.5 { Curve::EaseInOut.at(part * 2.0) } else { 1.0 - Curve::EaseInOut.at(part * 2.0 - 1.0) };
    0.3 + 0.7 * up
}

impl Render for EqualizerBars {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let echo = cx.global::<Tokens>().echo;
        let bars = self.heights(cx).map(|height| div().w(css(2.0)).h(tw(3.0 * height)).rounded_full().bg(echo));
        div().w(tw(3.5)).h(tw(3.0)).flex().items_end().justify_between().children(bars)
    }
}

/// The bars, in the row of the song that plays.
pub fn bars(parts: &Parts, window: &mut Window, cx: &mut App) -> Div {
    let bars = window.use_keyed_state("equalizer-bars", cx, |_, cx| EqualizerBars::new(parts.clone(), cx));
    div().flex_none().mr(tw(0.5)).child(bars)
}

#[cfg(test)]
mod tests {
    use super::bounce;

    #[test]
    fn a_bar_goes_up_and_down() {
        assert_eq!((bounce(0.0), bounce(0.5)), (0.3, 1.0));
        assert!((bounce(0.25) - 0.65).abs() < 0.01 && (bounce(0.75) - 0.65).abs() < 0.01);
    }
}
