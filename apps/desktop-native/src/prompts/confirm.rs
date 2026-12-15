//! `SensitiveActionConfirmPrompt.tsx`: a question before something is removed for good, and the
//! parts the other questions are made of.

use std::rc::Rc;

use gpui_kit::*;

use crate::css::tw;
use crate::layers::{Prompt, Prompts};
use crate::primitives::{Button, Variant, text};
use crate::theme::Tokens;

/// A question with one red button, which closes the dialog and does `act`.
pub fn prompt(
    title: impl Into<SharedString>,
    words: impl Into<SharedString>,
    label: impl Into<SharedString>,
    act: impl Fn(&mut Window, &mut App) + 'static,
) -> Prompt {
    let (title, words, label, act) = (title.into(), words.into(), label.into(), Rc::new(act));
    Prompt::new(move |_, cx| {
        let t = cx.global::<Tokens>();
        let act = act.clone();
        let button = red_button("confirm", label.clone()).icon("delete").on_click(move |_, window, cx| {
            Prompts::dismiss(window, cx);
            act(window, cx);
        });
        div()
            .child(self::title(title.clone(), t))
            .child(body(words.clone(), t))
            .child(buttons().mt(tw(8.0)).child(button))
    })
}

/// The heading of a question.
pub fn title(words: SharedString, t: &Tokens) -> Div {
    text(words, 20.0, 26.0, 600.0, t.ink).whitespace_normal().mt(tw(1.0)).mb(tw(8.0)).pr(tw(4.0))
}

pub fn body(words: SharedString, t: &Tokens) -> Div {
    text(words, 13.5, 18.0, 400.0, t.ink).whitespace_normal()
}

/// The row of what can be answered.
pub fn buttons() -> Div {
    div().flex().items_center().justify_end().gap(tw(2.0))
}

/// The button that removes something for good.
pub fn red_button(id: &'static str, label: impl Into<SharedString>) -> Button {
    Button::new(id).label(label).variant(Variant::Remove)
}
