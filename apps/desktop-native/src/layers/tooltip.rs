//! `ui/Tooltip.tsx`: the one tooltip of the application. What has one carries a [`Tip`]; [`Tips`]
//! keeps the time and draws it over everything.
//!
//! Two speeds, by what the tooltip is for: an icon with no words of its own says what it does after
//! a short wait, and once one has shown its neighbours follow sooner; a hint on something that
//! already has words waits as long as the system's own tooltip would.

use std::time::{Duration, Instant};

use gpui_kit::*;

use super::shadow_float;
use crate::css::{css, css_line, tw};
use crate::motion::{CLEAR, Curve, Timing, appear, ms};
use crate::theme::Tokens;

const QUICK: Duration = Duration::from_millis(600);
const QUICK_WARM: Duration = Duration::from_millis(250);
const SLOW: Duration = Duration::from_millis(1200);
/// How long after a tooltip the next quick one still comes sooner.
const WARM_WINDOW: Duration = Duration::from_millis(500);
/// From the element to its tooltip, in CSS pixels.
const GAP: f32 = 8.0;
/// Closer than this to the window's top the tooltip goes under its element.
const HEADROOM: f32 = 56.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Phase {
    Waiting,
    Shown,
    /// A press or a key took it away: it stays away until the mouse or the focus goes elsewhere.
    Dismissed,
}

/// What the mouse or the keyboard's focus is on.
struct Target {
    id: ElementId,
    words: SharedString,
    bounds: Bounds<Pixels>,
    window: WindowId,
    phase: Phase,
}

/// The tooltip's timing, and the tooltip itself as a view over the window.
pub struct Tips {
    target: Option<Target>,
    /// The element the keyboard's focus is on.
    focused: Option<ElementId>,
    hidden_at: Option<Instant>,
    waiting: Option<Task<()>>,
    _keys: Subscription,
}

/// The application's one [`Tips`].
struct Layer(Entity<Tips>);

impl Global for Layer {}

impl Tips {
    /// The application's tooltip; every window draws it.
    pub fn of_app(cx: &mut App) -> Entity<Self> {
        if let Some(layer) = cx.try_global::<Layer>() {
            return layer.0.clone();
        }
        let tips = cx.new(|cx| {
            let tips = cx.weak_entity();
            let keys = cx.intercept_keystrokes(move |_, _, cx| {
                let _ = tips.update(cx, Self::dismiss);
            });
            Self { target: None, focused: None, hidden_at: None, waiting: None, _keys: keys }
        });
        cx.set_global(Layer(tips.clone()));
        tips
    }

    /// The words on screen, if any.
    pub fn shown(&self) -> Option<&SharedString> {
        self.target.as_ref().filter(|target| target.phase == Phase::Shown).map(|target| &target.words)
    }

    fn is_on(&self, id: &ElementId) -> bool {
        self.target.as_ref().is_some_and(|target| target.id == *id)
    }

    /// Waits for `target`'s turn; what was on screen goes.
    fn aim(&mut self, target: Target, wait: Duration, cx: &mut Context<Self>) {
        self.hide(cx);
        self.target = Some(target);
        self.waiting = Some(cx.spawn(async move |tips, cx| {
            cx.background_executor().timer(wait).await;
            let _ = tips.update(cx, |tips, cx| {
                if let Some(target) = &mut tips.target {
                    target.phase = Phase::Shown;
                    cx.notify();
                }
            });
        }));
    }

    fn over(&mut self, target: Target, is_quick: bool, cx: &mut Context<Self>) {
        let now = cx.background_executor().now();
        let is_warm =
            self.shown().is_some() || self.hidden_at.is_some_and(|hidden| now.duration_since(hidden) < WARM_WINDOW);
        let wait = match (is_quick, is_warm) {
            (true, true) => QUICK_WARM,
            (true, false) => QUICK,
            (false, _) => SLOW,
        };
        self.aim(target, wait, cx);
    }

    /// The mouse or the focus has gone from the element.
    fn hide(&mut self, cx: &mut Context<Self>) {
        if self.shown().is_some() {
            self.hidden_at = Some(cx.background_executor().now());
            cx.notify();
        }
        self.waiting = None;
        self.target = None;
    }

    /// A press, a key or a scroll: nothing shows until the mouse or the focus moves on.
    pub fn dismiss(&mut self, cx: &mut Context<Self>) {
        if self.shown().is_some() {
            self.hidden_at = Some(cx.background_executor().now());
            cx.notify();
        }
        self.waiting = None;
        if let Some(target) = &mut self.target {
            target.phase = Phase::Dismissed;
        }
    }
}

