//! The menu of a card, or of all the chosen ones of its kind.

use gpui_kit::{App, SharedString, Window};
use nemora_app::notices::Notice;

use super::play;
use crate::css::css;
use crate::layers::{Menu, MenuHead, MenuItem};
use crate::parts::Parts;
use crate::player::Press;
use crate::selection::Kind;
use crate::things::{self, Thing};
use crate::words::Words;

type Act = Box<dyn Fn(&Parts, &mut Window, &mut App)>;

pub fn of(thing: &Thing, kind: Kind, parts: &Parts, window: &Window, cx: &App) -> Menu {
    let words = cx.global::<Words>();
    let selection = parts.selection.read(cx);
    let (is_chosen, ids) = (selection.has(kind, &thing.id), selection.with(kind, &thing.id));
    let is_many = ids.len() != 1;
    let id = thing.id.to_string();

    let item = |words: SharedString, icon: &'static str, act: Act| {
        let parts = parts.clone();
        MenuItem::new(words, move |window, cx| act(&parts, window, cx)).icon(icon)
    };
    let play_item = |is_shuffled: bool, key: &str, icon: &'static str| {
        let ids = ids.clone();
        item(words.t(key), icon, Box::new(move |parts, _, cx| play(kind, ids.clone(), is_shuffled, parts, cx)))
    };
    let play_key = match (kind, is_many) {
        (Kind::Artists, true) => "artist.playAllSongs",
        (Kind::Artists, false) | (_, true) => "common.playAll",
        (_, false) => "common.play",
    };
    let shuffle_key = if is_many { "common.shuffleAndPlayAll" } else { "common.shuffleAndPlay" };
    let queue_key = if kind == Kind::Artists && is_many { "common.addSongsToQueue" } else { "common.addToQueue" };
    let queued = ids.clone();
    let mut menu = Menu::new()
        .head(head(thing, kind, is_chosen.then_some(ids.len()), parts, window, words))
        .item(play_item(false, play_key, "play_arrow"))
        .item(play_item(true, shuffle_key, "shuffle"))
        .item(item(
            words.t(queue_key),
            "queue",
            Box::new(move |parts, _, cx| add_to_queue(kind, queued.clone(), parts, cx)),
        ))
        .line();

    if kind == Kind::Artists {
        let key = match (is_many, thing.is_liked) {
            (true, _) => "artist.toggleLikeArtists",
            (false, true) => "artist.dislikeArtist",
            (false, false) => "artist.likeArtist",
        };
        let (artists, like) = (ids.clone(), (!is_many).then_some(!thing.is_liked));
        let like = item(
            words.t(key),
            "favorite",
            Box::new(move |parts, _, cx| {
                if let Some(live) = parts.live(cx) {
                    live.like_artists(artists.clone(), like);
                }
            }),
        );
        menu = menu.item(like.filled(!is_many && thing.is_liked));
    }
    if !is_many {
        let page = kind.page(&id);
        menu =
            menu.item(item(words.t("common.info"), "info", Box::new(move |parts, _, cx| parts.open(page.clone(), cx))));
    }
    menu.item(item(
        words.t(if is_chosen { "common.unselect" } else { "common.select" }),
        "checklist",
        Box::new(move |parts, _, cx| parts.selection.update(cx, |selection, cx| selection.toggle(kind, &id, cx))),
    ))
}

fn head(thing: &Thing, kind: Kind, chosen: Option<usize>, parts: &Parts, window: &Window, words: &Words) -> MenuHead {
    let is_round = kind == Kind::Artists;
    if let Some(count) = chosen {
        let key = match kind {
            Kind::Artists => "artist.selectedArtistCount",
            Kind::Genres => "genre.selectedGenreCount",
            Kind::Playlists => "playlist.selectedPlaylistCount",
            _ => "album.selectedAlbumCount",
        };
        return MenuHead {
            title: words.count(key, count),
            subtitle: SharedString::default(),
            second: None,
            picture: parts.covers.cover(None, kind.stock(), css(36.0), window).map(Into::into),
            is_round,
        };
    }
    let artists = match thing.artists.as_slice() {
        [] => words.t("common.unknownArtist"),
        artists => artists.join(", ").into(),
    };
    let picture = thing.online.as_ref().and_then(|online| online.file()).or(thing.cover.as_deref());
    MenuHead {
        title: thing.title.clone(),
        subtitle: words.count("common.songWithCount", thing.song_count),
        second: (kind == Kind::Albums).then_some(artists),
        picture: parts.covers.cover(picture, thing.stock, css(36.0), window).map(Into::into),
        is_round,
    }
}

/// Puts the songs of these at the end of the queue and says how many.
pub fn add_to_queue(kind: Kind, ids: Vec<String>, parts: &Parts, cx: &mut App) {
    things::with_songs(kind, ids, parts, cx, |songs, parts, cx| {
        let said = cx.global::<Words>().count("notifications.addedToQueue", songs.len());
        parts.deck.read(cx).press(Press::AddToQueue(songs));
        parts.tell(Notice::new("newSongsToQueue", said).icon("add"), cx);
    });
}
