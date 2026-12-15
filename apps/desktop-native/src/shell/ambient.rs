//! `AmbientLayer.tsx`: the full screen left alone. After a minute without a touch the controls fade
//! away, and two fields of light in the cover's tones drift behind the song and breathe with it.

use std::time::{Duration, Instant};

use gpui_kit::*;

use crate::layers::Tips;
use crate::look::Look;
use crate::parts::Parts;
use crate::shapes::Shape;
use crate::theme::Tokens;
use crate::timing::{Stillness, Ticker};
use crate::visuals::follow;

const AFTER: Duration = Duration::from_secs(60);
const TICK: Duration = Duration::from_millis(33);
/// How long the fields take to appear and the controls to go, in seconds.
const APPEAR: f32 = 2.4;
const LEAVE: f32 = 1.6;

pub struct Ambient {
    parts: Parts,
    look: Entity<Look>,
    /// The full screen is open and the user prefers this.
    is_wanted: bool,
    stillness: Stillness,
    /// Since when it is on.
    since: Option<Instant>,
    /// How loud the song is, 0 to 1.
    level: f64,
    ticker: Ticker,
    mouse: Point<Pixels>,
}

impl Ambient {
    pub fn new(parts: Parts, look: Entity<Look>, cx: &mut Context<Self>) -> Self {
        cx.observe(&parts.deck, |ambient, _, cx| ambient.keep_up(cx)).detach();
        cx.observe(&parts.shapes, |ambient, _, cx| ambient.keep_up(cx)).detach();
        Self {
            parts,
            look,
            is_wanted: false,
            stillness: Stillness::default(),
            since: None,
            level: 0.6,
            ticker: Ticker::default(),
            mouse: Point::default(),
        }
    }

    pub fn is_on(&self) -> bool {
        self.since.is_some()
    }

    /// How much of the controls is seen, 0 to 1.
    pub fn controls(&self, cx: &App) -> f32 {
        match self.seconds(cx) {
            None => 1.0,
            Some(_) if cx.reduce_motion() => 0.0,
            Some(seconds) => 1.0 - (seconds / LEAVE).min(1.0).powi(2),
        }
    }

    /// The user is here: the controls are back, and the minute begins again.
    pub fn wake(&mut self, cx: &mut Context<Self>) {
        if !self.is_wanted {
            return;
        }
        if self.since.take().is_some() {
            self.ticker = Ticker::default();
            cx.notify();
        }
        self.stillness.touch(AFTER, Self::begin, cx);
    }

    fn begin(&mut self, cx: &mut Context<Self>) {
        self.since = Some(cx.background_executor().now());
        self.level = 0.6;
        cx.hide_cursor_until_mouse_moves();
        Tips::of_app(cx).update(cx, Tips::dismiss);
        self.ticker.run(!cx.reduce_motion(), TICK, Self::look, cx);
        cx.notify();
    }

    fn keep_up(&mut self, cx: &mut Context<Self>) {
        let is_wanted =
            self.parts.shapes.read(cx).shape() == Shape::Full && self.parts.deck.read(cx).bar().preferences.has_ambient;
        if is_wanted == self.is_wanted {
            return;
        }
        self.is_wanted = is_wanted;
        if is_wanted {
            return self.wake(cx);
        }
        self.stillness.stop();
        self.ticker = Ticker::default();
        self.since = None;
        cx.notify();
    }

    fn look(&mut self, cx: &mut Context<Self>) {
        let elapsed = self.ticker.elapsed(cx);
        let is_playing = self.parts.deck.read(cx).bar().is_playing;
        if is_playing && let Some(frame) = self.parts.visuals.update(cx, |visuals, cx| visuals.frame(cx)) {
            let goal = ((f64::from(frame[0]) - 0.55) / 0.35).clamp(0.0, 1.0);
            self.level = follow(self.level, goal, elapsed, 0.6, 1.2);
        }
        cx.notify();
    }

    fn seconds(&self, cx: &App) -> Option<f32> {
        Some((cx.background_executor().now() - self.since?).as_secs_f32())
    }

    /// Any touch wakes it, wherever it lands; one that finds it on does nothing else.
    fn on_touch(entity: &Entity<Self>, cx: &mut App) {
        let was_on = entity.update(cx, |ambient, cx| {
            let was_on = ambient.is_on();
            ambient.wake(cx);
            was_on
        });
        if was_on {
            cx.stop_propagation();
        }
    }

