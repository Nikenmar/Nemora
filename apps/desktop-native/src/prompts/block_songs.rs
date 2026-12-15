//! `SongsPage/BlacklistSongConfirmPrompt.tsx`: what the blacklist does to a song, before it does.

use std::time::Duration;

use gpui_kit::*;
use nemora_app::notices::Notice;
use nemora_i18n::{Component, Options, Own, Piece};

use super::confirm::{body, buttons, title};
use crate::css::{css, tw};
use crate::layers::{Prompt, Prompts};
use crate::parts::Parts;
use crate::primitives::{Button, Checkbox, Variant, icon, text};
use crate::song_menu;
use crate::theme::Tokens;
use crate::words::Words;

/// Puts the song in the blacklist: at once when the user asked not to be asked, or else through the
/// dialog.
pub fn ask(id: String, title: &str, parts: &Parts, window: &mut Window, cx: &mut App) {
    let Some(live) = parts.live(cx) else { return };
    if parts.deck.read(cx).bar().preferences.blocks_at_once {
        live.block(vec![id], true);
        let notice = song_menu::told_blocked(title, cx.global::<Words>());
        return parts.tell(notice, cx);
    }
    Prompts::show(prompt(id, title, parts, cx), window, cx);
}

pub fn prompt(id: String, title: &str, parts: &Parts, cx: &mut App) -> Prompt {
    let view =
        cx.new(|_| BlockSongs { songs: vec![id], title: title.to_owned(), parts: parts.clone(), is_last: false });
    Prompt::new(move |_, _| view.clone())
}

struct BlockSongs {
    songs: Vec<String>,
    title: String,
    parts: Parts,
    /// The user wants no such question again.
    is_last: bool,
}

impl BlockSongs {
    fn block(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(live) = self.parts.live(cx) {
            live.block(self.songs.clone(), true);
            if self.is_last {
                // 3.0.5 wrote this into another setting, so the question came again.
                live.prefer("doNotShowBlacklistSongConfirm", true);
            }
        }
        let said = cx.global::<Words>().count("blacklistSongConfirmPrompt.songsBlacklisted", self.songs.len());
        let mut notice = Notice::new(format!("{}Blacklisted", self.title), said).icon("delete_outline");
        notice.duration = Some(Duration::from_secs(5));
        self.parts.tell(notice, cx);
        Prompts::dismiss(window, cx);
    }
}

impl Render for BlockSongs {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (t, words) = (cx.global::<Tokens>(), cx.global::<Words>());
        let effects = effects("blacklistSongConfirmPrompt", &["effect1", "effect2", "effect3"], t, words);
        let count = self.songs.len();
        div()
            .child(title(words.count("blacklistSongConfirmPrompt.title", count), t))
            .child(body(words.count("blacklistSongConfirmPrompt.message", count), t))
            .child(div().mt(tw(4.0)).child(body(words.t("blacklistSongConfirmPrompt.effectTitle"), t)).child(effects))
            .child(div().mt(tw(8.0)).flex().child(
                Checkbox::new("block-last", self.is_last).label(words.t("common.doNotShowThisMessageAgain")).on_change(
                    cx.listener(|prompt, is_last, _, cx| {
                        prompt.is_last = *is_last;
                        cx.notify();
                    }),
                ),
            ))
            .child(
                buttons().mt(tw(4.0)).child(
                    Button::new("block-songs")
                        .label(words.count("song.blacklistSong", count))
                        .variant(Variant::Primary)
                        .on_click(cx.listener(|prompt, _, window, cx| prompt.block(window, cx))),
                ),
            )
    }
}

/// What the blacklist does, a line for each of these words of `prompt`.
pub fn effects(prompt: &str, keys: &[&str], t: &Tokens, words: &Words) -> Div {
    div().pl(tw(4.0)).children(keys.iter().map(|key| {
        div()
            .flex()
            .items_center()
            .child(div().flex_none().size(css(5.0)).mr(tw(2.5)).rounded_full().bg(t.echo))
            .child(div().min_w_0().flex().flex_wrap().items_center().children(effect(prompt, key, t, words)))
    }))
}

/// A line of what the blacklist does, with its sign and its named buttons in the echo colour. It
/// breaks between words.
fn effect(prompt: &str, key: &str, t: &Tokens, words: &Words) -> Vec<AnyElement> {
    let span = [Component { name: "span", own: if key == "effect1" { Own::Text } else { Own::Nothing } }];
    let pieces = words.catalog().trans(&format!("{prompt}.{key}"), &Options::new(), Some(&span));
    let run = |said: &str, ink: Rgba| {
        said.split_inclusive(' ')
            .map(|word| text(word.replace(' ', "\u{a0}"), 13.5, 18.0, 400.0, ink).into_any_element())
            .collect::<Vec<_>>()
    };
    pieces
        .iter()
        .flat_map(|piece| match piece {
            Piece::Text(said) => run(said, t.ink),
            Piece::Component { children: Some(children), .. } => children
                .iter()
                .flat_map(|child| if let Piece::Text(said) = child { run(said, t.echo) } else { Vec::new() })
                .collect(),
            Piece::Component { children: None, .. } => vec![icon("block", 16.0, false, t.echo).into_any_element()],
            Piece::Element { .. } => Vec::new(),
        })
        .collect()
}
