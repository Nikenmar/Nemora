//! A range input as the view styles it (`styles.css`, "RANGE INPUTS"; `VolumeSlider.tsx`,
//! `SeekBarSlider.tsx`): a 4 px track whose played part is ink, and a thumb that shows under the
//! mouse or with the keyboard's focus.

use std::rc::Rc;

use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;

use super::focus::{focus, outline};
use crate::css::css;
use crate::layers::Tip;
use crate::motion::{Curve, Timing, glide, ms};
use crate::theme::Tokens;

/// The thumb's side, in CSS pixels. Its centre stays inside the track, so the mouse is read between
/// its halves, as Chromium reads it.
const THUMB: f32 = 12.0;
/// The same of a slider that stands (`.vertical`).
const UPRIGHT_THUMB: f32 = 14.0;
/// How wide the place is where one that stands hears the mouse.
const UPRIGHT_WIDTH: f32 = 40.0;

/// What a place on the slider, 0 to 1, is given to.
type Handler = Rc<dyn Fn(f32, &mut Window, &mut App)>;
type Reset = Rc<dyn Fn(&mut Window, &mut App)>;

/// The slider's own state from frame to frame.
#[derive(Default)]
struct Held {
    is_dragged: bool,
    is_hovered: bool,
    bounds: Bounds<Pixels>,
}

impl Held {
    /// The place under the mouse, 0 to 1, on a slider that lies or stands.
    fn place(&self, at: Point<Pixels>, is_upright: bool) -> f32 {
        let (passed, length, thumb) = match is_upright {
            true => (self.bounds.bottom() - at.y, self.bounds.size.height, css(UPRIGHT_THUMB)),
            false => (at.x - self.bounds.left(), self.bounds.size.width, css(THUMB)),
        };
        ((passed - thumb / 2.0) / (length - thumb).max(px(1.0))).clamp(0.0, 1.0)
    }
}

/// A controlled slider: it draws `value` and reports where the mouse and the keys put it.
#[derive(IntoElement)]
pub struct Slider {
    id: ElementId,
    value: f32,
    step: f32,
    coverage: &'static [f32],
    is_echo_on_hover: bool,
    ink: Option<Rgba>,
    rest: Option<Rgba>,
    thickness: Option<f32>,
    is_from_middle: bool,
    is_thumb_shown: bool,
    /// The length of one that stands.
    upright: Option<f32>,
    on_reset: Option<Reset>,
    on_input: Option<Handler>,
    on_commit: Option<Handler>,
    on_wheel: Option<Handler>,
    tip: Option<SharedString>,
}

impl Slider {
    /// `value`: the played part, 0 to 1.
    pub fn new(id: impl Into<ElementId>, value: f32) -> Self {
        Self {
            id: id.into(),
            value: value.clamp(0.0, 1.0),
            step: 0.01,
            coverage: &[1.0, 1.0, 1.0, 1.0],
            is_echo_on_hover: false,
            ink: None,
            rest: None,
            thickness: None,
            is_from_middle: false,
            is_thumb_shown: false,
            upright: None,
            on_reset: None,
            on_input: None,
            on_commit: None,
            on_wheel: None,
            tip: None,
        }
    }

    /// How far an arrow key moves it, of the whole.
    pub fn step(mut self, step: f32) -> Self {
        self.step = step;
        self
    }

    /// Chromium snaps the track to whole pixels, but the played part is a `::before` moved by
    /// `translate(-50%)`, so its edges are anti-aliased. GPUI snaps every quad, so the played part is
    /// drawn as rows of whole pixels at the coverage measured in the reference, from the track's top
    /// row down.
    pub fn coverage(mut self, rows: &'static [f32]) -> Self {
        self.coverage = rows;
        self
    }

    /// The played part turns echo under the mouse (`hover:before:bg-echo`, the seek bar).
    pub fn echo_on_hover(mut self) -> Self {
        self.is_echo_on_hover = true;
        self
    }

    /// The colour of the played part.
    pub fn ink(mut self, ink: Rgba) -> Self {
        self.ink = Some(ink);
        self
    }

    /// The colour of the rest of the track.
    pub fn rest(mut self, rest: Rgba) -> Self {
        self.rest = Some(rest);
        self
    }

    /// The played part is thicker than the track: its height in CSS pixels.
    pub fn thick(mut self, thickness: f32) -> Self {
        self.thickness = Some(thickness);
        self
    }

    /// The played part runs from the middle, which has a mark: less to the left, more to the right.
    pub fn from_middle(mut self) -> Self {
        self.is_from_middle = true;
        self
    }

    /// `thumb-visible`: the thumb shows without the mouse, a little smaller.
    pub fn always_with_thumb(mut self) -> Self {
        self.is_thumb_shown = true;
        self
    }

