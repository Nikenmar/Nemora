//! How things move: the durations and curves of `styles.css` (`--dur-*`, `--ease-*`), and what plays
//! them. [`appear`] is a `@keyframes` from something to the element as it is, [`passing`] is that and
//! the way out of what was there before, [`glide`] is a CSS transition of one value.
//!
//! Nothing moves when the user prefers so, in this application or in Windows. The window the stand
//! photographs shows everything where it ends, or at one moment of it (`--motion`).

use std::cell::RefCell;
use std::collections::HashMap;
use std::time::{Duration, Instant};

use gpui_kit::base::{Easing, Interpolate, LinearStop};
use gpui_kit::*;

use crate::css::css;
use crate::navigation::Step;

mod count;
mod flight;
mod queue;
mod scrolled;
mod scrolling;
pub use count::{Counting, counting};
pub use flight::{HERO_COVER, Landing, depart, flights, landing, name_cover, named_cover, turn_page};
pub use queue::{fly_to_queue, menu_opened_on, queue_button, queue_flight};
pub use scrolled::{Spot, gone, place_in, settled};
pub use scrolling::{Scrolling, scroll_time};

pub const fn ms(count: u64) -> Duration {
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
    /// Tailwind's `animate-pulse`.
    Pulse,
    /// `useCountUp`: `1 - (1 - t)³`, which is this curve exactly.
    Count,
    /// Chromium's smooth scroll of a page's own (`scrollIntoView` with `behavior: 'smooth'`).
    Scroll,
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
            Self::Pulse => bezier(0.4, 0.0, 0.6, 1.0),
            Self::Count => bezier(1.0 / 3.0, 1.0, 2.0 / 3.0, 1.0),
            Self::Scroll => bezier(0.4, 0.0, 0.0, 1.0),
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
    /// No time at all.
    pub const AT_ONCE: Self = Self::new(Duration::ZERO, Curve::Linear);

    pub const fn new(lasts: Duration, curve: Curve) -> Self {
        Self { lasts, after: Duration::ZERO, curve }
    }

    /// It stays at its beginning this long.
    pub const fn after(mut self, wait: Duration) -> Self {
        self.after = wait;
        self
    }

    /// How long it takes with the wait.
    pub fn lasts(self) -> Duration {
        self.after + self.lasts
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
    /// What began before is where it ends, what begins from then on stands this far on its way: for
    /// the stand.
    Held { from: Instant, at: Duration },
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

/// How far what began then has come, for what is not drawn by one window; none once it is over, or
/// when nothing moves.
pub fn progress(since: Instant, timing: Timing, cx: &App) -> Option<f32> {
    timing.at(elapsed(since, cx)?)
}

/// The time since then by the clock of what moves; none when nothing does.
pub fn elapsed(since: Instant, cx: &App) -> Option<Duration> {
    match cx.try_global::<Clock>().copied().unwrap_or_default() {
        _ if is_still(cx) => None,
        Clock::Held { from, at } => (since >= from).then_some(at),
        _ => Some(cx.background_executor().now().saturating_duration_since(since)),
    }
}

/// What is under the mouse changes its colours in this time (`transition-colors`), the wheel
/// scrolls as Chromium's does: 100 px a notch of three lines, gliding there (F26), and the middle
/// button scrolls as Chromium's does on Windows, the faster the farther the mouse goes from where
/// it was pressed (F32). Once, before the first window.
pub fn init(cx: &mut App) {
    cx.set_global(HoverMotion(|since, window, cx| share(since, Timing::new(ms(150), Curve::Colour), window, cx)));
    cx.set_global(WheelMotion { line: px(100.0 / 3.0), elapsed });
    MiddleClickAutoscroll::init(cx);
}

/// How much of its turn is over for something that goes on without end, each turn this long; none
/// when nothing moves. It begins when it is first drawn under this id.
fn turn(id: impl Into<ElementId>, lasts: Duration, window: &mut Window, cx: &mut App) -> Option<f32> {
    let began = window.use_keyed_state(id, cx, |_, cx| cx.background_executor().now());
    let elapsed = elapsed(*began.read(cx), cx)?;
    window.request_animation_frame();
    Some((elapsed.as_secs_f32() / lasts.as_secs_f32()).fract())
}

/// From 0 to 1 and back without end, each way with the curve: what pulses. 0 when nothing moves.
pub fn pulse(id: impl Into<ElementId>, lasts: Duration, curve: Curve, window: &mut Window, cx: &mut App) -> f32 {
    turn(id, lasts, window, cx).map_or(0.0, |part| match part * 2.0 {
        there if there < 1.0 => curve.at(there),
        back => 1.0 - curve.at(back - 1.0),
    })
}

/// From 0 to 1 with the curve, over and over, each time from the start; none when nothing moves.
pub fn sweep(
    id: impl Into<ElementId>,
    lasts: Duration,
    curve: Curve,
    window: &mut Window,
    cx: &mut App,
) -> Option<f32> {
    turn(id, lasts, window, cx).map(|part| curve.at(part))
}

/// `spin`: the child turns round without end, once in this time.
pub fn spinning(id: impl Into<ElementId>, lasts: Duration, curve: Curve, child: impl IntoElement) -> Spinning {
    Spinning { id: id.into(), lasts, curve, child: child.into_any_element() }
}

/// See [`spinning`].
#[derive(IntoElement)]
pub struct Spinning {
    id: ElementId,
    lasts: Duration,
    curve: Curve,
    child: AnyElement,
}

impl RenderOnce for Spinning {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let part = turn(self.id, self.lasts, window, cx).map_or(0.0, |part| self.curve.at(part));
        group(self.child).turn(radians(part * std::f32::consts::TAU))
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
        ..to
    }
}

/// No effect, and nothing to be seen.
pub const PLAIN: GroupEffect = GroupEffect {
    opacity: 1.0,
    shift: Point { x: Pixels::ZERO, y: Pixels::ZERO },
    scale: Point { x: 1.0, y: 1.0 },
    turn: Radians(0.0),
    origin: Point { x: 0.5, y: 0.5 },
    blur: Pixels::ZERO,
    lighter: false,
    isolated: false,
};
/// What comes and goes without a movement.
pub const NOTHING: Passage = Passage { from: PLAIN, comes: Timing::AT_ONCE, to: PLAIN, goes: Timing::AT_ONCE };
pub const CLEAR: GroupEffect = GroupEffect { opacity: 0.0, ..PLAIN };

pub fn shifted(effect: GroupEffect, x: Pixels, y: Pixels) -> GroupEffect {
    GroupEffect { shift: point(x, y), ..effect }
}

pub const fn scaled(effect: GroupEffect, scale: f32) -> GroupEffect {
    GroupEffect { scale: Point { x: scale, y: scale }, ..effect }
}

/// Where what comes with `appear-from-bottom` begins, and how long it takes.
const BELOW: (f32, Timing) = (12.0, Timing::new(ms(200), Curve::Out));

/// The way from one page to the next: the new one comes from the side the step leads to, the old one
/// goes to the other (`::view-transition-*(page)`).
pub fn turning(step: Step) -> Passage {
    let side = css(match step {
        Step::Forward => 12.0,
        Step::Back => -12.0,
    });
    Passage {
        from: shifted(CLEAR, side, Pixels::ZERO),
        comes: Timing::new(MEDIUM, Curve::Out),
        to: shifted(CLEAR, -side, Pixels::ZERO),
        goes: Timing::new(SHORT, Curve::Out),
    }
}

/// `appear-from-bottom` for what comes into a place of its own.
pub fn rising() -> Passage {
    let (below, comes) = (shifted(CLEAR, Pixels::ZERO, css(BELOW.0)), BELOW.1);
    Passage { from: below, comes, to: CLEAR, goes: Timing::AT_ONCE }
}

/// `appear-from-bottom`, which most of what is new on a page comes with.
pub fn from_below(id: impl Into<ElementId>, child: impl IntoElement) -> Appear {
    appear(id, shifted(CLEAR, Pixels::ZERO, css(BELOW.0)), BELOW.1, child)
}

/// A13: on the first Home of a session the tiles of its shelves rise in. The list keeps when each
/// began, so a tile that rose stays where it is when the page is left and come back to.
#[derive(Default)]
pub struct Rising {
    began: RefCell<HashMap<ElementId, Instant>>,
}

impl Rising {
    /// The tile at `at` of its shelf, which rises 30 ms after the one before it (eight apart at
    /// most) the first time it is drawn.
    pub fn tile(&self, id: ElementId, at: usize, child: impl IntoElement, window: &Window, cx: &App) -> Group {
        let now = || cx.background_executor().now();
        let began = *self.began.borrow_mut().entry(id).or_insert_with(now);
        let timing = Timing::new(MEDIUM, Curve::Out).after(ms(30 * at.min(7) as u64));
        group(child).effect(coming(shifted(CLEAR, Pixels::ZERO, css(8.0)), share(began, timing, window, cx)))
    }
}

/// The child comes from `from` to where it is, once: when it is first drawn under this id.
pub fn appear(id: impl Into<ElementId>, from: GroupEffect, timing: Timing, child: impl IntoElement) -> Appear {
    Appear { id: id.into(), from, timing, child: child.into_any_element() }
}

/// See [`appear`].
#[derive(IntoElement)]
pub struct Appear {
    id: ElementId,
    from: GroupEffect,
    timing: Timing,
    child: AnyElement,
}

impl RenderOnce for Appear {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let began = window.use_keyed_state(self.id, cx, |_, cx| cx.background_executor().now());
        let share = share(*began.read(cx), self.timing, window, cx);
        group(self.child).effect(coming(self.from, share))
    }
}

