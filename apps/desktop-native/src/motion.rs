//! How things move: the durations and curves of `styles.css` (`--dur-*`, `--ease-*`), and what plays
//! them. [`appear`] is a `@keyframes` from something to the element as it is, [`Leaving`] shows the
//! picture of what is gone while it goes, [`glide`] is a CSS transition of one value.
//!
//! Nothing moves when the user prefers so, in this application or in Windows. The window the stand
//! photographs shows everything where it ends, or at one moment of it (`--motion`).

use std::cell::RefCell;
use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui_kit::base::{Easing, Interpolate, LinearStop};
use gpui_kit::*;

const fn ms(count: u64) -> Duration {
    Duration::from_millis(count)
}

/// `--dur-1` to `--dur-4`.
pub const TOUCH: Duration = ms(120);
pub const SHORT: Duration = ms(180);
pub const MEDIUM: Duration = ms(260);
pub const LONG: Duration = ms(360);

/// How fast something goes on its way: the timing functions of the web view.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Curve {
    Linear,
    /// CSS `ease`, `ease-in`, `ease-out` and `ease-in-out`.
    Ease,
    EaseIn,
    EaseOut,
    EaseInOut,
    /// Tailwind's own, for what changes its colour.
    Colour,
    /// `--ease-out`, for what comes and goes.
    Out,
    /// `--ease-spring`: past the end and back.
    Spring,
    /// `motion.ts`: `ARRIVE`, `LEAVE`, `GLIDE`, and the flight of a cover to the queue.
    Arrive,
    Leave,
    Glide,
    Flight,
}

impl Curve {
    /// How far it has come when this share of the time is over.
    pub fn at(self, share: f32) -> f32 {
        /// The stops of `--ease-spring`, at equal distances.
        const SPRING: [f32; 25] = [
            0.0, 0.06, 0.198, 0.365, 0.532, 0.68, 0.801, 0.892, 0.957, 1.0, 1.024, 1.036, 1.038, 1.036, 1.03, 1.024,
            1.018, 1.012, 1.007, 1.004, 1.001, 1.0, 0.999, 0.999, 1.0,
        ];
        thread_local! {
            static SPRINGING: Easing = Easing::linear_stops(SPRING.map(LinearStop::new)).unwrap_or_default();
        }
        let bezier = |x1, y1, x2, y2| Easing::CubicBezier { x1, y1, x2, y2 };
        let easing = match self {
            Self::Linear => Easing::Linear,
            Self::Ease => Easing::Ease,
            Self::EaseIn => Easing::EaseIn,
            Self::EaseOut => Easing::EaseOut,
            Self::EaseInOut => Easing::EaseInOut,
            Self::Colour => bezier(0.4, 0.0, 0.2, 1.0),
            Self::Out => bezier(0.23, 1.0, 0.32, 1.0),
            Self::Spring => return SPRINGING.with(|spring| spring.sample(share)),
            Self::Arrive => bezier(0.22, 1.0, 0.36, 1.0),
            Self::Leave => bezier(0.4, 0.0, 1.0, 1.0),
            Self::Glide => bezier(0.33, 0.0, 0.2, 1.0),
            Self::Flight => bezier(0.5, 0.0, 0.75, 0.5),
        };
        easing.sample(share)
    }
}

/// How long something takes, what it waits for first, and how it goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Timing {
    lasts: Duration,
    after: Duration,
    curve: Curve,
}

impl Timing {
    pub const fn new(lasts: Duration, curve: Curve) -> Self {
        Self { lasts, after: Duration::ZERO, curve }
    }

    /// It stays at its beginning this long.
    pub const fn after(mut self, wait: Duration) -> Self {
        self.after = wait;
        self
    }

    /// How far it has come after this time; none once it is over.
    fn at(self, elapsed: Duration) -> Option<f32> {
        let share = elapsed.saturating_sub(self.after).as_secs_f32() / self.lasts.as_secs_f32();
        (share < 1.0).then(|| self.curve.at(share))
    }
}

