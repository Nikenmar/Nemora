//! `ui/HeroHeader.tsx`: the head of an album, playlist, genre or artist page. The cover blurred
//! behind, the cover itself, the kind of page, the title, a line under it and a row of facts.

use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;

use super::balanced::balanced;
use super::{text, tracked};
use crate::css::{css, css_line, tw};
use crate::shell::Size;
use crate::theme::Tokens;

type OnMenu = Box<dyn Fn(Point<Pixels>, &mut Window, &mut App)>;

#[derive(IntoElement)]
pub struct Hero {
    cover: AnyElement,
    backdrop: AnyElement,
    kind: SharedString,
    title: SharedString,
    subtitle: Option<AnyElement>,
    facts: Vec<SharedString>,
    is_round: bool,
    actions: Vec<AnyElement>,
    on_menu: Option<OnMenu>,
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
            actions: Vec::new(),
            on_menu: None,
        }
    }

    pub fn subtitle(mut self, subtitle: impl IntoElement) -> Self {
        self.subtitle = Some(subtitle.into_any_element());
        self
    }

    pub fn fact(mut self, fact: impl Into<SharedString>) -> Self {
        self.facts.push(fact.into());
        self
    }

    /// Artists are round.
    pub fn round(mut self) -> Self {
        self.is_round = true;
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
        let stops = css_color_stops(&[(fade(1.0), None), (fade(0.6), None), (fade(0.0), None)]);
        let shadow = BoxShadow::new(px(0.0), css(18.0), Rgba { a: 0.4, ..t.shade }.into()).blur_radius(css(44.0) / 2.0);
        let corner = if self.is_round { side / 2.0 } else { css(RADIUS) };
        let facts = self.facts.into_iter().map(|fact| text(fact, 12.0, 16.0, 400.0, t.ink_dim));
        let words = div()
            .flex_1()
            .min_w_0()
            .child(text(self.kind, 12.0, 16.0, 400.0, t.ink_dim))
            .child(div().mt(tw(1.0)).child(Headline(self.title)))
            .children(self.subtitle.map(|subtitle| div().mt(tw(2.0)).child(subtitle)))
            .child(div().mt(tw(2.0)).flex().flex_wrap().items_center().gap_x(tw(4.0)).gap_y(tw(1.0)).children(facts))
            .when(!self.actions.is_empty(), |d| {
                d.child(div().mt(tw(4.0)).flex().flex_wrap().items_center().gap(tw(2.0)).children(self.actions))
            });
        div()
            .relative()
            .flex_1()
            .min_w_0()
            .mb(tw(6.0))
            .mr(tw(4.0))
            .rounded(css(RADIUS))
            .overflow_hidden()
            .bg(t.surface_1)
            // Its `opacity-45` is never seen in 3.0.5: the picture's fade-in ends at full and stays.
            .child(div().absolute().inset_0().child(self.backdrop))
            .child(div().absolute().inset_0().bg(css_linear_gradient(0.0, &stops)))
            .child(
                div()
                    .relative()
                    .flex()
                    .items_center()
                    .gap(gap)
                    .p(tw(6.0))
                    .child(
                        div()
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
                            .child(div().size_full().rounded(corner).overflow_hidden().child(self.cover)),
                    )
                    .child(words),
            )
    }
}

/// The title in as many lines as it needs, two at most, all about as long (`line-clamp-2`,
/// `text-wrap: balance`). It takes the whole width it is given.
struct Headline(SharedString);

const SIZE: f32 = 34.0;
const LINE: f32 = 38.0;
const TRACKING: f32 = -0.01;

impl Headline {
    fn lines(title: &SharedString, width: Pixels, window: &Window) -> Vec<SharedString> {
        let mut font = window.text_style().font();
        font.weight = FontWeight(600.0);
        font.features = FontFeatures(std::sync::Arc::new(vec![letter_spacing_feature(TRACKING)]));
        let mut lines = balanced(title, css(SIZE), &font, width, window).lines;
        if lines.len() > 2 {
            // What is cut is cut at the end of the second line.
            let rest = lines.split_off(1).join(" ");
            lines.push(rest.into());
        }
        lines
    }
}

impl Element for Headline {
    type RequestLayoutState = ();
    type PrepaintState = AnyElement;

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
        _: &mut App,
    ) -> (LayoutId, ()) {
        let mut style = Style::default();
        style.size.width = relative(1.0).into();
        let title = self.0.clone();
        let layout = window.request_measured_layout(style, move |known, available, window, _| {
            let width = known.width.unwrap_or(match available.width {
                AvailableSpace::Definite(width) => width,
                AvailableSpace::MinContent | AvailableSpace::MaxContent => return Size2::default(),
            });
            size(width, css_line(LINE) * Self::lines(&title, width, window).len() as f32)
        });
        (layout, ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        (): &mut (),
        window: &mut Window,
        cx: &mut App,
    ) -> AnyElement {
        let ink = cx.global::<Tokens>().ink;
        let lines = Self::lines(&self.0, bounds.size.width, window);
        let mut title = div()
            .w(bounds.size.width)
            .children(lines.into_iter().map(|line| tracked(text(line, SIZE, LINE, 600.0, ink), TRACKING).truncate()))
            .into_any_element();
        title.prepaint_as_root(bounds.origin, bounds.size.map(AvailableSpace::Definite), window, cx);
        title
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        (): &mut (),
        title: &mut AnyElement,
        window: &mut Window,
        cx: &mut App,
    ) {
        title.paint(window, cx);
    }
}

type Size2 = gpui_kit::Size<Pixels>;
