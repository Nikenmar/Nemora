//! `other/viewTransition.ts`: when the view changes as a whole, a part named in both views travels
//! from where it was to where it is now, the old look fading into the new; what only the old view
//! had fades away over the new one, and what only the new one has comes in. As in CSS, the parts
//! are put above the rest while they travel, in the order they were painted in.

use std::time::Instant;

use gpui_kit::*;

use super::{Curve, LONG, Timing, is_still, share};

/// The cover of a hero header (`.hero-cover`), and the cover a click names to travel into one.
pub const HERO_COVER: &str = "hero-cover";

/// A part of the view a transition knows by its name; one name stands for one part in each view.
/// `id` keeps what was painted of it from one frame to the next.
pub fn landing(id: impl Into<ElementId>, name: &'static str, child: impl IntoElement) -> Landing {
    let timing = Timing::new(super::MEDIUM, super::Curve::Out);
    Landing { id: id.into(), name, comes: timing, goes: timing, child: child.into_any_element() }
}

/// See [`landing`].
#[derive(IntoElement)]
pub struct Landing {
    id: ElementId,
    name: &'static str,
    comes: Timing,
    goes: Timing,
    child: AnyElement,
}

impl Landing {
    /// How it comes in or travels there, and how it goes when the next view has no part of its name.
    pub fn timing(mut self, comes: Timing, goes: Timing) -> Self {
        (self.comes, self.goes) = (comes, goes);
        self
    }
}

/// The parts drawn last, and the transition under way.
#[derive(Default)]
struct Flights {
    drawn: Vec<Drawn>,
    flight: Option<Flight>,
}

impl Global for Flights {}

struct Drawn {
    name: &'static str,
    painted: Painted,
    goes: Timing,
}

struct Flight {
    since: Instant,
    /// The names that travel; all of them when none are given.
    names: Option<&'static [&'static str]>,
    /// What the old view showed, in the order it was painted.
    olds: Vec<(&'static str, Picture, Timing)>,
    /// The parts of the new view, in the order they are drawn.
    news: Vec<(&'static str, Painted, Timing)>,
    is_over: bool,
}

impl Flight {
    fn takes(&self, name: &str) -> bool {
        !self.is_over && self.names.is_none_or(|names| names.contains(&name))
    }
}

/// The cover a click was in, by what was painted of it (`nameForTransition`): the page the click
/// opens takes it into its hero header.
#[derive(Default)]
struct Named(Option<Painted>);

impl Global for Named {}

/// The cover of a tile or a row a click may be in; while the mouse is `near` it, it keeps what is
/// painted of it in `painted`. Only then: inside a group that moves, what is kept is drawn apart.
pub fn named_cover(painted: &Painted, is_near: bool, child: impl IntoElement) -> Group {
    let cover = group(child);
    if is_near { cover.keep(painted) } else { cover }
}

/// A click was in this cover: if it opens a page with a hero header, the cover travels into it.
pub fn name_cover(painted: &Painted, cx: &mut App) {
    cx.set_global(Named(Some(painted.clone())));
}

impl RenderOnce for Landing {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let painted = window.use_keyed_state(self.id, cx, |_, _| Painted::default()).read(cx).clone();
        let flights = cx.default_global::<Flights>();
        flights.drawn.retain(|drawn| drawn.name != self.name);
        flights.drawn.push(Drawn { name: self.name, painted: painted.clone(), goes: self.goes });
        let flight = flights.flight.as_mut().filter(|flight| flight.takes(self.name));
        let is_flying = flight.is_some();
        if let Some(flight) = flight {
            flight.news.retain(|(name, ..)| *name != self.name);
            flight.news.push((self.name, painted.clone(), self.comes));
        }
        // While it travels it is drawn where it is, unseen, and its picture is put above the rest.
        // Its view is drawn anew each frame of the way, so the frame after it lands shows it even
        // where GPUI keeps the view (third_party/gpui/NEMORA.md, F33).
        if is_flying {
            window.request_animation_frame();
        }
        let effect = if is_flying { GroupEffect { opacity: 0.0, ..GroupEffect::default() } } else { super::PLAIN };
        group(self.child).effect(effect).keep(&painted)
    }
}

/// The view changes as a whole now: what was drawn in the frame before travels or goes. Before the
/// new view is drawn.
pub fn depart(window: &Window, cx: &mut App) {
    let flights = cx.default_global::<Flights>();
    let olds: Vec<_> = flights
        .drawn
        .iter()
        .filter_map(|drawn| Some((drawn.name, window.picture_of(&drawn.painted)?, drawn.goes)))
        .collect();
    let since = cx.background_executor().now();
    let flight = Flight { since, names: None, olds, news: Vec::new(), is_over: false };
    let is_still = is_still(cx);
    cx.global_mut::<Flights>().flight = (!is_still && !flight.olds.is_empty()).then_some(flight);
}