fn coming(from: GroupEffect, share: Option<f32>) -> GroupEffect {
    share.map_or(PLAIN, |share| between(from, GroupEffect { origin: from.origin, ..PLAIN }, share))
}

/// How something comes, and how it goes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Passage {
    pub from: GroupEffect,
    pub comes: Timing,
    pub to: GroupEffect,
    pub goes: Timing,
}

/// A place where things come and go: what is in it now by its name, if anything is. With another
/// name the new one comes and the one before goes; what is there from the first frame just is. What
/// goes is only a picture: the mouse does not find it. Draw it every frame, with nothing in it too.
pub fn passing<E: IntoElement>(
    id: impl Into<ElementId>,
    shown: Option<(impl Into<ElementId>, E)>,
    passage: Passage,
) -> Passing {
    let shown = shown.map(|(name, child)| (name.into(), child.into_any_element()));
    Passing { id: id.into(), shown, passage }
}

/// See [`passing`].
#[derive(IntoElement)]
pub struct Passing {
    id: ElementId,
    shown: Option<(ElementId, AnyElement)>,
    passage: Passage,
}

struct Gone {
    picture: Picture,
    from: GroupEffect,
    passage: Passage,
    since: Instant,
}

impl Gone {
    /// Where it is now; none once it is gone for good.
    fn at(&self, window: &Window, cx: &App) -> Option<GroupEffect> {
        let Passage { to, goes, .. } = self.passage;
        let from = GroupEffect { origin: to.origin, ..self.from };
        share(self.since, goes, window, cx).map(|share| between(from, to, share))
    }
}