/// The clock of everything that moves.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Clock {
    #[default]
    Running,
    /// Everything is where it ends.
    Settled,
    /// Everything that has begun is this far, for the stand.
    Held(Duration),
}

impl Global for Clock {}

/// Whether nothing is to move.
pub fn is_still(cx: &App) -> bool {
    cx.reduce_motion() || cx.try_global::<Clock>() == Some(&Clock::Settled)
}

/// How far what began then has come; none once it is over, or when nothing moves. The view is drawn
/// again for as long as there is an answer.
pub fn share(since: Instant, timing: Timing, window: &Window, cx: &App) -> Option<f32> {
    let share = timing.at(elapsed(since, cx)?)?;
    window.request_animation_frame();
    Some(share)
}

/// The time since then by the clock of what moves; none when nothing does.
pub fn elapsed(since: Instant, cx: &App) -> Option<Duration> {
    match cx.try_global::<Clock>().copied().unwrap_or_default() {
        _ if is_still(cx) => None,
        Clock::Held(at) => Some(at),
        _ => Some(cx.background_executor().now().saturating_duration_since(since)),
    }
}

/// How an element looks on the way from one effect to another.
pub fn between(from: GroupEffect, to: GroupEffect, share: f32) -> GroupEffect {
    let mix = |a: f32, b: f32| a + (b - a) * share;
    let pixels = |a: Pixels, b: Pixels| a + (b - a) * share;
    GroupEffect {
        opacity: mix(from.opacity, to.opacity).clamp(0.0, 1.0),
        shift: point(pixels(from.shift.x, to.shift.x), pixels(from.shift.y, to.shift.y)),
        scale: point(mix(from.scale.x, to.scale.x), mix(from.scale.y, to.scale.y)),
        turn: Radians(mix(from.turn.0, to.turn.0)),
        origin: point(mix(from.origin.x, to.origin.x), mix(from.origin.y, to.origin.y)),
        blur: pixels(from.blur, to.blur).max(Pixels::ZERO),
    }
}

/// An effect by its parts: see [`GroupEffect`].
pub fn clear() -> GroupEffect {
    GroupEffect { opacity: 0.0, ..GroupEffect::default() }
}

pub fn shifted(effect: GroupEffect, x: Pixels, y: Pixels) -> GroupEffect {
    GroupEffect { shift: point(x, y), ..effect }
}

pub fn scaled(effect: GroupEffect, scale: f32) -> GroupEffect {
    GroupEffect { scale: point(scale, scale), ..effect }
}

/// The child comes from `from` to where it is, once: when it is first drawn under this id.
pub fn appear(id: impl Into<ElementId>, from: GroupEffect, timing: Timing, child: impl IntoElement) -> Appear {
    Appear { id: id.into(), from, timing, painted: None, child: child.into_any_element() }
}

/// See [`appear`].
#[derive(IntoElement)]
pub struct Appear {
    id: ElementId,
    from: GroupEffect,
    timing: Timing,
    painted: Option<Painted>,
    child: AnyElement,
}

impl Appear {
    /// Keeps where it was painted, for [`Leaving::leave`].
    pub fn keep(mut self, painted: &Painted) -> Self {
        self.painted = Some(painted.clone());
        self
    }
}

impl RenderOnce for Appear {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let began = window.use_keyed_state(self.id, cx, |_, cx| cx.background_executor().now());
        let share = share(*began.read(cx), self.timing, window, cx);
        let to = GroupEffect { origin: self.from.origin, ..GroupEffect::default() };
        let effect = share.map_or(to, |share| between(self.from, to, share));
        let child = group(self.child).effect(effect);
        match &self.painted {
            Some(painted) => child.keep(painted),
            None => child,
        }
    }
}

struct Gone {
    picture: Picture,
    to: GroupEffect,
    timing: Timing,
    since: Instant,
}

