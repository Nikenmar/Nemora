//! `PlaylistsPage/ConfirmDeletePlaylistsPrompt.tsx`: which playlists go, before they do.

use gpui_kit::*;
use nemora_i18n::{Options, Value};
use nemora_shell::native::Native;
use nemora_shell::{Host, commands};

use super::confirm::{body, buttons, red_button, title};
use crate::css::{css, tw};
use crate::layers::{Prompt, Prompts};
use crate::parts::Parts;
use crate::playlists::notice;
use crate::primitives::{icon, text};
use crate::selection::Kind;
use crate::shelf;
use crate::theme::Tokens;
use crate::things;
use crate::words::Words;

/// The dialog about these playlists.
pub fn prompt(ids: Vec<String>, parts: &Parts, cx: &mut App) -> Prompt {
    let shelf = parts.shelf.clone();
    let view = cx.new(|cx| {
        let mut prompt = DeletePlaylists { ids, names: Vec::new(), parts: parts.clone(), _reading: Task::ready(()) };
        let ids = prompt.ids.clone();
        prompt._reading = shelf::ask(
            &mut prompt,
            &shelf,
            cx,
            move |reader| things::by_ids(reader, Kind::Playlists, &ids),
            |prompt, playlists, cx| {
                prompt.names = playlists.unwrap_or_default().into_iter().map(|playlist| playlist.title).collect();
                cx.notify();
            },
        );
        prompt
    });
    Prompt::new(move |_, _| view.clone())
}

struct DeletePlaylists {
    ids: Vec<String>,
    names: Vec<SharedString>,
    parts: Parts,
    _reading: Task<()>,
}

impl DeletePlaylists {
    fn delete(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (ids, count) = (self.ids.clone(), self.ids.len());
        let delete = move |host: &Native| commands::playlist_remove(host.clone(), host.app(), ids);
        self.parts.work("delete playlists", cx, delete, move |deleted, parts, cx| {
            let said = match deleted {
                Ok(_) => cx.global::<Words>().count("confirmDeletePlaylistsPrompt.playlistsDeletedWithCount", count),
                Err(error) => error.into(),
            };
            parts.tell(notice("playlistsDeleted", said), cx);
        });
        Prompts::dismiss(window, cx);
    }
}

impl Render for DeletePlaylists {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (t, words) = (cx.global::<Tokens>(), cx.global::<Words>());
        let options = Options::new()
            .with("count", Value::Number(self.ids.len() as f64))
            .text("playlistName", self.names.first().map_or("", |name| name));
        let say = |key: &str| words.with(&format!("confirmDeletePlaylistsPrompt.{key}"), &options);
        let names =
            self.names.iter().map(|name| text(format!("•  {name}"), 13.5, 20.0, 300.0, t.ink).whitespace_normal());
        let content =
            div().child(title(say("confirmPlaylistDeleteWithCount"), t)).child(body(say("message"), t)).child(
                div()
                    .mt(tw(4.0))
                    .child(body(say("modificationNotice"), t))
                    .child(div().ml(tw(4.0)).mt(tw(1.0)).children(names)),
            );
        // The application keeps these three itself.
        if self.ids.iter().any(|id| things::is_system(id)) {
            let said = words.t("resetAppConfirmationPrompt.systemPlaylistsRemovalProhibited");
            return content.child(
                div()
                    .mt(tw(8.0))
                    .flex()
                    .items_center()
                    .justify_center()
                    .gap(tw(2.0))
                    .child(icon("warning", 18.0, false, t.danger))
                    .child(text(said, 13.5, 18.0, 500.0, t.danger)),
            );
        }
        let button = red_button("delete-playlists", words.count("playlist.deletePlaylist", self.ids.len()))
            .on_click(cx.listener(|prompt, _, window, cx| prompt.delete(window, cx)));
        content.child(buttons().mt(tw(8.0)).min_h(css(32.0)).child(button))
    }
}