impl Render for Tips {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = cx.global::<Tokens>();
        let this_window = window.window_handle().window_id();
        let shown = self.target.as_ref().filter(|target| target.phase == Phase::Shown && target.window == this_window);
        let tooltip = shown.map(|target| {
            let is_below = target.bounds.top() < px(HEADROOM);
            let (anchor, y) = if is_below {
                (Anchor::TopCenter, target.bounds.bottom() + px(GAP))
            } else {
                (Anchor::BottomCenter, target.bounds.top() - px(GAP))
            };
            let words = div()
                .max_w(css(352.0))
                .rounded(css(8.0))
                .border(css(1.0))
                .border_color(t.glass_border)
                .bg(t.surface_3)
                .px(tw(2.5))
                .py(tw(1.5))
                .text_size(css(12.0))
                .line_height(css_line(16.0))
                .text_color(t.ink)
                .shadow(vec![shadow_float(t)])
                .child(target.words.clone());
            // Wholly inside the window; the view centres it by its element and lets the edge cut it.
            anchored()
                .anchor(anchor)
                .position(point(target.bounds.center().x, y))
                .snap_to_window_with_margin(px(GAP))
                .child(appear("tooltip", CLEAR, Timing::new(ms(140), Curve::Out), words))
        });
        let tips = cx.entity();
        // Hears the window before any element does: whatever takes the mouse, the tooltip goes.
        let watch = canvas(
            |_, _, _| (),
            move |_, _, window, _| {
                let dismiss = tips.clone();
                window.on_mouse_event(move |_: &MouseDownEvent, phase, _, cx| {
                    if phase.capture() {
                        dismiss.update(cx, Self::dismiss);
                    }
                });
                let dismiss = tips.clone();
                window.on_mouse_event(move |_: &ScrollEvent, phase, _, cx| {
                    if phase.capture() {
                        dismiss.update(cx, Self::dismiss);
                    }
                });
                // An element that is gone cannot say that the mouse has left it.
                window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
                    if !phase.capture() {
                        return;
                    }
                    let here = window.window_handle().window_id();
                    tips.update(cx, |tips, cx| {
                        if tips
                            .target
                            .as_ref()
                            .is_some_and(|on| on.window == here && !on.bounds.contains(&event.position))
                        {
                            tips.hide(cx);
                        }
                    });
                });
            },
        )
        .absolute();
        div().absolute().top_0().left_0().child(watch).children(tooltip)
    }
}

/// What an element's tooltip says and when it is worth showing. It goes into the element as a child.
#[derive(IntoElement)]
pub struct Tip {
    id: ElementId,
    words: SharedString,
    is_quick: bool,
    is_focused: bool,
    when_cut: bool,
}

impl Tip {
    /// On an icon, which has no words of its own. `id` is the element's.
    pub fn new(id: impl Into<ElementId>, words: impl Into<SharedString>) -> Self {
        Self { id: id.into(), words: words.into(), is_quick: true, is_focused: false, when_cut: false }
    }

    /// On something that has words already.
    pub fn slow(mut self) -> Self {
        self.is_quick = false;
        self
    }

    /// The whole of a text of one line: shown only while the text is cut off. It goes into the
    /// element that cuts it, whose font it is measured in.
    pub fn of_cut_text(id: impl Into<ElementId>, words: impl Into<SharedString>) -> Self {
        Self { when_cut: true, ..Self::new(id, words).slow() }
    }

    /// The element has the focus from the keyboard, which shows the tooltip too.
    pub fn focused(mut self, is_focused: bool) -> Self {
        self.is_focused = is_focused;
        self
    }
}

/// Whether the text is wider than its box in the font around it.
fn is_cut(words: &SharedString, bounds: Bounds<Pixels>, window: &Window) -> bool {
    let style = window.text_style();
    let size = style.font_size.to_pixels(window.rem_size());
    let line = words.replace(['\n', '\r'], " ");
    let run = style.to_run(line.len());
    window.text_system().shape_line(line.into(), size, &[run], None).width > bounds.size.width + px(1.0)
}

