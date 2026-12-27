//! `PromptMenu.tsx`: the app's one dialog. The page goes under the scrim; the dialog sits in the
//! middle, `min(56rem, 92vw)` wide and as tall as its content, at most 86% of the window.
//!
//! A dialog opened from a dialog leads back to it. The keyboard stays inside: Tab goes round the
//! dialog's own controls, Escape closes it, Alt with Left and Right walk the dialogs as Back and
//! Forward do.

use std::rc::Rc;

use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;

use super::{shadow_float, walk_within};
use crate::css::{css, tw};
use crate::motion::{self, CLEAR, Curve, PLAIN, Passage, Timing, ms, passing, scaled};
use crate::primitives::{Button, scrollbar};
use crate::theme::Tokens;
use crate::words::Words;

type Content = Rc<dyn Fn(&mut Window, &mut App) -> AnyElement>;
type TakeFocus = Rc<dyn Fn(&mut Window, &mut App)>;

/// A dialog's content, drawn anew with every frame. What changes in it lives in an entity of its
/// own, which the content then shows.
#[derive(Clone)]
pub struct Prompt {
    content: Content,
    take_focus: Option<TakeFocus>,
    /// The widest it gets, in CSS pixels.
    width: f32,
}

impl Prompt {
    pub fn new<E: IntoElement>(content: impl Fn(&mut Window, &mut App) -> E + 'static) -> Self {
        let content: Content = Rc::new(move |window, cx| content(window, cx).into_any_element());
        Self { content, take_focus: None, width: WIDTH }
    }

    /// The widest it gets, in CSS pixels.
    pub fn width(mut self, width: f32) -> Self {
        self.width = width;
        self
    }

    /// The room a dialog of the full width has for its content.
    pub fn room(window: &Window) -> Pixels {
        css(WIDTH).min(window.viewport_size().width * 0.92) - tw(7.0) * 2.0 - css(1.0) * 2.0
    }

    /// Gives the keyboard to a control of the content when the dialog appears.
    pub fn focusing(mut self, take_focus: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.take_focus = Some(Rc::new(take_focus));
        self
    }
}

/// The dialogs opened one from another, and the one on screen.
struct Open {
    prompts: Vec<Prompt>,
    at: usize,
    window: WindowId,
    /// What had the keyboard's focus before.
    before: Option<FocusHandle>,
}

/// The application's dialog, as a view over the window.
pub struct Prompts {
    open: Option<Open>,
    focus: FocusHandle,
    /// The close button's place in the Tab order, the first of the dialog.
    close: FocusHandle,
    scroll: ScrollHandle,
}

/// The application's one [`Prompts`].
struct Layer(Entity<Prompts>);

impl Global for Layer {}

/// `max-w-4xl`, unless a dialog asks for less.
const WIDTH: f32 = 896.0;
/// `rounded-dialog`.
const RADIUS: f32 = 14.0;

/// `dialogAppear` and `dialogDisappear`.
const MOTION: Passage = Passage {
    from: scaled(CLEAR, 0.97),
    comes: Timing::new(motion::SHORT, Curve::Out),
    to: scaled(CLEAR, 0.98),
    goes: Timing::new(motion::TOUCH, Curve::Ease),
};
/// The scrim is there at once.
const SCRIM_MOTION: Passage = Passage {
    from: PLAIN,
    comes: Timing::new(motion::TOUCH, Curve::Linear),
    to: CLEAR,
    goes: Timing::new(ms(150), Curve::Colour),
};

impl Prompts {
    /// The application's dialog; every window draws it.
    pub fn of_app(cx: &mut App) -> Entity<Self> {
        if let Some(layer) = cx.try_global::<Layer>() {
            return layer.0.clone();
        }
        let prompts = cx.new(|cx| Self {
            open: None,
            focus: cx.focus_handle(),
            close: cx.focus_handle().tab_stop(true),
            scroll: ScrollHandle::new(),
        });
        cx.set_global(Layer(prompts.clone()));
        prompts
    }

