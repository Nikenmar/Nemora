//! `ResetTagsToDefaultPrompt.tsx`: what is lost when the tag editor goes back to the file.

use std::rc::Rc;

use gpui_kit::*;

use super::confirm;
use crate::css::tw;
use crate::layers::{Prompt, Prompts};
use crate::primitives::{Button, Variant, text};
use crate::theme::Tokens;
use crate::words::Words;

/// `changed`: the keys of the words for what was changed.
pub fn prompt(changed: Vec<&'static str>, reset: impl Fn(&mut App) + 'static) -> Prompt {
    let reset = Rc::new(reset);
    Prompt::new(move |_, cx| {
        let (t, words) = (cx.global::<Tokens>(), cx.global::<Words>());
        // 3.0.5 shows the names its code gives the fields (RELEASEDYEAR), in no language.
        let changes = changed.iter().map(|key| {
            let name = format!("{} :", words.t(key).to_uppercase());
            let is_changed = words.t("resetTagsToDefaultPrompt.changed");
            div()
                .flex()
                .child(text(name, 13.5, 18.0, 400.0, t.ink))
                .child(text(is_changed, 13.5, 18.0, 500.0, t.danger).ml(tw(2.0)))
        });
        let reset = reset.clone();
        let cancel = Button::new("reset-tags-cancel")
            .label(words.t("common.cancel"))
            .wide(128.0)
            .on_click(|_, window, cx| Prompts::dismiss(window, cx));
        let reset = Button::new("reset-tags")
            .label(words.t("resetTagsToDefaultPrompt.resetToDefault"))
            .variant(Variant::Primary)
            .wide(192.0)
            .on_click(move |_, window, cx| {
                Prompts::dismiss(window, cx);
                reset(cx);
            });
        div()
            .child(confirm::title(words.t("resetTagsToDefaultPrompt.title"), t))
            .child(confirm::body(words.t("resetTagsToDefaultPrompt.description"), t))
            .child(div().mt(tw(4.0)).pl(tw(4.0)).children(changes))
            .child(confirm::buttons().mt(tw(6.0)).child(cancel).child(reset))
    })
}