    /// It stands, this long, and grows upwards (`.vertical`, a range turned by a quarter).
    pub fn upright(mut self, length: f32) -> Self {
        self.upright = Some(length);
        self
    }

    /// A double click: the value as it was made.
    pub fn on_reset(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_reset = Some(Rc::new(handler));
        self
    }

    /// While the mouse is held: the place it is at.
    pub fn on_input(mut self, handler: impl Fn(f32, &mut Window, &mut App) + 'static) -> Self {
        self.on_input = Some(Rc::new(handler));
        self
    }

    /// The place it was let go at, or moved to with a key.
    pub fn on_commit(mut self, handler: impl Fn(f32, &mut Window, &mut App) + 'static) -> Self {
        self.on_commit = Some(Rc::new(handler));
        self
    }

    /// `title`: the words the tooltip shows over it. A slider has no words of its own, so the app's
    /// tooltip (`ui/Tooltip.tsx`) takes it for an icon and shows it after the short wait.
    pub fn tip(mut self, words: impl Into<SharedString>) -> Self {
        self.tip = Some(words.into());
        self
    }

    /// A turn of the wheel: 1 up, -1 down.
    pub fn on_wheel(mut self, handler: impl Fn(f32, &mut Window, &mut App) + 'static) -> Self {
        self.on_wheel = Some(Rc::new(handler));
        self
    }
}

fn call(handler: &Option<Handler>, place: f32, window: &mut Window, cx: &mut App) {
    if let Some(handler) = handler {
        handler(place, window, cx);
    }
}

/// The track and the thumb of a slider that stands; the thumb a little to the left of the middle,
/// where the view's margin puts it once the range is turned.
fn standing(value: f32, length: f32, thumb: Option<(f32, f32)>, ink: Rgba, t: &Tokens) -> (Div, Option<Div>) {
    const TRACK: f32 = 4.0;
    const ASIDE: f32 = 1.5;
    let track = div()
        .absolute()
        .left(css((UPRIGHT_WIDTH - TRACK) / 2.0))
        .top_0()
        .bottom_0()
        .w(css(TRACK))
        .rounded_full()
        .bg(t.line)
        .child(div().absolute().left_0().bottom_0().w_full().h(relative(value)).rounded_full().bg(ink));
    let thumb = thumb.map(|(scale, opacity)| {
        let side = UPRIGHT_THUMB * scale;
        div()
            .absolute()
            .left(css((UPRIGHT_WIDTH - side) / 2.0 - ASIDE))
            .bottom(css(value * (length - UPRIGHT_THUMB) + (UPRIGHT_THUMB - side) / 2.0))
            .size(css(side))
            .rounded_full()
            .opacity(opacity)
            .bg(t.ink)
    });
    (track, thumb)
}

impl RenderOnce for Slider {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let t = cx.global::<Tokens>().clone();
        let focus = focus(&self.id, window, cx);
        let held = window.with_id(self.id.clone(), |window| window.use_keyed_state("held", cx, |_, _| Held::default()));
        let (is_dragged, is_hovered) = (held.read(cx).is_dragged, held.read(cx).is_hovered);
        let is_held = is_hovered || is_dragged || focus.visible;
        let is_upright = self.upright.is_some();
        // The thumb comes out of a smaller one and grows a little more while it is dragged.
        let (scale, is_seen) = match (is_dragged, is_held) {
            (true, _) => (1.15, true),
            (_, true) => (1.0, true),
            _ => (if self.is_thumb_shown { 0.85 } else { 0.6 }, self.is_thumb_shown),
        };
        let (came, seen) = (Timing::new(ms(140), Curve::Out), Timing::new(ms(140), Curve::Ease));
        let scale = glide((self.id.clone(), "thumb"), scale, came, window, cx);
        let opacity = glide((self.id.clone(), "thumb-seen"), if is_seen { 1.0 } else { 0.0 }, seen, window, cx);
        let thumb = css(THUMB * scale);
        let ring = focus.visible.then(|| outline(2.0, Some(0.0), 0.0, window, cx));
        let name = self.id.to_string();
        let tip = self.tip.map(|words| Tip::new(self.id.clone(), words));

        let (value, step) = (self.value, self.step);
        let (input, commit, wheel) = (self.on_input, self.on_commit, self.on_wheel);