    /// Opens a dialog. Over an open one it takes its place, with the way back to it.
    pub fn show(prompt: Prompt, window: &mut Window, cx: &mut App) {
        Self::of_app(cx).update(cx, |prompts, cx| {
            match &mut prompts.open {
                Some(open) => {
                    open.prompts.truncate(open.at + 1);
                    open.prompts.push(prompt);
                    open.at += 1;
                }
                None => {
                    prompts.open = Some(Open {
                        prompts: vec![prompt],
                        at: 0,
                        window: window.window_handle().window_id(),
                        before: window.focused(cx),
                    });
                }
            }
            prompts.refresh(window, cx);
        });
    }

    /// Closes the application's dialog.
    pub fn dismiss(window: &mut Window, cx: &mut App) {
        Self::of_app(cx).update(cx, |prompts, cx| prompts.close(window, cx));
    }

    pub fn is_open(&self) -> bool {
        self.open.is_some()
    }

    /// The dialog goes; the keyboard is where it was before.
    pub fn close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(open) = self.open.take() else { return };
        match open.before {
            Some(before) => window.focus(&before, cx),
            None => window.blur(cx),
        }
        cx.notify();
    }

    /// What had the keyboard is gone, such as the button of a line it has taken away: the open dialog
    /// has it, so Escape still closes it.
    pub fn hold_keyboard(&self, window: &mut Window, cx: &mut App) {
        let here = window.window_handle().window_id();
        if self.open.as_ref().is_some_and(|open| open.window == here) {
            window.focus(&self.focus, cx);
        }
    }

    /// To the next control of the dialog, or the one before.
    pub fn walk(&self, is_back: bool, window: &mut Window, cx: &mut App) {
        walk_within(&self.focus, is_back, window, cx);
    }

    /// The dialog shown takes the keyboard: where it asks for it, or, as `showModal()` does, on its
    /// first control, the close button.
    fn refresh(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.scroll = ScrollHandle::new();
        match self.open.as_ref().and_then(|open| open.prompts[open.at].take_focus.clone()) {
            Some(take_focus) => {
                window.focus(&self.focus, cx);
                take_focus(window, cx);
            }
            None => window.focus(&self.close, cx),
        }
        cx.notify();
    }

    fn turn(&mut self, is_back: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(open) = &mut self.open else { return };
        let to = if is_back { open.at.checked_sub(1) } else { Some(open.at + 1) };
        if let Some(to) = to.filter(|to| *to < open.prompts.len()) {
            open.at = to;
            self.refresh(window, cx);
        }
    }

    fn on_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let modifiers = event.keystroke.modifiers;
        match event.keystroke.key.as_str() {
            "escape" => self.close(window, cx),
            "left" if modifiers.alt => self.turn(true, window, cx),
            "right" if modifiers.alt => self.turn(false, window, cx),
            _ => return,
        }
        cx.stop_propagation();
    }

    fn header(&self, open: &Open, cx: &mut Context<Self>) -> Div {
        let words = cx.global::<Words>().clone();
        let turn = |id: &'static str, name: &'static str, tip: &str, is_back: bool| {
            let turn = cx.listener(move |prompts, _: &ClickEvent, window, cx| prompts.turn(is_back, window, cx));
            Button::new(id).icon(name).tooltip(words.t(tip)).on_click(turn)
        };
        let back = (open.at > 0).then(|| turn("prompt-back", "arrow_back", "titleBar.goBack", true));
        let forward = (open.at + 1 < open.prompts.len())
            .then(|| turn("prompt-forward", "arrow_forward", "titleBar.goForward", false));
        let close = Button::new("prompt-close")
            .focus_handle(&self.close)
            .icon("close")
            .tooltip(words.t("titleBar.close"))
            .on_click(cx.listener(|prompts, _, window, cx| prompts.close(window, cx)));
        div()
            .flex_none()
            .w_full()
            .flex()
            .items_center()
            .justify_between()
            .px(tw(4.0))
            .pt(tw(3.0))
            .pb(tw(1.0))
            .child(div().flex().gap(tw(2.0)).children(back).children(forward))
            .child(close)
    }

    fn dialog(&self, open: &Open, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let t = cx.global::<Tokens>().clone();
        let viewport = window.viewport_size();
        let width = css(open.prompts[open.at].width).min(viewport.width * 0.92);
        let content = (open.prompts[open.at].content)(window, cx);
        // The scrollbar takes its width of a content that does not fit.
        let is_scrolled = self.scroll.max_offset().y >= scrollbar::LEAST;
        let content = div()
            .id("prompt-content")
            .min_h_0()
            .pl(tw(7.0))
            .pr(tw(7.0) + if is_scrolled { css(scrollbar::WIDTH) } else { px(0.0) })
            .pt(tw(1.0))
            // The inner block computes `padding-bottom: 32px` in the reference dump (its class says
            // `pb-2`).
            .pb(tw(8.0))
            .track_scroll(&self.scroll)
            .overflow_y_scroll()
            .child(content);
        // Chromium centres the dialog with `translate(-50%, -50%)`, a composited layer at a fractional
        // offset: its boxes snap inside it and its edges fall between pixels.
        snapping_layer(
            div()
                .id("prompt-menu")
                .debug_selector(|| "prompt-menu".into())
                .track_focus(&self.focus)
                .on_key_down(cx.listener(Self::on_key))
                .occlude()
                .flex()
                .flex_col()
                .w(width)
                .max_h(viewport.height * 0.86)
                .overflow_hidden()
                .rounded(css(RADIUS))
                .border(css(1.0))
                .border_color(t.glass_border)
                .bg(t.surface_1)
                .pb(tw(6.0))
                .text_color(t.ink)
                .shadow(vec![shadow_float(&t)])
                .child(self.header(open, cx))
                .child(div().relative().flex().flex_col().min_h_0().child(content).child(scrollbar::scrollbar(
                    "prompt-scrollbar",
                    &self.scroll,
                    cx,
                ))),
        )
    }
}