struct Place {
    name: Option<ElementId>,
    /// When what is here came; none once it is where it belongs.
    since: Option<Instant>,
    /// Where it is on its way.
    at: GroupEffect,
    painted: Painted,
    gone: Option<Gone>,
}

impl Place {
    fn new(name: Option<ElementId>) -> Self {
        Self { name, since: None, at: PLAIN, painted: Painted::default(), gone: None }
    }

    fn view(&mut self, shown: Option<(ElementId, AnyElement)>, passage: Passage, window: &Window, cx: &App) -> Over {
        let (name, child) = shown.unzip();
        if self.name != name {
            let now = cx.background_executor().now();
            let picture = self.name.as_ref().and_then(|_| window.picture_of(&self.painted));
            self.gone = picture.map(|picture| Gone { picture, from: self.at, passage, since: now });
            (self.name, self.since, self.painted) = (name, Some(now), Painted::default());
        }
        let share = self.since.and_then(|since| share(since, passage.comes, window, cx));
        self.since = self.since.filter(|_| share.is_some());
        self.at = coming(passage.from, share);
        let picture = self.gone.as_ref().and_then(|gone| Some((gone.picture.clone(), gone.at(window, cx)?)));
        self.gone = self.gone.take().filter(|_| picture.is_some());
        let child = match child {
            Some(child) => group(child).effect(self.at).keep(&self.painted).into_any_element(),
            None => div().absolute().into_any_element(),
        };
        Over { picture, child }
    }
}

impl RenderOnce for Passing {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let first = self.shown.as_ref().map(|(name, _)| name.clone());
        let place = window.use_keyed_state(self.id, cx, |_, _| Place::new(first));
        place.update(cx, |place, cx| place.view(self.shown, self.passage, window, cx))
    }
}

/// The child, laid out as it is, over the picture of what was there before it.
struct Over {
    picture: Option<(Picture, GroupEffect)>,
    child: AnyElement,
}

