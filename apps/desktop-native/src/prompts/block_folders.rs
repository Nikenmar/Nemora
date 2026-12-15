//! `MusicFoldersPage/BlacklistFolderConfirmPrompt.tsx`: what the blacklist does to a folder, before
//! it does.

use gpui_kit::*;

use super::block_songs::effects;
use super::confirm::{body, buttons, title};
use crate::css::tw;
use crate::folders;
use crate::layers::{Prompt, Prompts};
use crate::parts::Parts;
use crate::primitives::{Button, Variant};
use crate::theme::Tokens;
use crate::words::Words;

pub fn prompt(paths: Vec<String>, parts: &Parts) -> Prompt {
    let parts = parts.clone();
    Prompt::new(move |_, cx| {
        let (t, words) = (cx.global::<Tokens>(), cx.global::<Words>());
        let say = |key: &str| words.count(&format!("blacklistFolderConfirmPrompt.{key}"), paths.len());
        let of_folder = effects("blacklistFolderConfirmPrompt", &["effect1", "effect2"], t, words);
        let of_songs = effects("blacklistSongConfirmPrompt", &["effect1", "effect2", "effect3"], t, words);
        let (blocked, parts) = (paths.clone(), parts.clone());
        let block = Button::new("block-folders")
            .label(words.t("folder.blacklistFolder"))
            .variant(Variant::Primary)
            .on_click(move |_, window, cx| {
                folders::block(blocked.clone(), Some(true), &parts, cx);
                Prompts::dismiss(window, cx);
            });
        div()
            .child(title(say("title"), t))
            .child(body(say("message"), t))
            .child(div().mt(tw(4.0)).child(body(say("effectTitle"), t)).child(of_folder))
            .child(div().mt(tw(4.0)).child(body(say("effectTitle2"), t)).child(of_songs))
            .child(buttons().mt(tw(8.0)).child(block))
    })
}