impl Render for Prompts {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let here = window.window_handle().window_id();
        let open = self.open.as_ref().filter(|open| open.window == here);
        let dialog = open.map(|open| ("dialog", self.dialog(open, window, cx)));
        let scrim = open.map(|_| ("scrim", div().size_full().bg(cx.global::<Tokens>().scrim)));
        let is_open = open.is_some();
        let place = div().absolute().top_0().left_0().size_full();
        place.child(div().absolute().size_full().child(passing("prompt-shade", scrim, SCRIM_MOTION))).child(
            div()
                .id("prompt-scrim")
                .absolute()
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                // The dialog keeps the mouse from the scrim, so only a click beside it arrives.
                .when(is_open, |scrim| {
                    scrim.occlude().on_click(cx.listener(|prompts, _, window, cx| prompts.close(window, cx)))
                })
                .child(passing("prompt", dialog, MOTION)),
        )
    }
}

#[cfg(test)]
mod tests {
    use gpui_kit::{
        Context, Entity, IntoElement, KeyUpEvent, Keystroke, OperatingSystem, ParentElement, Render, Styled,
        TestAppContext, VisualTestContext, Window, div,
    };

    use super::{Prompt, Prompts};
    use crate::primitives::Button;
    use crate::theme::Tokens;
    use crate::words::Words;

    /// A page with a button under the dialog.
    struct Stand(Entity<Prompts>);

