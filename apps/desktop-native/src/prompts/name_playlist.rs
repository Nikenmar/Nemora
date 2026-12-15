//! `PlaylistsPage/NewPlaylistPrompt.tsx` and `RenamePlaylistPrompt.tsx`: the name of a new playlist,
//! with a picture if the user wants one, or another name for a playlist there is.

use std::path::PathBuf;

use gpui_kit::base::input::{InputEvent, InputState};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use nemora_i18n::Options;
use nemora_shell::native::Native;
use nemora_shell::{Host, commands};

use crate::covers::Stock;
use crate::css::{css, tw};
use crate::layers::{Prompt, Prompts, shadow_float};
use crate::parts::Parts;
use crate::playlists::{self, notice};
use crate::primitives::{Button, Size, TextField, Variant, text};
use crate::theme::Tokens;
use crate::words::Words;

/// What the name is for.
enum About {
    New,
    Playlist { id: String, name: String },
}

struct NamePlaylist {
    about: About,
    input: Entity<InputState>,
    picture: Option<PathBuf>,
    is_under_way: bool,
    parts: Parts,
}

/// The dialog for a new playlist.
pub fn new(parts: &Parts, window: &mut Window, cx: &mut App) -> Prompt {
    prompt(About::New, None, parts, window, cx)
}

/// The dialog about a playlist there is.
pub fn rename(
    id: &str,
    name: &str,
    picture: Option<PathBuf>,
    parts: &Parts,
    window: &mut Window,
    cx: &mut App,
) -> Prompt {
    prompt(About::Playlist { id: id.to_owned(), name: name.to_owned() }, picture, parts, window, cx)
}

fn prompt(about: About, picture: Option<PathBuf>, parts: &Parts, window: &mut Window, cx: &mut App) -> Prompt {
    let name = match &about {
        About::New => String::new(),
        About::Playlist { name, .. } => name.clone(),
    };
    let placeholder = cx.global::<Words>().t("renamePlaylistPrompt.playlistName");
    let view = cx.new(|cx| {
        let input = cx.new(|cx| InputState::new(window, cx).placeholder(placeholder).default_value(name));
        cx.subscribe_in(&input, window, |prompt: &mut NamePlaylist, _, event: &InputEvent, window, cx| {
            if let InputEvent::PressEnter { .. } = event {
                prompt.save(window, cx);
            }
        })
        .detach();
        NamePlaylist { about, input, picture, is_under_way: false, parts: parts.clone() }
    });
    let input = view.read(cx).input.clone();
    Prompt::new(move |_, _| view.clone()).focusing(move |window, cx| {
        input.update(cx, |input, cx| {
            input.focus(window, cx);
            input.select_all(window, cx);
        });
    })
}

impl NamePlaylist {
    fn choose_picture(&mut self, cx: &mut Context<Self>) {
        let asked = playlists::ask_picture(cx);
        cx.spawn(async move |prompt, cx| {
            let Some(picture) = asked.await else { return };
            let _ = prompt.update(cx, |prompt, cx| {
                prompt.picture = Some(picture);
                cx.notify();
            });
        })
        .detach();
    }

    fn save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_under_way {
            return;
        }
        let name = self.input.read(cx).value().trim().to_owned();
        if name.is_empty() {
            let said = cx.global::<Words>().t("newPlaylistPrompt.playlistNameEmpty");
            self.parts.tell(notice("EmptyPlaylistName", said), cx);
            return self.input.update(cx, |input, cx| input.focus(window, cx));
        }
        if let About::Playlist { id, name: before } = &self.about {
            if *before != name {
                let id = id.clone();
                let rename = move |host: &Native| commands::playlist_rename(host.clone(), host.app(), id, name);
                self.parts.work("rename a playlist", cx, rename, |_, _, _| {});
            }
            return Prompts::dismiss(window, cx);
        }
        let picture = self.picture.as_ref().map(|path| path.to_string_lossy().into_owned());
        let create = move |host: &Native| {
            let made = commands::playlist_create(host.clone(), host.app(), name, None, picture)?;
            match made["success"].as_bool() {
                Some(true) => Ok(()),
                _ => Err(made["message"].as_str().unwrap_or_default().to_owned()),
            }
        };
        self.is_under_way = true;
        cx.notify();
        let (prompt, window) = (cx.weak_entity(), window.window_handle());
        self.parts.work("create a playlist", cx, create, move |saved, parts, cx| {
            let said = match &saved {
                Ok(()) => notice("playlistCreated", cx.global::<Words>().t("newPlaylistPrompt.addPlaylistSuccess")),
                Err(why) => notice("playlistCreateFailed", why.clone()),
            };
            parts.tell(said, cx);
            let is_there = prompt.update(cx, |prompt, cx| {
                prompt.is_under_way = false;
                cx.notify();
            });
            if saved.is_ok() && is_there.is_ok() {
                let _ = window.update(cx, |_, window, cx| Prompts::dismiss(window, cx));
            }
        });
    }
}

impl Render for NamePlaylist {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (t, words) = (cx.global::<Tokens>(), cx.global::<Words>());
        let (title, label, icon, is_new) = match &self.about {
            About::New => {
                (words.t("newPlaylistPrompt.addNewPlaylist"), words.t("playlistsPage.addPlaylist"), "add", true)
            }
            About::Playlist { name, .. } => {
                let title =
                    words.with("renamePlaylistPrompt.renamePlaylistWithName", &Options::new().text("name", name));
                (title, words.t("playlist.renamePlaylist"), "edit", false)
            }
        };
        let cover = self.parts.covers.picture(self.picture.as_deref(), Stock::Playlist, css(12.0));
        let change = Button::new("playlist-picture")
            .icon("edit")
            .variant(Variant::Primary)
            .size(Size::Large)
            .square(40.0)
            .tooltip(words.t("playlist.addArtwork"))
            .on_click(cx.listener(|prompt, _, _, cx| prompt.choose_picture(cx)));
        div()
            .w_full()
            .flex()
            .flex_col()
            .items_center()
            .child(
                div()
                    .relative()
                    .flex_none()
                    .mb(tw(8.0))
                    .size(css(240.0))
                    .rounded(css(12.0))
                    .shadow(vec![shadow_float(t)])
                    .child(cover)
                    .when(is_new, |d| d.child(div().absolute().bottom(-tw(4.0)).right(-tw(8.0)).child(change))),
            )
            .child(text(title, 24.0, 32.0, 500.0, t.ink).mb(tw(4.0)).whitespace_normal().text_center())
            .child(div().w(css(400.0)).max_w_full().child(TextField::new("playlist-name", &self.input)))
            .child(
                div().mt(tw(6.0)).child(
                    Button::new("playlist-save")
                        .label(label)
                        .icon(icon)
                        .variant(Variant::Primary)
                        .size(Size::Large)
                        .pending(true)
                        .disabled(self.is_under_way)
                        .on_click(cx.listener(|prompt, _, window, cx| prompt.save(window, cx))),
                ),
            )
    }
}
