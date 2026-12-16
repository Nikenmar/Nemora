//! What About offers to put back to how it was at first: the history, the settings kept beside the
//! library (`ClearLocalStoragePrompt.tsx`) and the application as a whole
//! (`ResetAppConfirmationPrompt.tsx`). The last two are done as Nemora starts again.

use gpui_kit::*;
use nemora_core::time::now_ms;
use nemora_i18n::{Component, Options, Own, Piece};
use nemora_shell::native::Native;
use nemora_shell::{Host, appdata, commands};

use super::confirm::{self, body, buttons, red_button, title};
use crate::css::{css, tw};
use crate::layers::{Prompt, Prompts};
use crate::parts::Parts;
use crate::playlists::notice;
use crate::primitives::{Rich, text};
use crate::theme::Tokens;
use crate::words::Words;

/// Asks whether the History playlist is to be emptied.
pub fn clear_history(parts: &Parts, window: &mut Window, cx: &mut App) {
    let (words, parts) = (cx.global::<Words>(), parts.clone());
    let say = |key: &str| words.t(&format!("settingsPage.{key}"));
    let prompt = confirm::prompt(
        say("confirmSongHistoryDeletion"),
        say("songHistoryDeletionDisclaimer"),
        say("clearHistory"),
        move |_, cx| {
            let clear = |host: &Native| commands::history_clear(host.clone(), host.app(), now_ms());
            parts.work("clear the history", cx, clear, |done, parts, cx| {
                if done.is_ok() {
                    let said = cx.global::<Words>().t("settingsPage.songHistoryDeletionSuccess");
                    parts.tell(notice("queueCleared", said), cx);
                }
            });
        },
    );
    Prompts::show(prompt, window, cx);
}

/// Everything goes: the next start finds an empty library. The database of now is kept aside.
pub fn reset(parts: &Parts) -> Prompt {
    let parts = parts.clone();
    Prompt::new(move |_, cx| {
        let (t, words) = (cx.global::<Tokens>(), cx.global::<Words>());
        let span = [Component { name: "span", own: Own::Text }];
        let message = words
            .catalog()
            .trans("resetAppConfirmationPrompt.message", &Options::new(), Some(&span))
            .iter()
            .fold(Rich::new("reset-message", 13.5, 18.0), |rich, piece| match piece {
                Piece::Text(said) => rich.plain(said),
                piece => rich.danger(&piece.words()),
            });
        div()
            .child(title(words.t("resetAppConfirmationPrompt.confirmAppReset"), t))
            .child(message)
            .child(body(words.t("resetAppConfirmationPrompt.restartAfterReset"), t).mt(css(18.0)))
            .child(answer("confirm-reset", words.t("settingsPage.resetApp"), &parts, appdata::appdata_reset))
    })
}

/// The settings kept beside the library go; the library and the playlists stay.
pub fn clear_settings(parts: &Parts) -> Prompt {
    let parts = parts.clone();
    Prompt::new(move |_, cx| {
        let (t, words) = (cx.global::<Tokens>(), cx.global::<Words>());
        let own = ["p", "ul", "li"].map(|name| Component { name, own: Own::Text });
        let effect = words.catalog().trans("clearLocalStoragePrompt.effect", &Options::new(), Some(&own));
        let effect = effect.iter().map(|piece| match piece {
            Piece::Component { name, children: Some(children) } if name == "ul" => {
                div().ml(tw(4.0)).children(children.iter().map(|line| {
                    let dot = div().flex_none().mr(css(8.0)).size(css(5.0)).rounded_full().bg(t.echo);
                    let words = text(line.words(), 14.0, 20.0, 300.0, t.ink).whitespace_normal().min_w_0();
                    div().flex().items_center().child(dot).child(words)
                }))
            }
            piece => body(piece.words().into(), t).mb(tw(1.0)),
        });
        div()
            .child(title(words.t("clearLocalStoragePrompt.title"), t))
            .child(body(words.t("clearLocalStoragePrompt.description"), t))
            .child(div().mt(tw(4.0)).children(effect))
            .child(body(words.t("clearLocalStoragePrompt.restartNotice"), t).mt(css(18.0)))
            .child(answer("confirm-clear", words.t("settingsPage.clearOptionalData"), &parts, appdata::forget_view))
    })
}

/// The red button: leaves word for the next start with `stage`, and starts Nemora again.
fn answer(
    id: &'static str,
    label: SharedString,
    parts: &Parts,
    stage: fn(&nemora_shell::app::App) -> Result<(), String>,
) -> Div {
    let parts = parts.clone();
    let press = move |_: &ClickEvent, window: &mut Window, cx: &mut App| {
        Prompts::dismiss(window, cx);
        parts.work(
            "start over",
            cx,
            move |host| stage(host.app()),
            |done, parts, cx| match done {
                Ok(()) => cx.restart(),
                Err(error) => parts.tell(notice("startOver", error).icon("error"), cx),
            },
        );
    };
    buttons().mt(tw(6.0)).child(red_button(id, label).on_click(press))
}