/// The pictures of what has gone from a layer, while they go. What is gone does nothing any more: it
/// is only seen.
#[derive(Clone, Default)]
pub struct Leaving(Rc<RefCell<Vec<Gone>>>);

impl Leaving {
    /// Shows what `painted` kept in the last frame on its way to `to`. Call it as the element goes.
    pub fn leave(&self, painted: &Painted, to: GroupEffect, timing: Timing, window: &Window, cx: &App) {
        if let Some(picture) = window.picture_of(painted).filter(|_| !is_still(cx)) {
            self.0.borrow_mut().push(Gone { picture, to, timing, since: cx.background_executor().now() });
        }
    }

    pub fn is_empty(&self) -> bool {
        self.0.borrow().is_empty()
    }

    /// Nothing is on its way any more.
    pub fn clear(&self) {
        self.0.borrow_mut().clear();
    }

    /// The pictures, over what was drawn before; none when there are none.
    pub fn view(&self) -> Option<impl IntoElement + use<>> {
        let gone = self.0.clone();
        let paint = move |_: Bounds<Pixels>, (): (), window: &mut Window, cx: &mut App| {
            gone.borrow_mut().retain(|gone| {
                let Some(share) = share(gone.since, gone.timing, window, cx) else { return false };
                let from = GroupEffect { origin: gone.to.origin, ..GroupEffect::default() };
                window.paint_picture(&gone.picture, between(from, gone.to, share));
                true
            });
        };
        (!self.is_empty()).then(|| canvas(|_, _, _| (), paint).absolute().size_0())
    }
}

/// A value on its way, as a CSS transition has it.
#[derive(Clone)]
struct Way<T> {
    from: T,
    to: T,
    since: Instant,
    timing: Timing,
    /// How much of its time a way that was turned back takes.
    part: f32,
}

impl<T: Interpolate + PartialEq> Way<T> {
    fn at(&self, window: &Window, cx: &App) -> Option<(T, f32)> {
        let timing = Timing { lasts: self.timing.lasts.mul_f32(self.part), ..self.timing };
        let share = (self.part > 0.0).then(|| share(self.since, timing, window, cx)).flatten()?;
        Some((self.from.interpolate(&self.to, share), share))
    }

    /// Where it is now, going to `target` from now on if that is new.
    fn go(&mut self, target: T, timing: Timing, window: &Window, cx: &App) -> T {
        let now = self.at(window, cx);
        if self.to != target {
            let (from, share) = now.unwrap_or_else(|| (self.to.clone(), 1.0));
            // Back where it came from, it takes as long as it took so far.
            let is_back = self.from == target && share < 1.0;
            let part = if is_back { (share * self.part + 1.0 - self.part).clamp(0.0, 1.0) } else { 1.0 };
            *self = Self { from, to: target, since: cx.background_executor().now(), timing, part };
            return self.at(window, cx).map_or_else(|| self.to.clone(), |(now, _)| now);
        }
        now.map_or(target, |(now, _)| now)
    }
}

/// A CSS `transition`: the value now, on its way to `target` since that changed.
pub fn glide<T: Interpolate + PartialEq + 'static>(
    id: impl Into<ElementId>,
    target: T,
    timing: Timing,
    window: &mut Window,
    cx: &mut App,
) -> T {
    let start = target.clone();
    let way = window.use_keyed_state(id, cx, |_, cx| Way {
        from: start.clone(),
        to: start,
        since: cx.background_executor().now(),
        timing,
        part: 0.0,
    });
    if is_still(cx) {
        return target;
    }
    let mut now = way.read(cx).clone();
    let value = now.go(target, timing, window, cx);
    way.update(cx, |way, _| *way = now);
    value
}

#[cfg(test)]
mod tests {
    use gpui_kit::{
        Context, Entity, IntoElement, Painted, ParentElement, Render, Styled, TestAppContext, VisualTestContext,
        Window, div, px, red,
    };

    use super::{Curve, Leaving, Timing, appear, clear, glide, ms, shifted};

