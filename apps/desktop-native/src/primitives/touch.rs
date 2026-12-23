//! What the mouse does with an element moves it: a button sinks under it, a cover rises, a heart
//! that becomes liked pops.

use std::time::Instant;

use gpui_kit::*;

use crate::css::css;
use crate::motion::{Curve, LONG, SHORT, TOUCH, Timing, glide, ms, share};
use crate::theme::Tokens;

/// Where the mouse is with an element.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Touch {
    pub is_over: bool,
    pub is_pressed: bool,
}

/// The mouse and the element with this id, which takes it with [`Touched::touched`]. Call while
/// rendering it.
pub fn touch(id: &ElementId, window: &mut Window, cx: &mut App) -> Entity<Touch> {
    window.use_keyed_state((id.clone(), "touch"), cx, |_, _| Touch::default())
}

pub trait Touched {
    fn touched(self, touch: &Entity<Touch>) -> Self;

    /// Only whether the mouse is over it: for one of many, which looks the same when it is pressed.
    fn hovered(self, touch: &Entity<Touch>) -> Self;
}

impl Touched for Stateful<Div> {
    fn touched(self, touch: &Entity<Touch>) -> Self {
        let set = |is_pressed: bool| {
            let touch = touch.clone();
            move |cx: &mut App| {
                if touch.read(cx).is_pressed != is_pressed {
                    touch.update(cx, |touch, cx| {
                        touch.is_pressed = is_pressed;
                        cx.notify();
                    });
                }
            }
        };
        let (down, up, up_out) = (set(true), set(false), set(false));
        self.hovered(touch)
            .on_mouse_down(MouseButton::Left, move |_, _, cx| down(cx))
            .on_mouse_up(MouseButton::Left, move |_, _, cx| up(cx))
            .on_mouse_up_out(MouseButton::Left, move |_, _, cx| up_out(cx))
    }

    fn hovered(self, touch: &Entity<Touch>) -> Self {
        let touch = touch.clone();
        self.on_hover(move |is_over, _, cx| {
            touch.update(cx, |touch, cx| {
                touch.is_over = *is_over;
                cx.notify();
            });
        })
    }
}

/// How large an element is under the mouse: `over` while it is there, `pressed` with its button down.
pub fn sunk(
    id: &ElementId,
    touch: Touch,
    (over, pressed): (f32, f32),
    timing: Timing,
    window: &mut Window,
    cx: &mut App,
) -> f32 {
    let scale = match touch {
        Touch { is_pressed: true, .. } => pressed,
        Touch { is_over: true, .. } => over,
        _ => 1.0,
    };
    glide((id.clone(), "sunk"), scale, timing, window, cx)
}

/// The cover of a card: 3 px higher with a deeper shadow while the mouse is on the card, a little
/// smaller while it is pressed. A round one keeps the shadow it has.
pub fn lifted(
    id: &ElementId,
    touch: Touch,
    is_round: bool,
    cover: Div,
    window: &mut Window,
    cx: &mut App,
) -> impl IntoElement + use<> {
    let up = if touch.is_over || touch.is_pressed { 1.0 } else { 0.0 };
    let up = glide((id.clone(), "lifted"), up, Timing::new(SHORT, Curve::Out), window, cx);
    let timing = Timing::new(TOUCH, Curve::Out);
    let scale = sunk(id, touch, (1.0, 0.98), timing, window, cx);
    let shade = Rgba { a: 0.35 * up, ..cx.global::<Tokens>().shade };
    let shadow = BoxShadow::new(px(0.0), css(14.0), shade.into()).blur_radius(css(28.0) / 2.0);
    let cover = if up > 0.0 && !is_round { cover.shadow(vec![shadow]) } else { cover };
    group(cover).shift(point(px(0.0), css(-3.0 * up))).scale(scale)
}

/// A picture comes closer in its frame while the mouse is on its card.
pub fn closer(id: &ElementId, touch: Touch, picture: impl IntoElement, window: &mut Window, cx: &mut App) -> Group {
    let scale = if touch.is_over { 1.03 } else { 1.0 };
    group(picture).scale(glide((id.clone(), "closer"), scale, Timing::new(ms(300), Curve::Out), window, cx))
}

