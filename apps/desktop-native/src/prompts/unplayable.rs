//! `SongUnplayableErrorPrompt.tsx`: a song that cannot be played, and why.

use std::time::Duration;

use gpui_kit::*;
use nemora_app::notices::Notice;

use super::confirm::buttons;
use crate::css::tw;
use crate::layers::{Prompt, Prompts};
use crate::primitives::{Button, Variant, icon, text};
use crate::theme::Tokens;
use crate::words::Words;

/// The notice that stays after the dialog.
pub fn notice(words: &Words) -> Notice {
    let mut notice = Notice::new("unplayableSong", words.t("songUnplayableErrorPrompt.title")).icon("error_outline");
    notice.duration = Some(Duration::from_secs(10));
    notice
}

pub fn prompt(why: Option<&str>) -> Prompt {
    let why = why.and_then(|why| why.split(':').next_back()).unwrap_or("UNKNOWN").trim().to_owned();
    Prompt::new(move |_, cx| {
        let (t, words) = (cx.global::<Tokens>(), cx.global::<Words>());
        let title = div()
            .mt(tw(1.0))
            .mb(tw(8.0))
            .pr(tw(4.0))
            .flex()
            .items_center()
            .gap(tw(4.0))
            .child(icon("play_disabled", 20.0, false, t.ink))
            .child(text(words.t("songUnplayableErrorPrompt.title"), 20.0, 26.0, 600.0, t.ink));
        let ok = Button::new("unplayable-ok")
            .label(words.t("common.ok"))
            .variant(Variant::Primary)
            .wide(160.0)
            .on_click(|_, window, cx| Prompts::dismiss(window, cx));
        div()
            .child(title)
            .child(text(words.t("songUnplayableErrorPrompt.description"), 13.5, 18.0, 400.0, t.ink).whitespace_normal())
            .child(text(format!("ERROR: {why}"), 13.5, 18.0, 400.0, t.ink).mt(tw(6.0)).whitespace_normal())
            .child(buttons().mt(tw(2.0)).child(ok))
    })
}
