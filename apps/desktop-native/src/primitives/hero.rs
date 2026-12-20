//! `ui/HeroHeader.tsx`: the head of an album, playlist, genre or artist page. The cover blurred
//! behind, the cover itself, the kind of page, the title, a line under it and a row of facts.

use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;

use super::{Headline, text};
use crate::css::{css, tw};
use std::cell::Cell;
use std::rc::Rc;

use crate::motion::{self, Curve, HERO_COVER, LONG, Spot, Timing, landing};
use crate::shell::Size;
use crate::theme::Tokens;

type OnMenu = Box<dyn Fn(Point<Pixels>, &mut Window, &mut App)>;

/// Words in the row of facts, or something made of them.
enum Fact {
    Words(SharedString),
    Made(AnyElement),
}

#[derive(IntoElement)]
pub struct Hero {
    cover: AnyElement,
    backdrop: AnyElement,
    kind: SharedString,
    title: SharedString,
    subtitle: Option<AnyElement>,
    facts: Vec<Fact>,
    is_round: bool,
    /// The backdrop is a picture of its own to be seen, not the cover blurred.
    is_banner: bool,
    actions: Vec<AnyElement>,
    on_menu: Option<OnMenu>,
    /// What scrolls it.
    scroll: Option<ScrollHandle>,
}

impl Hero {
    /// `cover` and `backdrop` fill what they are put in.
    pub fn new(
        kind: impl Into<SharedString>,
        title: impl Into<SharedString>,
        cover: impl IntoElement,
        backdrop: impl IntoElement,
    ) -> Self {
        Self {
            cover: cover.into_any_element(),
            backdrop: backdrop.into_any_element(),
            kind: kind.into(),
            title: title.into(),
            subtitle: None,
            facts: Vec::new(),
            is_round: false,
            is_banner: false,
            actions: Vec::new(),
            on_menu: None,
            scroll: None,
        }
    }

    /// What scrolls it: as it goes out of the top, it fades to .15 and its cover drifts down 28 % of
    /// itself, shrinking to .9 (A16).
    pub fn scrolled_by(mut self, scroll: &ScrollHandle) -> Self {
        self.scroll = Some(scroll.clone());
        self
    }

    pub fn subtitle(mut self, subtitle: impl IntoElement) -> Self {
        self.subtitle = Some(subtitle.into_any_element());
        self
    }

    pub fn fact(mut self, fact: impl Into<SharedString>) -> Self {
        self.facts.push(Fact::Words(fact.into()));
        self
    }

    /// A fact that does something; it looks as it is made.
    pub fn fact_of(mut self, fact: impl IntoElement) -> Self {
        self.facts.push(Fact::Made(fact.into_any_element()));
        self
    }

    /// Artists are round.
    pub fn round(mut self) -> Self {
        self.is_round = true;
        self
    }

    /// The backdrop is a wide picture to be seen as it is, an artist's header on Spotify: it is shaded
    /// only as much as the words over it need.
    pub fn banner(mut self) -> Self {
        self.is_banner = true;
        self
    }

    /// Called with the place of a right click on the cover.
    pub fn on_menu(mut self, handler: impl Fn(Point<Pixels>, &mut Window, &mut App) + 'static) -> Self {
        self.on_menu = Some(Box::new(handler));
        self
    }

    pub fn action(mut self, action: impl IntoElement) -> Self {
        self.actions.push(action.into_any_element());
        self
    }
}

/// `rounded-panel` and `rounded-cover-lg`.
const RADIUS: f32 = 12.0;

