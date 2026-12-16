//! `TierlistsPage/ConfirmDeleteTierlistPrompt.tsx`: a tierlist goes only after a question.

use gpui_kit::*;
use nemora_shell::native::Native;
use nemora_shell::{Host, duels};

use super::confirm::{body, buttons, red_button, title};
use crate::css::tw;
use crate::layers::{Prompt, Prompts};
use crate::navigation::Page;
use crate::parts::Parts;
use crate::playlists::notice;
use crate::theme::Tokens;
use crate::words::Words;

/// The dialog about this tierlist. Its page, when it is the one open, gives way to the list of them.
pub fn prompt(id: String, name: SharedString, parts: &Parts) -> Prompt {
    let parts = parts.clone();
    Prompt::new(move |_, cx| {
        let (t, words) = (cx.global::<Tokens>().clone(), cx.global::<Words>().clone());
        let (id, parts) = (id.clone(), parts.clone());
        let button =
            red_button("delete-tierlist", words.t("tierlistsPage.deleteTierlist")).on_click(move |_, window, cx| {
                Prompts::dismiss(window, cx);
                delete(id.clone(), &parts, cx);
            });
        div()
            .child(title(format!("{} — {name}", words.t("tierlistsPage.deleteTierlist")).into(), &t))
            .child(body(words.t("tierlistsPage.confirmDeleteMessage"), &t))
            .child(buttons().mt(tw(8.0)).child(button))
    })
}

fn delete(id: String, parts: &Parts, cx: &mut App) {
    let gone = id.clone();
    let delete = move |host: &Native| duels::tierlists_remove(host.clone(), host.app(), vec![id]);
    parts.work("delete a tierlist", cx, delete, move |deleted, parts, cx| {
        let said = match &deleted {
            Ok(_) => cx.global::<Words>().t("tierlistsPage.deleteTierlist"),
            Err(error) => error.clone().into(),
        };
        parts.tell(notice("tierlistDeleted", said), cx);
        if deleted.is_ok() && *parts.navigation.read(cx).page() == (Page::Tierlist { id: gone }) {
            parts.open(Page::Tierlists, cx);
        }
    });
}
