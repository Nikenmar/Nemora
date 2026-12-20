//! `EqualizerBars.tsx`: the four bars beside the song that plays. They bounce, each in its own time,
//! or follow the song's own bands if the user wants that, and stand where they are while it is paused.
//! Bouncing, they are quads the window moves itself (fork F34): nothing is drawn anew while they do.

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
/// The same pace for the bars the window moves.
const FPS: f32 = 30.0;
/// How low a bar goes, of its full height.
const LOW: f32 = 0.3;

/// The bars, the same in every place they are drawn.
pub struct EqualizerBars {
    parts: Parts,
    /// The seconds they had moved when they last stood still, or when the window took them over.
    moved: f64,
    /// When the window began to move them, on the app's animation clock; none while it does not.
    since: Option<Duration>,
    /// Whether they follow the song's bands, as they did when last asked.
    live: bool,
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
            since: None,
            live: false,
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

    /// Bars that follow the bands step with the analysis; the others the window moves, so they are
    /// drawn only when they begin or stop.
    fn keep_up(&mut self, cx: &mut Context<Self>) {
        let is_playing = self.parts.deck.read(cx).bar().is_playing && !is_still(cx);
        let live = self.is_live(cx);
        self.ticker.run(is_playing && live, TICK, Self::step, cx);
        let now = cx.synced_animation_time();
        match (is_playing && !live, self.since) {
            (true, None) => self.since = Some(now),
            (false, Some(since)) => {
                self.moved += now.saturating_sub(since).as_secs_f64();
                self.since = None;
            }
            _ if live == self.live => return,
            _ => {}
        }
        self.live = live;
        cx.notify();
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
    LOW + (1.0 - LOW) * up(part)
}

/// How far up a bar is at a part of its time, of the way from its lowest to its full height.
fn up(part: f32) -> f32 {
    if part < 0.5 { Curve::EaseInOut.at(part * 2.0) } else { 1.0 - Curve::EaseInOut.at(part * 2.0 - 1.0) }
}

/// A bar in `column` as the window moves it: lowest where it is painted, at the full column at the
/// top of its bounce, `moved` seconds on its way when the animation clock read `since`.
fn moving_bar(
    column: Bounds<Pixels>,
    (lasts, ahead): (Duration, Duration),
    moved: f64,
    since: Duration,
) -> (Bounds<Pixels>, QuadMotion) {
    let low = column.size.height * LOW;
    let from = Bounds::new(point(column.origin.x, column.bottom() - low), size(column.size.width, low));
    let ahead = (moved + ahead.as_secs_f64() - since.as_secs_f64()).rem_euclid(lasts.as_secs_f64());
    let motion = QuadMotion::new(lasts, column).ahead(Duration::from_secs_f64(ahead)).easing(up).with_max_fps(FPS);
    (from, motion)
}

impl Render for EqualizerBars {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let echo = cx.global::<Tokens>().echo;
        let row = div().w(tw(3.5)).h(tw(3.0)).flex().items_end().justify_between();
        if let Some(since) = self.since
            && !self.is_live(cx)
            && !is_still(cx)
        {
            let moved = self.moved;
            return row.children(BARS.map(|timing| {
                let paint = move |column: Bounds<Pixels>, _, window: &mut Window, _: &mut App| {
                    let (from, motion) = moving_bar(column, timing, moved, since);
                    window.paint_moving_quad(fill(from, echo).corner_radii(column.size.width / 2.0), motion);
                };
                canvas(|_, _, _| (), paint).w(css(2.0)).h_full().into_any_element()
            }));
        }
        let bars = self
            .heights(cx)
            .map(|height| div().w(css(2.0)).h(tw(3.0 * height)).rounded_full().bg(echo).into_any_element());
        row.children(bars)
    }
}

/// The bars, in the row of the song that plays.
pub fn bars(parts: &Parts, window: &mut Window, cx: &mut App) -> Div {
    let bars = window.use_keyed_state("equalizer-bars", cx, |_, cx| EqualizerBars::new(parts.clone(), cx));
    div().flex_none().mr(tw(0.5)).child(bars)
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use gpui_kit::{Bounds, point, px, size};

    use super::{BARS, bounce, moving_bar};

    #[test]
    fn a_bar_goes_up_and_down() {
        assert_eq!((bounce(0.0), bounce(0.5)), (0.3, 1.0));
        assert!((bounce(0.25) - 0.65).abs() < 0.01 && (bounce(0.75) - 0.65).abs() < 0.01);
    }

    /// The window moves each bar as high as the bars drawn step by step stood, from where they
    /// stopped: 1.3 s moved before, taken over at 7 s on the clock.
    #[test]
    fn a_bar_the_window_moves_stands_where_a_drawn_one_would() {
        let column = Bounds::new(point(px(4.0), px(10.0)), size(px(2.0), px(12.0)));
        let (moved, since) = (1.3, Duration::from_secs(7));
        for timing @ (lasts, ahead) in BARS {
            let (from, motion) = moving_bar(column, timing, moved, since);
            for later in [0.0, 0.11, 0.37, 0.5, 0.92, 2.25] {
                let clock = since + Duration::from_secs_f64(later);
                let at = motion.at(from, clock);
                let part = ((moved + later + ahead.as_secs_f64()) / lasts.as_secs_f64()).fract() as f32;
                let height = 12.0 * bounce(part);
                assert!((at.size.height.as_f32() - height).abs() < 1e-3, "{timing:?} at {later}: {at:?}, not {height}");
                assert!((at.bottom().as_f32() - 22.0).abs() < 1e-3, "it stands on the bottom");
                assert_eq!((at.origin.x, at.size.width), (px(4.0), px(2.0)));
            }
        }
    }
}
