//! `SongsPage/RenameVersionPrompt.tsx`: another name for a version, whose row reads
//! `Title - <name>`.

use gpui_kit::base::input::{InputEvent, InputState};
use gpui_kit::*;

use crate::css::{css, tw};
use crate::layers::{Prompt, Prompts};
use crate::parts::Parts;
use crate::primitives::{Button, TextField, Variant, text};
use crate::theme::Tokens;
use crate::words::Words;

/// The dialog about the version `id`, whose row is called `title`.
pub fn prompt(id: i64, title: &str, parts: &Parts, window: &mut Window, cx: &mut App) -> Prompt {
    let name = title.rsplit_once(" - ").map_or("", |(_, name)| name).to_owned();
    let view = cx.new(|cx| {
        let input = cx.new(|cx| InputState::new(window, cx).default_value(name));
        cx.subscribe_in(&input, window, |prompt: &mut RenameVersion, _, event: &InputEvent, window, cx| match event {
            InputEvent::PressEnter { .. } => prompt.save(window, cx),
            InputEvent::Change => cx.notify(),
            _ => {}
        })
        .detach();
        RenameVersion { id, title: title.to_owned(), input, parts: parts.clone() }
    });
    let input = view.read(cx).input.clone();
    Prompt::new(move |_, _| view.clone()).focusing(move |window, cx| {
        input.update(cx, |input, cx| {
            input.focus(window, cx);
            input.select_all(window, cx);
        });
    })
}

struct RenameVersion {
    id: i64,
    title: String,
    input: Entity<InputState>,
    parts: Parts,
}

impl RenameVersion {
    fn name(&self, cx: &App) -> String {
        self.input.read(cx).value().trim().to_owned()
    }

    fn save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let name = self.name(cx);
        if name.is_empty() {
            return;
        }
        if let Some(live) = self.parts.live(cx) {
            live.rename_version(self.id, name);
        }
        Prompts::dismiss(window, cx);
    }
}

impl Render for RenameVersion {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (t, words) = (cx.global::<Tokens>(), cx.global::<Words>());
        div()
            .w(css(416.0))
            .max_w_full()
            .child(text(words.t("versions.renameTitle"), 20.0, 26.0, 600.0, t.ink))
            .child(text(self.title.clone(), 12.0, 16.0, 400.0, t.ink_dim).mt(tw(1.0)).overflow_hidden().text_ellipsis())
            .child(div().mt(tw(4.0)).child(TextField::new("version-name", &self.input)))
            .child(
                div()
                    .mt(tw(4.0))
                    .flex()
                    .justify_end()
                    .gap(tw(2.0))
                    .child(
                        Button::new("rename-cancel")
                            .label(words.t("common.cancel"))
                            .on_click(|_, window, cx| Prompts::dismiss(window, cx)),
                    )
                    .child(
                        Button::new("rename-save")
                            .label(words.t("versions.save"))
                            .variant(Variant::Primary)
                            .disabled(self.name(cx).is_empty())
                            .on_click(cx.listener(|prompt, _, window, cx| prompt.save(window, cx))),
                    ),
            )
    }
}