impl RenderOnce for Hero {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let t = cx.global::<Tokens>().clone();
        let is_narrow = Size::of(window).is_narrow();
        let (side, gap) = if is_narrow { (tw(40.0), tw(5.0)) } else { (css(208.0), tw(7.0)) };
        let fade = |a: f32| Rgba { a: t.surface_1.a * a, ..t.surface_1 }.into();
        let stops = match self.is_banner {
            true => css_color_stops(&[(fade(0.9), None), (fade(0.3), None), (fade(0.0), None)]),
            false => css_color_stops(&[(fade(1.0), None), (fade(0.6), None), (fade(0.0), None)]),
        };
        // A banner fades out only at its foot, under the shade that is darkest there.
        let faded = if self.is_banner { 0.15 } else { 0.5 };
        // Its words stand on a shade of their own, as a picture is bright anywhere, and are darker than
        // elsewhere, in a light theme, or lighter.
        let beside = self.is_banner.then(|| {
            let stops = [(fade(0.88), None), (fade(0.84), Some(0.5)), (fade(0.55), Some(0.74)), (fade(0.0), None)];
            let shade = css_linear_gradient(90.0, &css_color_stops(&stops));
            div().absolute().top_0().bottom_0().left_0().w(css(960.0)).max_w_full().bg(shade)
        });
        let quiet = if self.is_banner { Rgba { a: t.ink.a * 0.8, ..t.ink } } else { t.ink_dim };
        let shadow = BoxShadow::new(px(0.0), css(18.0), Rgba { a: 0.4, ..t.shade }.into()).blur_radius(css(44.0) / 2.0);
        let corner = if self.is_round { side / 2.0 } else { css(RADIUS) };
        let facts = self.facts.into_iter().map(|fact| match fact {
            Fact::Words(words) => text(words, 12.0, 16.0, 400.0, quiet).into_any_element(),
            Fact::Made(made) => made,
        });
        // Where it was laid out last, in what scrolls it.
        let place = window.use_keyed_state("hero-place", cx, |_, _| Rc::new(Cell::new(None::<Spot>))).read(cx).clone();
        let gone = self.scroll.as_ref().map_or(0.0, |scroll| motion::gone(scroll, place.get(), cx));
        let cover = div()
            .flex_none()
            .size(side)
            .rounded(corner)
            .bg(t.surface_2)
            .shadow(vec![shadow])
            .debug_selector(|| "hero-cover".to_owned())
            .when_some(self.on_menu, |cover, handler| {
                cover.on_mouse_down(MouseButton::Right, move |event, window, cx| {
                    cx.stop_propagation();
                    handler(event.position, window, cx);
                })
            })
            .child(div().size_full().rounded(corner).overflow_hidden().child(self.cover));
        // The cover a click named travels here from its tile (`.hero-cover`).
        let travels = Timing::new(LONG, Curve::Spring);
        let words = div()
            .flex_1()
            .min_w_0()
            .child(text(self.kind, 12.0, 16.0, 400.0, quiet))
            .child(div().mt(tw(1.0)).child(Headline::new(self.title, 34.0, 38.0)))
            .children(self.subtitle.map(|subtitle| div().mt(tw(2.0)).child(subtitle)))
            .child(div().mt(tw(2.0)).flex().flex_wrap().items_center().gap_x(tw(4.0)).gap_y(tw(1.0)).children(facts))
            .when(!self.actions.is_empty(), |d| {
                d.child(div().mt(tw(4.0)).flex().flex_wrap().items_center().gap(tw(2.0)).children(self.actions))
            });
        let hero = div()
            .relative()
            .flex_1()
            .min_w_0()
            .mb(tw(6.0))
            .mr(tw(4.0))
            .rounded(css(RADIUS))
            .overflow_hidden()
            .bg(t.surface_1)
            // Its `opacity-45` is never seen in 3.0.5: the picture's fade-in ends at full and stays. It
            // fades out over its lower half, under the shade that covers it there anyway: else its
            // light comes through at the edge of the rounded corners below, a bright rim, as in 3.0.5.
            .child(div().absolute().inset_0().child(edge_fade(0.0, faded, div().size_full().child(self.backdrop))))
            .child(div().absolute().inset_0().bg(css_linear_gradient(0.0, &stops)))
            .children(beside)
            .child(
                div()
                    .relative()
                    .flex()
                    .items_center()
                    .gap(gap)
                    .p(tw(6.0))
                    .child(landing(HERO_COVER, HERO_COVER, drifting(cover, side, gone)).timing(travels, travels))
                    .child(words),
            )
            .when_some(self.scroll, |hero, scroll| {
                let measure =
                    move |bounds, _: &mut Window, _: &mut App| place.set(Some(motion::place_in(&scroll, bounds)));
                hero.child(canvas(measure, |_, _, _, _| {}).absolute().inset_0())
            });
        group(hero).opacity(1.0 - 0.85 * gone)
    }
}

/// The cover `gone` of the way out: down 28 % of itself and to .9 of its size, from its middle.
fn drifting(cover: Div, side: Pixels, gone: f32) -> Group {
    group(cover).shift(point(Pixels::ZERO, side * 0.28 * gone)).scale(1.0 - 0.1 * gone).origin(0.5, 0.5)
}