        // The mouse is followed wherever it goes until the button is let go.
        let follow = {
            let (held, input, commit) = (held.clone(), input.clone(), commit.clone());
            canvas(
                {
                    let held = held.clone();
                    move |bounds, _, cx| held.update(cx, |held, _| held.bounds = bounds)
                },
                move |_, (), window, _| {
                    if !is_dragged {
                        return;
                    }
                    window.on_mouse_event({
                        let (held, input, commit) = (held.clone(), input.clone(), commit.clone());
                        move |event: &MouseMoveEvent, phase, window, cx| {
                            if phase != DispatchPhase::Capture {
                                return;
                            }
                            let place = held.read(cx).place(event.position, is_upright);
                            if event.dragging() {
                                call(&input, place, window, cx);
                            } else {
                                // Let go outside the window.
                                held.update(cx, |held, _| held.is_dragged = false);
                                call(&commit, place, window, cx);
                            }
                            window.refresh();
                        }
                    });
                    window.on_mouse_event(move |event: &MouseUpEvent, phase, window, cx| {
                        if phase == DispatchPhase::Capture && event.button == MouseButton::Left {
                            let place = held.update(cx, |held, _| {
                                held.is_dragged = false;
                                held.place(event.position, is_upright)
                            });
                            call(&commit, place, window, cx);
                            window.refresh();
                        }
                    });
                },
            )
            .absolute()
            .size_full()
        };

        let ink = if self.is_echo_on_hover && is_hovered { t.echo } else { self.ink.unwrap_or(t.ink) };
        let start = if self.is_from_middle { value.min(0.5) } else { 0.0 };
        let length = if self.is_from_middle { (value - 0.5).abs() } else { value };
        let middle = self
            .is_from_middle
            .then(|| div().absolute().left(relative(0.5)).top(css(-4.0)).w(css(1.0)).h(css(12.0)).bg(t.ink_dim));
        let played = div().absolute().left(relative(start)).w(relative(length)).rounded_full();
        let played = match self.thickness {
            Some(thickness) => played.top(css((4.0 - thickness) / 2.0)).h(css(thickness)).bg(ink),
            None => played.top_0().overflow_hidden().flex().flex_col().children(
                self.coverage
                    .iter()
                    .map(|&alpha| div().flex_none().w_full().h(px(1.0)).bg(Rgba { a: ink.a * alpha, ..ink })),
            ),
        };
        let track = div()
            .relative()
            .w_full()
            .h(css(4.0))
            .rounded_full()
            .bg(self.rest.unwrap_or(t.line))
            .child(played)
            .children(middle);
        // The thumb's left edge runs from 0 to the track's width less the thumb.
        let thumb = (opacity > 0.0).then(|| {
            div().absolute().inset_0().pr(css(THUMB)).flex().items_center().child(
                div().relative().w_full().h(css(THUMB)).child(
                    div()
                        .absolute()
                        .top((css(THUMB) - thumb) / 2.0)
                        .left(relative(value))
                        .ml((css(THUMB) - thumb) / 2.0)
                        .size(thumb)
                        .rounded_full()
                        .opacity(opacity)
                        .bg(t.ink),
                ),
            )
        });

        let (track, thumb) = match self.upright {
            Some(length) => standing(value, length, thumb.map(|_| (scale, opacity)), ink, &t),
            None => (track, thumb),
        };

        div()
            .id(self.id)
            .debug_selector(|| name)
            .relative()
            .map(|slider| match self.upright {
                Some(length) => slider.w(css(UPRIGHT_WIDTH)).h(css(length)).cursor(CursorStyle::ResizeUpDown),
                None => slider.w_full().h(css(24.0)).flex().items_center().cursor_pointer(),
            })
            .track_focus(&focus.handle)
            .on_hover({
                let held = held.clone();
                move |is_over, _, cx| {
                    held.update(cx, |held, cx| {
                        held.is_hovered = *is_over;
                        cx.notify();
                    });
                }
            })
            .on_mouse_down(MouseButton::Left, {
                let (held, input, reset) = (held.clone(), input.clone(), self.on_reset);
                move |event, window, cx| {
                    if let Some(reset) = reset.as_ref().filter(|_| event.click_count == 2) {
                        return reset(window, cx);
                    }
                    let place = held.update(cx, |held, _| {
                        held.is_dragged = true;
                        held.place(event.position, is_upright)
                    });
                    call(&input, place, window, cx);
                    window.refresh();
                }
            })
            .on_scroll(move |event, window, cx| {
                let turn = f32::from(event.delta.pixel_delta(window.line_height()).y);
                if turn != 0.0 && wheel.is_some() {
                    call(&wheel, turn.signum(), window, cx);
                    cx.stop_propagation();
                }
            })
            .on_key_down(move |event, window, cx| {
                if event.keystroke.modifiers.modified() {
                    return;
                }
                let place = match event.keystroke.key.as_str() {
                    "right" | "up" => value + step,
                    "left" | "down" => value - step,
                    "home" => 0.0,
                    "end" => 1.0,
                    _ => return,
                };
                call(&commit, place.clamp(0.0, 1.0), window, cx);
                cx.stop_propagation();
            })
            .child(follow)
            .child(track)
            .children(thumb)
            .children(ring)
            .children(tip)
    }
}