    fn listen(entity: Entity<Self>) -> Canvas<()> {
        let paint = move |_: Bounds<Pixels>, (): (), window: &mut Window, _: &mut App| {
            let ambient = entity.clone();
            window.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
                // Windows also says where the mouse is when something under it has changed.
                let has_moved = phase.capture()
                    && ambient.update(cx, |ambient, _| {
                        std::mem::replace(&mut ambient.mouse, event.position) != event.position
                    });
                if has_moved {
                    ambient.update(cx, Self::wake);
                }
            });
            let ambient = entity.clone();
            window.on_mouse_event(move |_: &MouseDownEvent, phase, _, cx| {
                if phase.capture() {
                    Self::on_touch(&ambient, cx);
                }
            });
            window.on_mouse_event(move |_: &ScrollEvent, phase, _, cx| {
                if phase.capture() {
                    Self::on_touch(&entity, cx);
                }
            });
        };
        canvas(|_, _, _| {}, paint)
    }
}

/// `ambientDrift`: how far a field has gone, in shares of the window, and how large it is. It goes
/// there and back, each way in `period` seconds; the second field begins from the far end.
fn drift(seconds: f32, period: f32, from_the_end: bool) -> (f32, f32, f32) {
    const FRAMES: [(f32, f32, f32); 3] = [(0.0, 0.0, 1.0), (0.12, 0.08, 1.15), (0.04, 0.18, 0.95)];
    let way = seconds / period;
    let is_back = (way as u32 % 2 == 1) != from_the_end;
    let at = 2.0 * if is_back { 1.0 - way.fract() } else { way.fract() };
    let (frame, t) = if at < 1.0 { (0, at) } else { (1, at - 1.0) };
    let t = ease_in_out(t);
    let (from, to) = (FRAMES[frame], FRAMES[frame + 1]);
    let between = |from: f32, to: f32| from + (to - from) * t;
    (between(from.0, to.0), between(from.1, to.1), between(from.2, to.2))
}

/// A light in `tone` with its middle at `center`, `side` of the window large.
fn field(tone: Rgba, center: (f32, f32), side: f32, (x, y, scale): (f32, f32, f32)) -> Div {
    let middle = (GradientLength::Fraction(0.5), GradientLength::Fraction(0.5));
    let stops = css_color_stops(&[(tone.into(), None), (Rgba { a: 0.0, ..tone }.into(), None)]);
    let side = side * scale;
    div()
        .absolute()
        .left(relative(center.0 + x - side / 2.0))
        .top(relative(center.1 + y - side / 2.0))
        .w(relative(side))
        .h(relative(side))
        .bg(css_radial_gradient(RadialShape::Ellipse, RadialExtent::ClosestSide, middle, &stops))
}

impl Render for Ambient {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let layer = self.seconds(cx).map(|seconds| {
            let [first, second] = self.look.read(cx).tones().unwrap_or([cx.global::<Tokens>().accent; 2]);
            let (seconds, strength) = match cx.reduce_motion() {
                true => (0.0, 1.0),
                false => {
                    let left = 1.0 - (seconds / APPEAR).min(1.0);
                    (seconds, (1.0 - left * left) * (0.55 + 0.45 * self.level as f32))
                }
            };
            div()
                .debug_selector(|| "ambient".into())
                .absolute()
                .inset_0()
                .overflow_hidden()
                .opacity(strength)
                .child(field(first, (0.2, 0.2), 0.9, drift(seconds, 47.0, false)))
                .child(field(second, (0.85, 0.85), 0.8, drift(seconds, 61.0, true)))
        });
        div().absolute().inset_0().children(layer).child(Self::listen(cx.entity()).size_0())
    }
}

#[cfg(test)]
mod tests {
    use super::drift;

    #[test]
    fn a_field_goes_there_and_back() {
        let is_near = |(x, y, scale): (f32, f32, f32), to: (f32, f32, f32)| {
            [(x, to.0), (y, to.1), (scale, to.2)].iter().all(|(a, b)| (a - b).abs() < 0.001)
        };
        let (start, middle, end) = ((0.0, 0.0, 1.0), (0.12, 0.08, 1.15), (0.04, 0.18, 0.95));
        assert!(is_near(drift(0.0, 10.0, false), start));
        assert!(is_near(drift(5.0, 10.0, false), middle));
        assert!(is_near(drift(10.0, 10.0, false), end));
        assert!(is_near(drift(15.0, 10.0, false), middle));
        assert!(is_near(drift(20.0, 10.0, false), start));
        assert!(is_near(drift(0.0, 10.0, true), end));
        assert!(is_near(drift(10.0, 10.0, true), start));
    }
}