impl Element for Over {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        (self.child.request_layout(window, cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        (): &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        self.child.prepaint(window, cx);
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        (): &mut (),
        (): &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        if let Some((picture, effect)) = &self.picture {
            window.paint_picture(picture, *effect);
        }
        self.child.paint(window, cx);
    }
}

/// A CSS `transition` kept by whoever draws it: for a value known only while painting.
#[derive(Clone, Default)]
pub struct Glide<T>(Option<Way<T>>);

impl<T: Interpolate + PartialEq> Glide<T> {
    /// The value now, on its way to `target` since that changed.
    pub fn to(&mut self, target: T, timing: Timing, window: &Window, cx: &App) -> T {
        if is_still(cx) {
            self.0 = None;
        }
        match &mut self.0 {
            Some(way) => way.go(target, timing, window, cx),
            None => {
                self.0 = Some(Way::at_rest(target.clone(), timing, cx));
                target
            }
        }
    }
}

/// The child glides along to where the layout puts it, instead of jumping there; the mouse finds it
/// where it is shown.
pub fn following(id: impl Into<ElementId>, timing: Timing, child: impl IntoElement) -> Following {
    Following { id: id.into(), timing, child: child.into_any_element() }
}

/// See [`following`].
#[derive(IntoElement)]
pub struct Following {
    id: ElementId,
    timing: Timing,
    child: AnyElement,
}

impl RenderOnce for Following {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let shown = window.use_keyed_state(self.id, cx, |_, _| Glide::<Pixels>::default());
        Follow { shown, timing: self.timing, child: self.child }
    }
}

struct Follow {
    shown: Entity<Glide<Pixels>>,
    timing: Timing,
    child: AnyElement,
}