    impl Render for Stand {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div().size_full().child(Button::new("page").label("Page")).child(self.0.clone())
        }
    }

    fn open(cx: &mut TestAppContext) -> (Entity<Prompts>, &mut VisualTestContext) {
        cx.set_global(Tokens::dark());
        cx.set_global(Words::saved(Some("en")));
        let prompts = cx.update(Prompts::of_app);
        let (_, cx) = cx.add_window_view(|_, _| Stand(prompts.clone()));
        (prompts, cx)
    }

    fn named(name: &'static str) -> Prompt {
        Prompt::new(move |_, _| Button::new(name).label(name))
    }

    #[gpui_kit::test]
    fn a_dialog_leads_back_to_the_one_it_was_opened_from(cx: &mut TestAppContext) {
        let (prompts, cx) = open(cx);
        for name in ["first", "second"] {
            cx.update(|window, cx| Prompts::show(named(name), window, cx));
            cx.run_until_parked();
        }
        let is_shown = |name: &'static str, cx: &mut VisualTestContext| cx.debug_bounds(name).is_some();
        assert!(is_shown("second", cx) && !is_shown("first", cx));
        cx.simulate_keystrokes("alt-left alt-left");
        assert!(is_shown("first", cx) && !is_shown("second", cx));
        cx.simulate_keystrokes("alt-right");
        assert!(is_shown("second", cx));
        cx.simulate_keystrokes("escape");
        assert!(!prompts.read_with(cx, |prompts, _| prompts.is_open()));
        cx.update(|window, cx| Prompts::show(named("third"), window, cx));
        cx.simulate_keystrokes("alt-left");
        assert!(is_shown("third", cx), "a closed dialog is not gone back to");
    }

    /// `showModal()` gives the keyboard to the dialog's first control, and the frame's buttons come
    /// before its content: the dialog opens on the close button, Tab goes on into the content and
    /// round to the close button again, Shift+Tab comes back to it.
    #[gpui_kit::test]
    fn the_keyboard_starts_on_the_close_button(cx: &mut TestAppContext) {
        let (prompts, cx) = open(cx);
        let on_close = |cx: &mut VisualTestContext| cx.update(|window, cx| prompts.read(cx).close.is_focused(window));
        let walk = |is_back: bool, cx: &mut VisualTestContext| {
            cx.update(|window, cx| prompts.update(cx, |prompts, cx| prompts.walk(is_back, window, cx)));
        };
        cx.update(|window, cx| Prompts::show(named("inside"), window, cx));
        cx.run_until_parked();
        assert!(on_close(cx), "the dialog opens on its close button");
        walk(false, cx);
        assert!(!on_close(cx), "Tab goes into the content");
        walk(true, cx);
        assert!(on_close(cx), "Shift+Tab comes back");
        walk(false, cx);
        walk(false, cx);
        assert!(on_close(cx), "round and round");
    }

    /// The close button the dialog opens on is pressed by Space and by Enter, as a `<button>` is.
    #[gpui_kit::test]
    fn space_and_enter_press_the_close_button(cx: &mut TestAppContext) {
        let (prompts, cx) = open(cx);
        for key in ["space", "enter"] {
            cx.update(|window, cx| Prompts::show(named("inside"), window, cx));
            cx.run_until_parked();
            cx.simulate_keystrokes(key);
            let keystroke = Keystroke::parse_with_os(key, OperatingSystem::Windows).unwrap();
            cx.simulate_event(KeyUpEvent { keystroke });
            cx.run_until_parked();
            assert!(!prompts.read_with(cx, |prompts, _| prompts.is_open()), "{key} closes the dialog");
        }
    }

    #[gpui_kit::test]
    fn the_keyboard_goes_round_the_dialog_only(cx: &mut TestAppContext) {
        let (prompts, cx) = open(cx);
        cx.update(|window, cx| Prompts::show(named("inside"), window, cx));
        cx.run_until_parked();
        let mut step = |is_back: bool| {
            cx.update(|window, cx| {
                prompts.update(cx, |prompts, cx| {
                    prompts.walk(is_back, window, cx);
                    assert!(prompts.focus.contains_focused(window, cx));
                });
                window.focused(cx)
            })
        };
        let (close, inside) = (step(false), step(false));
        assert_ne!(close, inside);
        assert_eq!(step(false), close);
        assert_eq!(step(true), inside);
    }
}