impl RenderOnce for Tip {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let tips = Tips::of_app(cx);
        let Self { id, words, is_quick, is_focused, when_cut } = self;
        canvas(
            |bounds, window, _| window.insert_hitbox(bounds, HitboxBehavior::Normal),
            move |bounds, hitbox, window, cx| {
                let this_window = window.window_handle().window_id();
                let is_cut = !when_cut || is_cut(&words, bounds, window);
                let target = move |id: &ElementId| Target {
                    id: id.clone(),
                    words: words.clone(),
                    bounds,
                    window: this_window,
                    phase: Phase::Waiting,
                };

                let had_focus = tips.read(cx).focused.as_ref() == Some(&id);
                if is_focused && !had_focus {
                    let target = target(&id);
                    tips.update(cx, |tips, cx| {
                        tips.focused = Some(target.id.clone());
                        tips.aim(target, QUICK_WARM, cx);
                    });
                } else if !is_focused && had_focus {
                    tips.update(cx, |tips, cx| {
                        tips.focused = None;
                        if tips.is_on(&id) {
                            tips.hide(cx);
                        }
                    });
                }

                window.on_mouse_event(move |_: &MouseMoveEvent, phase, window, cx| {
                    if !phase.bubble() {
                        return;
                    }
                    let (is_over, is_on) = (hitbox.is_hovered(window), tips.read(cx).is_on(&id));
                    if is_over && !is_on && is_cut {
                        let target = target(&id);
                        tips.update(cx, |tips, cx| tips.over(target, is_quick, cx));
                    } else if !is_over && is_on {
                        tips.update(cx, |tips, cx| tips.hide(cx));
                    }
                });
            },
        )
        .absolute()
        .top_0()
        .left_0()
        .size_full()
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    // Not all of `gpui_kit`: its own `test` would stand for the one inside `gpui_kit::test`.
    use gpui_kit::{
        Context, Entity, InteractiveElement, IntoElement, Modifiers, MouseButton, ParentElement, Render, Styled,
        TestAppContext, VisualTestContext, Window, div, point, px,
    };

    use super::{QUICK, QUICK_WARM, SLOW, Tip, Tips};
    use crate::theme::Tokens;

    /// Two icons side by side and a cut line under them.
    struct Page(Entity<Tips>);

    impl Render for Page {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let icon = |id: &'static str| div().id(id).size(px(40.0)).child(Tip::new(id, id));
            let line = |id: &'static str, words: &'static str| {
                div()
                    .h(px(20.0))
                    .w(px(80.0))
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .child(words)
                    .child(Tip::of_cut_text(id, words))
            };
            div()
                .size_full()
                .child(div().flex().child(icon("a")).child(icon("b")))
                .child(line("short", "no"))
                .child(line("long", "a line much longer than the eighty pixels it has"))
                .child(self.0.clone())
        }
    }

    fn stand(cx: &mut TestAppContext) -> (Entity<Tips>, &mut VisualTestContext) {
        cx.set_global(Tokens::dark());
        let tips = cx.update(Tips::of_app);
        let (_, cx) = cx.add_window_view(|_, _| Page(tips.clone()));
        (tips, cx)
    }

    fn at(cx: &mut VisualTestContext, x: f32, y: f32, wait: Duration) {
        cx.simulate_mouse_move(point(px(x), px(y)), None, Modifiers::default());
        cx.executor().advance_clock(wait);
        cx.run_until_parked();
    }

    fn shown(tips: &Entity<Tips>, cx: &mut VisualTestContext) -> Option<String> {
        tips.read_with(cx, |tips, _| tips.shown().map(ToString::to_string))
    }

    const MS: Duration = Duration::from_millis(1);

    #[gpui_kit::test]
    fn an_icon_speaks_after_a_wait_and_its_neighbour_sooner(cx: &mut TestAppContext) {
        let (tips, cx) = stand(cx);
        at(cx, 20.0, 20.0, QUICK - MS);
        assert_eq!(shown(&tips, cx), None);
        at(cx, 21.0, 20.0, MS);
        assert_eq!(shown(&tips, cx).as_deref(), Some("a"));
        at(cx, 60.0, 20.0, MS);
        assert_eq!(shown(&tips, cx), None);
        at(cx, 61.0, 20.0, QUICK_WARM);
        assert_eq!(shown(&tips, cx).as_deref(), Some("b"));
        at(cx, 300.0, 300.0, MS);
        assert_eq!(shown(&tips, cx), None);
    }

    #[gpui_kit::test]
    fn a_press_silences_it_until_the_mouse_comes_again(cx: &mut TestAppContext) {
        let (tips, cx) = stand(cx);
        at(cx, 20.0, 20.0, QUICK);
        cx.simulate_mouse_down(point(px(20.0), px(20.0)), MouseButton::Left, Modifiers::default());
        at(cx, 22.0, 20.0, SLOW);
        assert_eq!(shown(&tips, cx), None);
        at(cx, 300.0, 300.0, SLOW);
        at(cx, 20.0, 20.0, QUICK);
        assert_eq!(shown(&tips, cx).as_deref(), Some("a"));
    }

    #[gpui_kit::test]
    fn a_text_is_told_whole_only_when_it_is_cut(cx: &mut TestAppContext) {
        let (tips, cx) = stand(cx);
        at(cx, 10.0, 50.0, SLOW);
        assert_eq!(shown(&tips, cx), None);
        at(cx, 10.0, 70.0, SLOW);
        assert!(shown(&tips, cx).is_some_and(|words| words.starts_with("a line")));
    }
}
