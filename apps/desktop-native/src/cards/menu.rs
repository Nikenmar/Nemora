//! The menu of a card, or of all the chosen ones of its kind.

use gpui_kit::{App, SharedString, Window};
use nemora_app::notices::Notice;

use super::play;
use crate::css::css;
use crate::layers::{Menu, MenuHead, MenuItem, Prompts};
use crate::parts::Parts;
use crate::player::Press;
use crate::playlists;
use crate::prompts::{delete_playlists, name_playlist};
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
        ));
    let is_playlist = kind == Kind::Playlists;
    // The application keeps three of them itself.
    let is_own = is_playlist && (is_many || !things::is_system(&id));
    if is_playlist {
        let pins = parts.pins.read(cx);
        let is_first = ids.iter().all(|id| pins.is_first(id));
        let (key, icon) = if is_first { ("playlist.unpin", "keep_off") } else { ("playlist.pin", "keep") };
        let ids = ids.clone();
        let pin = Box::new(move |parts: &Parts, _: &mut Window, cx: &mut App| {
            parts.pins.update(cx, |pins, cx| pins.toggle_first(&ids, cx));
        });
        menu = menu.item(item(words.t(key), icon, pin));
    }
    if is_playlist && !is_many {
        let is_pinned = parts.pins.read(cx).pinned().iter().any(|pinned| pinned.id == id);
        let key = if is_pinned { "sideBar.unpin" } else { "sideBar.pin" };
        let id = id.clone();
        let pin = Box::new(move |parts: &Parts, _: &mut Window, cx: &mut App| {
            parts.pins.update(cx, |pins, cx| pins.toggle(&id, cx));
        });
        menu = menu.item(item(words.t(key), "dock_to_right", pin));
    }
    menu = menu.line();

    if is_own && !is_many {
        let key = if thing.cover.is_some() { "playlist.changeArtwork" } else { "playlist.addArtwork" };
        let playlist = id.clone();
        let change = Box::new(move |parts: &Parts, _: &mut Window, cx: &mut App| {
            playlists::change_artwork(playlist.clone(), parts, cx);
        });
        menu = menu.item(item(words.t(key), "photo_camera", change));
        let playlist = thing.clone();
        let rename = Box::new(move |parts: &Parts, window: &mut Window, cx: &mut App| {
            let picture = playlist.cover.clone();
            let prompt = name_playlist::rename(&playlist.id, &playlist.title, picture, parts, window, cx);
            Prompts::show(prompt, window, cx);
        });
        menu = menu.item(item(words.t("playlist.renamePlaylist"), "edit", rename));
    }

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
    let select = {
        let id = id.clone();
        item(
            words.t(if is_chosen { "common.unselect" } else { "common.select" }),
            "checklist",
            Box::new(move |parts, _, cx| parts.selection.update(cx, |selection, cx| selection.toggle(kind, &id, cx))),
        )
    };
    let page = kind.page(&id);
    let info = item(words.t("common.info"), "info", Box::new(move |parts, _, cx| parts.open(page.clone(), cx)));
    if !is_playlist {
        return if is_many { menu.item(select) } else { menu.item(info).item(select) };
    }
    menu = menu.item(select);
    if !is_many {
        let playlist = thing.clone();
        let export = Box::new(move |parts: &Parts, _: &mut Window, cx: &mut App| {
            playlists::export(playlist.id.to_string(), &playlist.title, parts, cx);
        });
        menu = menu.item(item(words.t("playlist.exportPlaylist"), "upload", export)).item(info);
    }
    if !is_own {
        return menu;
    }
    let key = if is_many { "playlist.deleteSelectedPlaylists" } else { "playlist.deletePlaylist_one" };
    menu.line().item(item(
        words.t(key),
        "delete_outline",
        Box::new(move |parts, window, cx| {
            let prompt = delete_playlists::prompt(ids.clone(), parts, cx);
            Prompts::show(prompt, window, cx);
            parts.selection.update(cx, |selection, cx| selection.clear(cx));
        }),
    ))
}

/// The menu of the most relevant thing of a search (`MostRelevantSearchResultsContainer.tsx`): a short
/// one of its own.
pub fn of_best(thing: &Thing, kind: Kind, parts: &Parts, cx: &App) -> Menu {
    let words = cx.global::<Words>();
    let ids = vec![thing.id.to_string()];
    let item = |key: &str, icon: &'static str, act: Act| {
        let parts = parts.clone();
        MenuItem::new(words.t(key), move |window, cx| act(&parts, window, cx)).icon(icon)
    };
    let play_key = if kind == Kind::Artists { "artist.playAllSongs" } else { "common.play" };
    let (played, page) = (ids.clone(), kind.page(&thing.id));
    let play = Box::new(move |parts: &Parts, _: &mut Window, cx: &mut App| {
        play(kind, played.clone(), false, parts, cx);
    });
    let menu = Menu::new().item(item(play_key, "play_arrow", play));
    let queue =
        item("common.addToQueue", "queue", Box::new(move |parts, _, cx| add_to_queue(kind, ids.clone(), parts, cx)));
    match kind {
        Kind::Artists => menu
            .item(item("common.info", "info", Box::new(move |parts, _, cx| parts.open(page.clone(), cx))))
            .item(queue),
        Kind::Albums => menu.item(queue),
        _ => menu,
    }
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
    things::with_songs(kind, ids, parts, cx, queue);
}

/// Puts these songs at the end of the queue and says how many.
pub fn queue(songs: Vec<String>, parts: &Parts, cx: &mut App) {
    let said = cx.global::<Words>().count("notifications.addedToQueue", songs.len());
    parts.deck.read(cx).press(Press::AddToQueue(songs));
    parts.tell(Notice::new("newSongsToQueue", said).icon("add"), cx);
}