/// A button that lies over a card and is seen while the mouse is on the card.
pub struct Over {
    pub is_shown: bool,
    /// How far below its place it comes from, in CSS pixels.
    pub from: f32,
    /// How large it is with the mouse on itself.
    pub scale: f32,
    pub timing: Timing,
}

impl Over {
    /// The round button of a cover.
    pub fn cover(is_shown: bool) -> Self {
        Self { is_shown, from: 4.0, scale: 1.05, timing: Timing::new(ms(200), Curve::Out) }
    }

    /// Whether there is a button to draw with this id. How far it has come is kept either way, so a
    /// page of many cards calls this for each of them and makes the buttons of the few that show one.
    pub fn is_seen(&self, id: &ElementId, window: &mut Window, cx: &mut App) -> bool {
        let shown = if self.is_shown { 1.0 } else { 0.0 };
        glide((id.clone(), "shown"), shown, self.timing, window, cx) > 0.0 || self.is_shown
    }

    /// `id` is the one its state is kept under.
    pub fn draw(self, id: ElementId, button: Stateful<Div>, window: &mut Window, cx: &mut App) -> Group {
        let touch = touch(&id, window, cx);
        let scale = if touch.read(cx).is_over { self.scale } else { 1.0 };
        let scale = glide((id.clone(), "grown"), scale, self.timing, window, cx);
        let shown = if self.is_shown { 1.0 } else { 0.0 };
        let shown = glide((id, "shown"), shown, self.timing, window, cx);
        let button = button.touched(&touch);
        if shown <= 0.0 {
            // Most buttons of a page are so: this costs no picture of their own.
            return group(button.opacity(0.0));
        }
        group(button).opacity(shown).shift(point(px(0.0), css(self.from * (1.0 - shown)))).scale(scale)
    }
}

struct Heart {
    is_liked: bool,
    /// When it became so.
    since: Option<Instant>,
}

/// How a heart looks that has just been liked.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pop {
    pub scale: f32,
    /// The ring that goes out from its button: how far, and how much of its colour is left.
    pub ring: Option<(Pixels, f32)>,
}

/// The heart with this id on its way, from the moment it becomes liked. One that is so when it is
/// first drawn does nothing.
pub fn popped(id: impl Into<ElementId>, is_liked: bool, window: &mut Window, cx: &mut App) -> Pop {
    let heart = window.use_keyed_state(id, cx, |_, _| Heart { is_liked, since: None });
    let since = heart.update(cx, |heart, cx| {
        if heart.is_liked != is_liked {
            heart.since = is_liked.then(|| cx.background_executor().now());
            heart.is_liked = is_liked;
        }
        heart.since
    });
    let come = |timing| since.and_then(|since| share(since, timing, window, cx));
    // `likePop`: each part of its way has the curve of its own.
    let scale = come(Timing::new(LONG, Curve::Linear)).map_or(1.0, |share| match share {
        share if share < 0.35 => 1.0 + 0.32 * Curve::Spring.at(share / 0.35),
        share => 1.32 - 0.32 * Curve::Spring.at((share - 0.35) / 0.65),
    });
    let ring = come(Timing::new(ms(520), Curve::Out)).map(|share| (css(12.0 * share), 0.55 * (1.0 - share)));
    Pop { scale, ring }
}

impl Pop {
    /// The ring round the button it goes out from: the spread of a shadow of a round box, which keeps
    /// its round shape as it grows.
    pub fn ring(self, cx: &App) -> Option<Div> {
        let (wide, left) = self.ring.filter(|(wide, _)| *wide > px(0.0))?;
        let echo = Rgba { a: left, ..cx.global::<Tokens>().echo };
        let ring = div().absolute().top(-wide).bottom(-wide).left(-wide).right(-wide).rounded_full();
        Some(ring.border(wide).border_color(echo))
    }
}
