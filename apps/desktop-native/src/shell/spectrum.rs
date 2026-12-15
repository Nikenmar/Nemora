//! `SpectrumBars.tsx`: thin bars under the full screen's cover, moving with the music.

use std::time::Duration;

use gpui_kit::*;

use crate::css::css;
use crate::parts::Parts;
use crate::shapes::Shape;
use crate::theme::Tokens;
use crate::timing::Ticker;
use crate::visuals::{Range, follow};

const COUNT: usize = 24;
/// The width of a bar and the height of them all, in CSS pixels.
const BAR: f32 = 3.0;
const HEIGHT: f32 = 32.0;
/// The analysis has thirty frames a second.
const TICK: Duration = Duration::from_millis(33);

/// The bands spread over the bars, each bar between its two nearest bands and in its own recent
/// range.
pub struct SpectrumBars {
    parts: Parts,
    levels: [f64; COUNT],
    ranges: [Range; COUNT],
    ticker: Ticker,
}

impl SpectrumBars {
    pub fn new(parts: Parts, cx: &mut Context<Self>) -> Self {
        cx.observe(&parts.deck, |bars, _, cx| bars.keep_up(cx)).detach();
        cx.observe(&parts.shapes, |bars, _, cx| bars.keep_up(cx)).detach();
        cx.observe(&parts.visuals, |bars, _, cx| bars.keep_up(cx)).detach();
        Self { parts, levels: [0.0; COUNT], ranges: [Range::default(); COUNT], ticker: Ticker::default() }
    }

    /// The user wants them, and motion at all: standing still they would say nothing.
    pub fn are_wanted(&self, cx: &App) -> bool {
        self.parts.deck.read(cx).bar().preferences.shows_spectrum && !cx.reduce_motion()
    }

    /// Moves while the song plays, and stands where it was paused.
    fn keep_up(&mut self, cx: &mut Context<Self>) {
        let is_shown = self.parts.shapes.read(cx).shape() == Shape::Full && self.are_wanted(cx);
        let is_playing = self.parts.deck.read(cx).bar().is_playing;
        self.ticker.run(is_shown && is_playing, TICK, Self::look, cx);
        if is_shown {
            self.look(cx);
        }
    }

    fn look(&mut self, cx: &mut Context<Self>) {
        let Some(frame) = self.parts.visuals.update(cx, |visuals, cx| visuals.frame(cx)) else { return };
        let elapsed = self.ticker.elapsed(cx);
        let [_, bands @ ..] = frame.as_slice() else { return };
        for (i, (level, range)) in self.levels.iter_mut().zip(&mut self.ranges).enumerate() {
            let goal = range.read(band_at(bands, i), elapsed).powf(1.5).max(0.04);
            *level = follow(*level, goal, elapsed, 0.03, 0.18);
        }
        cx.notify();
    }
}

/// What bar `i` stands for: between the two bands nearest to it.
fn band_at(bands: &[f32], i: usize) -> f64 {
    let at = i as f64 / (COUNT - 1) as f64 * bands.len().saturating_sub(1) as f64;
    let band = |i: usize| bands.get(i.min(bands.len().saturating_sub(1))).copied().map_or(0.0, f64::from);
    let low = at as usize;
    band(low) + (band(low + 1) - band(low)) * at.fract()
}

impl Render for SpectrumBars {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (levels, ink) = (self.levels, Rgba { a: 0.6, ..cx.global::<Tokens>().on_media });
        let bars = canvas(
            |_, _, _| {},
            move |bounds, (), window, _| {
                let width = css(BAR);
                let step = (bounds.size.width - width) / (COUNT - 1) as f32;
                for (i, level) in levels.into_iter().enumerate() {
                    let height = (bounds.size.height * level as f32).max(width);
                    let origin = point(bounds.left() + step * i as f32, bounds.bottom() - height);
                    let bar = Bounds { origin, size: size(width, height) };
                    window.paint_quad(fill(bar, ink).corner_radii(width / 2.0));
                }
            },
        );
        div().debug_selector(|| "spectrum".into()).w_full().h(css(HEIGHT)).child(bars.size_full())
    }
}

#[cfg(test)]
mod tests {
    use super::{COUNT, band_at};

    #[test]
    fn the_bars_span_the_bands_from_the_lowest_to_the_highest() {
        let bands: Vec<f32> = (0..12_u8).map(f32::from).collect();
        assert_eq!(band_at(&bands, 0), 0.0);
        assert_eq!(band_at(&bands, COUNT - 1), 11.0);
        assert!((band_at(&bands, 1) - 11.0 / 23.0).abs() < 1e-6);
        assert_eq!(band_at(&[], 5), 0.0);
    }
}