impl Element for Follow {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        (self.child.request_layout(window, cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        (): &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        let (laid, timing) = (bounds.origin.x, self.timing);
        let shown = self.shown.update(cx, |shown, cx| shown.to(laid, timing, window, cx));
        window.with_element_offset(point(shown - laid, Pixels::ZERO), |window| self.child.prepaint(window, cx));
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        (): &mut (),
        (): &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        self.child.paint(window, cx);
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
    fn at_rest(value: T, timing: Timing, cx: &App) -> Self {
        Self { from: value.clone(), to: value, since: cx.background_executor().now(), timing, part: 0.0 }
    }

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
    let glide = window.use_keyed_state(id, cx, |_, _| Glide(None));
    glide.update(cx, |glide, cx| glide.to(target, timing, window, cx))
}

/// A CSS `transition` of a colour. GPUI Kit takes an `Hsla` channel by channel, the hue too, so red
/// on its way to blue passes through yellow, green and cyan; Chromium takes `rgb()`, hex and named
/// colours as they are written, channel by channel (`Srgb`), and passes through no third colour.
pub fn glide_colour(
    id: impl Into<ElementId>,
    target: impl Into<Rgba>,
    timing: Timing,
    window: &mut Window,
    cx: &mut App,
) -> Hsla {
    Hsla::from(glide(id, Srgb(target.into()), timing, window, cx).0)
}

/// A colour as Chromium mixes legacy colours: the sRGB channels as stored, premultiplied by their
/// alpha, so one that comes out of `transparent` keeps its own colour while it appears.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Srgb(Rgba);

impl Interpolate for Srgb {
    fn interpolate(&self, target: &Self, phase: f32) -> Self {
        let (from, to) = (self.0, target.0);
        let between = |from: f32, to: f32| from + (to - from) * phase;
        let alpha = between(from.a, to.a);
        let channel = |from_channel: f32, to_channel: f32| {
            let premultiplied = between(from_channel * from.a, to_channel * to.a);
            if alpha > 0.0 { premultiplied / alpha } else { 0.0 }
        };
        Self(Rgba { r: channel(from.r, to.r), g: channel(from.g, to.g), b: channel(from.b, to.b), a: alpha })
    }
}

#[cfg(test)]
mod tests {
    use gpui_kit::{
        Context, Entity, IntoElement, ParentElement, Render, Styled, TestAppContext, VisualTestContext, Window, div,
        px, red,
    };

    use gpui_kit::Rgba;
    use gpui_kit::base::Interpolate;

    use super::{CLEAR, Curve, Passage, Place, Srgb, Timing, glide, ms};

    #[test]
    fn the_curves_are_those_of_the_web_view() {
        for curve in [Curve::Out, Curve::Spring, Curve::Arrive, Curve::Leave, Curve::Colour] {
            assert_eq!((curve.at(0.0), curve.at(1.0)), (0.0, 1.0), "{curve:?}");
        }
        assert!(Curve::Spring.at(0.5) > 1.03);
        assert!(Curve::Out.at(0.25) > 0.7);
        assert!(Curve::Leave.at(0.5) < 0.4);
    }

    #[test]
    fn a_colour_goes_straight_to_the_next_as_in_the_web_view() {
        let (red, blue) = (Rgba { r: 1.0, g: 0.0, b: 0.0, a: 1.0 }, Rgba { r: 0.0, g: 0.0, b: 1.0, a: 1.0 });
        let half = Srgb(red).interpolate(&Srgb(blue), 0.5).0;
        assert_eq!((half.r, half.g, half.b, half.a), (0.5, 0.0, 0.5, 1.0), "not magenta");
        let clear = Rgba { a: 0.0, ..blue };
        let red = Srgb(Rgba { r: 0.0, g: 0.0, b: 0.0, a: 0.0 }).interpolate(&Srgb(red), 0.25).0;
        assert_eq!((red.r, red.g, red.b, red.a), (1.0, 0.0, 0.0, 0.25), "out of transparent, no darker");
        assert_eq!(Srgb(clear).interpolate(&Srgb(clear), 0.5).0.a, 0.0);
    }

    /// A box that goes right, and a place where others come and go.
    struct Stand {
        to: f32,
        shown: f32,
        layer: Option<&'static str>,
        place: Place,
        /// How much of what was there before is still seen.
        gone: Option<f32>,
    }

    impl Render for Stand {
        fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            self.shown = glide("way", self.to, Timing::new(ms(100), Curve::Linear), window, cx);
            let layer = self.layer.map(|name| (name.into(), div().size(px(20.0)).bg(red()).into_any_element()));
            let (comes, goes) = (Timing::new(ms(100), Curve::Linear), Timing::new(ms(50), Curve::Linear));
            let passage = Passage { from: CLEAR, comes, to: CLEAR, goes };
            let place = self.place.view(layer, passage, window, cx);
            self.gone = place.picture.as_ref().map(|(_, effect)| effect.opacity);
            div().size_full().child(place)
        }
    }

    fn open(cx: &mut TestAppContext) -> (Entity<Stand>, &mut VisualTestContext) {
        let place = Place::new(Some("a".into()));
        cx.add_window_view(|_, _| Stand { to: 0.0, shown: 0.0, layer: Some("a"), place, gone: None })
    }

    /// The same view a while later: where the box is, how far what is here now has come, and how
    /// much of what was before is still seen.
    fn pass(stand: &Entity<Stand>, time: u64, cx: &mut VisualTestContext) -> (f32, f32, Option<f32>) {
        cx.executor().advance_clock(ms(time));
        stand.update(cx, |_, cx| cx.notify());
        cx.run_until_parked();
        let round = |value: f32| (value * 100.0).round() / 100.0;
        stand.read_with(cx, |stand, _| (round(stand.shown), round(stand.place.at.opacity), stand.gone.map(round)))
    }

    #[gpui_kit::test]
    fn a_value_turned_back_takes_as_long_as_it_went(cx: &mut TestAppContext) {
        let (stand, cx) = open(cx);
        stand.update(cx, |stand, _| stand.to = 10.0);
        assert_eq!(pass(&stand, 0, cx).0, 0.0);
        assert_eq!(pass(&stand, 40, cx).0, 4.0);
        stand.update(cx, |stand, _| stand.to = 0.0);
        assert_eq!(pass(&stand, 0, cx).0, 4.0);
        assert_eq!(pass(&stand, 20, cx).0, 2.0);
        assert_eq!(pass(&stand, 20, cx).0, 0.0);
    }

    #[gpui_kit::test]
    fn what_comes_drives_out_what_was_there(cx: &mut TestAppContext) {
        let (stand, cx) = open(cx);
        assert_eq!(pass(&stand, 0, cx), (0.0, 1.0, None), "what is there from the first does not come");
        stand.update(cx, |stand, _| stand.layer = Some("b"));
        assert_eq!(pass(&stand, 0, cx), (0.0, 0.0, Some(1.0)));
        assert_eq!(pass(&stand, 20, cx), (0.0, 0.2, Some(0.6)));
        assert_eq!(pass(&stand, 40, cx), (0.0, 0.6, None));
        stand.update(cx, |stand, _| stand.layer = None);
        assert_eq!(pass(&stand, 0, cx).2, Some(0.6), "it goes from where it was");
        assert_eq!(pass(&stand, 50, cx).2, None);
    }

    #[gpui_kit::test]
    fn nothing_moves_when_the_user_prefers_so(cx: &mut TestAppContext) {
        cx.update(|cx| cx.set_reduce_motion(true));
        let (stand, cx) = open(cx);
        stand.update(cx, |stand, _| (stand.to, stand.layer) = (10.0, Some("b")));
        assert_eq!(pass(&stand, 0, cx), (10.0, 1.0, None));
    }
}
