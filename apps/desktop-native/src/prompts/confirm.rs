//! `SensitiveActionConfirmPrompt.tsx`: a question before something is removed for good, and the
//! parts the other questions are made of.

use std::rc::Rc;

use gpui_kit::*;

use crate::css::{css, tw};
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
    question(title, words, (label, Some("delete")), 8.0, act)
}

/// The same with the button's icon, if it has one, and the space under the heading told.
pub fn question(
    title: impl Into<SharedString>,
    words: impl Into<SharedString>,
    (label, icon): (impl Into<SharedString>, Option<&'static str>),
    space: f32,
    act: impl Fn(&mut Window, &mut App) + 'static,
) -> Prompt {
    let (title, words, label, act) = (title.into(), words.into(), label.into(), Rc::new(act));
    Prompt::new(move |_, cx| {
        let t = cx.global::<Tokens>();
        let act = act.clone();
        let button = red_button("confirm", label.clone());
        let button = match icon {
            Some(icon) => button.icon(icon),
            None => button,
        };
        let button = button.on_click(move |_, window, cx| {
            Prompts::dismiss(window, cx);
            act(window, cx);
        });
        div()
            .child(self::title(title.clone(), t).mb(tw(space)))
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

/// A line of a list of what is to go, `ml-4 list-inside list-disc text-sm font-light`.
pub fn listed(words: impl Into<SharedString>, dot: Rgba, t: &Tokens) -> Div {
    div()
        .ml(tw(4.0))
        .flex()
        .child(div().flex_none().mt(css(7.5)).mr(css(14.0)).size(css(5.25)).rounded_full().bg(dot))
        .child(text(words, 14.0, 20.0, 300.0, t.ink).min_w_0().whitespace_normal())
}

/// The row of what can be answered. Every button of the view has `mr-4`, the last one too.
pub fn buttons() -> Div {
    div().flex().items_center().justify_end().gap(tw(4.0)).pr(tw(4.0))
}

/// The one answer of a dialog in larger words, `px-8 text-lg`.
pub fn large_button(id: &'static str, label: impl Into<SharedString>) -> Button {
    Button::new(id).label(label).variant(Variant::Primary).label_size(18.0).sides(32.0)
}

/// The button that removes something for good.
pub fn red_button(id: &'static str, label: impl Into<SharedString>) -> Button {
    Button::new(id).label(label).variant(Variant::Remove)
}