/// Another page opens (`withViewTransition` of a page): the cover a click named, or else the hero
/// cover of the page before, travels into the new page's hero header; without one of them it goes
/// where it was, and a new hero cover comes in where it is. Before the new page is drawn.
pub fn turn_page(window: &Window, cx: &mut App) {
    let named = cx.try_global::<Named>().and_then(|named| named.0.clone());
    cx.set_global(Named(None));
    let since = cx.background_executor().now();
    let is_still = is_still(cx);
    let flights = cx.default_global::<Flights>();
    if is_still {
        flights.flight = None;
        return;
    }
    let hero = flights.drawn.iter().find(|drawn| drawn.name == HERO_COVER).map(|drawn| drawn.painted.clone());
    let old = named.and_then(|named| window.picture_of(&named)).or_else(|| window.picture_of(&hero?));
    let travels = Timing::new(LONG, Curve::Spring);
    let olds = old.map(|picture| (HERO_COVER, picture, travels)).into_iter().collect();
    let names = Some(&[HERO_COVER][..]);
    flights.flight = Some(Flight { since, names, olds, news: Vec::new(), is_over: false });
}

/// Where the parts travel, above everything they travel over: draw it over the view.
pub fn flights() -> impl IntoElement {
    canvas(|_, _, _| (), |_, (), window, cx| paint(window, cx)).absolute().top_0().left_0().size_full()
}

fn paint(window: &mut Window, cx: &mut App) {
    let Some(flight) = cx.try_global::<Flights>().and_then(|flights| flights.flight.as_ref()) else { return };
    if flight.is_over {
        return;
    }
    let since = flight.since;
    let mut is_moving = false;
    let mut go = |timing: Timing| {
        let share = share(since, timing, window, cx);
        is_moving |= share.is_some();
        share.unwrap_or(1.0)
    };
    // Each part with the share of its way: the old view's first, as they were painted.
    let mut parts: Vec<(Option<Picture>, Option<Painted>, f32)> = Vec::new();
    for (name, picture, goes) in &flight.olds {
        let new = flight.news.iter().find(|(new, ..)| new == name);
        let share = go(new.map_or(*goes, |(.., comes)| *comes));
        parts.push((Some(picture.clone()), new.map(|(_, painted, _)| painted.clone()), share));
    }
    for (name, painted, comes) in &flight.news {
        if !flight.olds.iter().any(|(old, ..)| old == name) {
            parts.push((None, Some(painted.clone()), go(*comes)));
        }
    }
    for (old, new, share) in parts {
        let new = new.and_then(|new| window.picture_painted(&new));
        let from = old.as_ref().or(new.as_ref()).map(Picture::bounds);
        let to = new.as_ref().or(old.as_ref()).map(Picture::bounds);
        let (Some(from), Some(to)) = (from, to) else { continue };
        let now = between(from, to, share);
        let pair = |window: &mut Window| {
            if let Some(old) = &old {
                window.paint_picture(old, placed(old.bounds(), now, 1.0 - share));
            }
            if let Some(new) = &new {
                window.paint_picture(new, placed(new.bounds(), now, share));
            }
        };
        // As in CSS, the light of both pictures is added, apart from what is under them: where
        // both cover the place, it stays covered all the way.
        let pair_apart = GroupEffect { isolated: true, ..super::PLAIN };
        window.paint_group(now, pair_apart, None, pair);
    }
    if !is_moving && let Some(flight) = cx.global_mut::<Flights>().flight.as_mut() {
        flight.is_over = true;
    }
}

fn between(from: Bounds<Pixels>, to: Bounds<Pixels>, share: f32) -> Bounds<Pixels> {
    let mix = |from: Pixels, to: Pixels| from + (to - from) * share;
    Bounds {
        origin: point(mix(from.origin.x, to.origin.x), mix(from.origin.y, to.origin.y)),
        size: size(mix(from.size.width, to.size.width), mix(from.size.height, to.size.height)),
    }
}

/// What puts a picture of `of` on `at`, as much of it seen as `opacity`. As in CSS it takes the
/// width of the place, keeps its own shape and hangs from the top.
fn placed(of: Bounds<Pixels>, at: Bounds<Pixels>, opacity: f32) -> GroupEffect {
    let scale = if of.size.width > Pixels::ZERO { at.size.width / of.size.width } else { 1.0 };
    GroupEffect {
        opacity,
        lighter: true,
        shift: at.origin - of.origin,
        scale: Point { x: scale, y: scale },
        origin: Point { x: 0.0, y: 0.0 },
        ..GroupEffect::default()
    }
}

#[cfg(test)]
mod tests {
    use gpui_kit::{Bounds, Pixels, point, px, size};

    use super::{between, placed};

    fn rect(x: f32, y: f32, width: f32, height: f32) -> Bounds<Pixels> {
        Bounds { origin: point(px(x), px(y)), size: size(px(width), px(height)) }
    }

    #[test]
    fn a_part_on_its_way_is_between_its_places() {
        let now = between(rect(0.0, 100.0, 48.0, 48.0), rect(200.0, 300.0, 448.0, 448.0), 0.25);
        assert_eq!(now, rect(50.0, 150.0, 148.0, 148.0));
    }

    #[test]
    fn a_picture_takes_the_width_of_its_place_and_hangs_from_the_top() {
        let effect = placed(rect(10.0, 20.0, 100.0, 50.0), rect(30.0, 40.0, 200.0, 60.0), 0.5);
        assert_eq!((effect.shift, effect.scale), (point(px(20.0), px(20.0)), point(2.0, 2.0)));
        assert_eq!((effect.origin, effect.opacity, effect.lighter), (point(0.0, 0.0), 0.5, true));
    }
}