    #[test]
    fn the_curves_are_those_of_the_web_view() {
        for curve in [Curve::Out, Curve::Spring, Curve::Arrive, Curve::Leave, Curve::Colour] {
            assert_eq!((curve.at(0.0), curve.at(1.0)), (0.0, 1.0), "{curve:?}");
        }
        assert!(Curve::Spring.at(0.5) > 1.03);
        assert!(Curve::Out.at(0.25) > 0.7);
        assert!(Curve::Leave.at(0.5) < 0.4);
    }

    /// A box that goes right, and one that comes and goes.
    struct Stand {
        to: f32,
        shown: f32,
        has_layer: bool,
        painted: Painted,
        leaving: Leaving,
    }

    impl Render for Stand {
        fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            self.shown = glide("way", self.to, Timing::new(ms(100), Curve::Linear), window, cx);
            let layer = self.has_layer.then(|| {
                let from = shifted(clear(), px(0.0), px(10.0));
                appear("layer", from, Timing::new(ms(100), Curve::Linear), div().size(px(20.0)).bg(red()))
                    .keep(&self.painted)
            });
            div().size_full().children(layer).children(self.leaving.view())
        }
    }

    fn open(cx: &mut TestAppContext) -> (Entity<Stand>, &mut VisualTestContext) {
        let stand = |_: &mut Window, _: &mut Context<Stand>| Stand {
            to: 0.0,
            shown: 0.0,
            has_layer: true,
            painted: Painted::default(),
            leaving: Leaving::default(),
        };
        cx.add_window_view(stand)
    }

    /// The same view a while later.
    fn pass(stand: &Entity<Stand>, time: u64, cx: &mut VisualTestContext) -> f32 {
        cx.executor().advance_clock(ms(time));
        stand.update(cx, |_, cx| cx.notify());
        cx.run_until_parked();
        stand.read_with(cx, |stand, _| stand.shown)
    }

    #[gpui_kit::test]
    fn a_value_turned_back_takes_as_long_as_it_went(cx: &mut TestAppContext) {
        let (stand, cx) = open(cx);
        stand.update(cx, |stand, _| stand.to = 10.0);
        assert_eq!(pass(&stand, 0, cx), 0.0);
        assert!((pass(&stand, 40, cx) - 4.0).abs() < 0.01);
        stand.update(cx, |stand, _| stand.to = 0.0);
        assert!((pass(&stand, 0, cx) - 4.0).abs() < 0.01);
        assert!((pass(&stand, 20, cx) - 2.0).abs() < 0.01);
        assert_eq!(pass(&stand, 20, cx), 0.0);
    }

    #[gpui_kit::test]
    fn what_goes_is_seen_for_a_while(cx: &mut TestAppContext) {
        let (stand, cx) = open(cx);
        pass(&stand, 100, cx);
        cx.update(|window, cx| {
            stand.update(cx, |stand, cx| {
                stand.leaving.leave(&stand.painted, clear(), Timing::new(ms(50), Curve::Ease), window, cx);
                stand.has_layer = false;
                cx.notify();
            });
        });
        pass(&stand, 30, cx);
        assert!(stand.read_with(cx, |stand, _| !stand.leaving.is_empty()));
        pass(&stand, 30, cx);
        assert!(stand.read_with(cx, |stand, _| stand.leaving.is_empty()));
    }

    #[gpui_kit::test]
    fn nothing_moves_when_the_user_prefers_so(cx: &mut TestAppContext) {
        cx.update(|cx| cx.set_reduce_motion(true));
        let (stand, cx) = open(cx);
        stand.update(cx, |stand, _| stand.to = 10.0);
        assert_eq!(pass(&stand, 0, cx), 10.0);
        cx.update(|window, cx| {
            stand.update(cx, |stand, cx| {
                stand.leaving.leave(&stand.painted, clear(), Timing::new(ms(50), Curve::Ease), window, cx);
            });
        });
        assert!(stand.read_with(cx, |stand, _| stand.leaving.is_empty()));
    }
}
