//! The menu of a song in a list (`SongsPage/Song.tsx`), or of all the chosen songs.

use std::rc::Rc;
use std::time::Duration;

use gpui_kit::{App, SharedString, Window};
use nemora_app::notices::Notice;
use nemora_app::smart_shuffle::Steer;
use nemora_app::version_menu;
use nemora_i18n::Options;

use super::{Do, drag_out, reveal, versions};
use crate::covers::Stock;
use crate::css::css;
use crate::layers::{Menu, MenuHead, MenuItem};
use crate::navigation::Page;
use crate::parts::Parts;
use crate::player::{Press, Source};
use crate::prompts::{add_to_playlists, block_songs, delete_songs, why_song};
use crate::selection::Kind;
use crate::songs::SongItem;
use crate::words::Words;

type Act = Rc<dyn Fn(&mut Window, &mut App)>;

/// What the menu is to know of a row besides its song.
pub struct Row {
    /// What its acts are for: every chosen song when this one is among them.
    pub chosen: Vec<String>,
    pub is_chosen: bool,
    pub is_liked: bool,
    /// The row says why Smart Shuffle plays the song.
    pub has_reason: bool,
    /// The page's own items, over the others.
    pub extra: Vec<MenuItem>,
    pub play: Act,
}

fn play_next(songs: Vec<String>, title: String, is_many: bool) -> Do {
    Box::new(move |parts, window, cx| {
        parts.deck.read(cx).press(Press::PlayNext(songs.clone()));
        crate::motion::fly_to_queue(window, cx);
        let words = cx.global::<Words>();
        let said = if is_many {
            words.count("notifications.playingNextSongsWithCount", songs.len())
        } else {
            words.with("notifications.playingNext", &Options::new().text("title", title.clone()))
        };
        parts.tell(Notice::new(format!("{title}PlayNext"), said).icon("shortcut"), cx);
    })
}

fn add_to_queue(songs: Vec<String>, title: String) -> Do {
    Box::new(move |parts, window, cx| {
        parts.deck.read(cx).press(Press::AddToQueue(songs.clone()));
        crate::motion::fly_to_queue(window, cx);
        let said = cx.global::<Words>().count("notifications.addedToQueue", songs.len());
        parts.tell(Notice::new(format!("{title}AddedToQueue"), said).icon("add"), cx);
    })
}

/// The menu of the most relevant song of a search (`MostRelevantSearchResultsContainer.tsx`): a short
/// one of its own.
pub fn of_best_song(song: &SongItem, play: Act, parts: &Parts, cx: &App) -> Menu {
    let words = cx.global::<Words>();
    let (id, title) = (song.id.to_string(), song.title.to_string());
    let item = |key: &str, icon: &'static str, act: Do| {
        let parts = parts.clone();
        MenuItem::new(words.t(key), move |window, cx| act(&parts, window, cx)).icon(icon)
    };
    let mut menu = Menu::new()
        .item(MenuItem::new(words.t("common.play"), move |window, cx| play(window, cx)).icon("play_arrow"))
        .item(item("common.playNext", "shortcut", play_next(vec![id.clone()], title.clone(), false)))
        .item(item("common.addToQueue", "queue", add_to_queue(vec![id.clone()], title)));
    if let Some(path) = song.path.clone() {
        let file = path.clone();
        menu = menu
            .item(item("song.showInFileExplorer", "folder_open", Box::new(move |_, _, _| reveal(&path))))
            .item(drag_out(file, song.cover.clone(), words));
    }
    let page = Page::Song { id };
    menu.item(item("common.info", "info", Box::new(move |parts, _, cx| parts.open(page.clone(), cx))))
}

pub fn of_song(song: &SongItem, row: Row, parts: &Parts, window: &Window, cx: &App) -> Menu {
    let words = cx.global::<Words>();
    let bar = parts.deck.read(cx).bar();
    let Row { chosen, is_chosen, is_liked, has_reason, extra, play } = row;
    let is_many = is_chosen && chosen.len() != 1;
    let (id, title) = (song.id.to_string(), song.title.to_string());

    let mut menu = Menu::new().head(head(song, is_chosen.then_some(chosen.len()), parts, window, words));
    if !extra.is_empty() {
        menu = menu.items(extra).line();
    }

    let item = |words: SharedString, icon: &'static str, act: Do| {
        let parts = parts.clone();
        MenuItem::new(words, move |window, cx| act(&parts, window, cx)).icon(icon)
    };
    let open = |key: &str, icon: &'static str, page: Page| {
        item(words.t(key), icon, Box::new(move |parts, _, cx| parts.open(page.clone(), cx)))
    };

    menu = if is_many {
        let list = chosen.clone();
        menu.item(item(
            words.t("common.createAQueue"),
            "queue_music",
            Box::new(move |parts, _, cx| {
                let press = Press::List { list: list.clone(), is_shuffled: false, from: Source::SONGS };
                parts.deck.read(cx).press(press);
            }),
        ))
    } else {
        menu.item(MenuItem::new(words.t("common.play"), move |window, cx| play(window, cx)).icon("play_arrow"))
    };

    let next = words.t(if is_many { "common.playNextAll" } else { "common.playNext" });
    menu = menu.item(item(next, "shortcut", play_next(chosen.clone(), title.clone(), is_many)));
    menu = menu.item(item(words.t("common.addToQueue"), "queue", add_to_queue(chosen.clone(), title.clone())));

    let songs = chosen.clone();
    let like = match (is_many, is_liked) {
        (true, _) => "song.toggleLikeSongs",
        (false, true) => "song.unlikeSong",
        (false, false) => "song.likeSong",
    };
    let like = item(
        words.t(like),
        "favorite",
        Box::new(move |parts, _, cx| {
            if let Some(live) = parts.live(cx) {
                live.like(songs.clone(), (!is_many).then_some(!is_liked));
            }
        }),
    );
    menu = menu.item(like.filled(!is_many && is_liked));
    let songs = chosen.clone();
    menu = menu.item(item(
        words.t("song.addToPlaylists"),
        "playlist_add",
        Box::new(move |parts, window, cx| add_to_playlists::open(songs.clone(), parts, window, cx)),
    ));

    if !is_chosen {
        let version = song.version.as_ref().map(|(name, sound)| (name.as_str(), sound));
        let playing = bar.song.as_ref().map(|song| song.id.as_str()).unwrap_or_default();
        let items = version_menu::items(&id, version, playing, &bar.sound, words.catalog());
        menu = versions(menu, items, &id, &title, parts);
        if has_reason {
            let (id, title) = (id.clone(), title.clone());
            menu = menu.item(item(
                words.t("smartShuffle.whyThisSong"),
                "auto_fix",
                Box::new(move |parts, window, cx| why_song::open(id.clone(), title.clone(), parts, window, cx)),
            ));
        }
    }
    let select = id.clone();
    menu = menu.item(item(
        words.t(if is_chosen { "common.unselect" } else { "common.select" }),
        "checklist",
        Box::new(move |parts, _, cx| {
            parts.selection.update(cx, |selection, cx| selection.toggle(Kind::Songs, &select, cx));
        }),
    ));

    if !is_many {
        menu = menu.line();
        if let Some(path) = song.path.clone() {
            let show = Box::new(move |_: &Parts, _: &mut Window, _: &mut App| reveal(&path));
            menu = menu.item(item(words.t("song.showInFileExplorer"), "folder_open", show));
        }
        if let Some(path) = song.path.clone() {
            menu = menu.item(drag_out(path, song.cover.clone(), words));
        }
        menu = menu.item(open("common.info", "info", Page::Song { id: id.clone() }));
    }
    if let Some(album) = &song.album {
        menu = menu.item(open("song.goToAlbum", "album", Page::Album { id: album.to_string() }));
    }
    if !is_many {
        menu = menu.item(open("song.editSongTags", "edit", Page::SongTags { id: id.clone() }));
        if let Some(path) = song.path.clone() {
            let path = path.to_string_lossy().into_owned();
            menu = menu.item(item(
                words.t("song.reparseSong"),
                "sync",
                Box::new(move |parts, _, cx| {
                    if let Some(live) = parts.live(cx) {
                        live.reparse(path.clone());
                    }
                }),
            ));
        }
        menu = menu.line().item(block(song, words, parts));
        if bar.is_smart && !bar.preferences.hides_steering {
            menu = steering(menu.line(), song, bar.song.as_ref().is_some_and(|now| now.id == id), words, parts);
        }
    }
    menu.item(item(
        words.t("song.delete"),
        "delete",
        Box::new(move |parts, window, cx| {
            delete_songs::ask(chosen.clone(), parts, window, cx);
            parts.selection.update(cx, |selection, cx| selection.clear(cx));
        }),
    ))
}

/// `chosen`: how many songs the menu is for, when it is for the chosen ones.
fn head(song: &SongItem, chosen: Option<usize>, parts: &Parts, window: &Window, words: &Words) -> MenuHead {
    if let Some(count) = chosen {
        return MenuHead {
            title: words.count("song.selectedSongCount", count),
            subtitle: SharedString::default(),
            second: None,
            picture: parts.covers.stock(Stock::Song, css(36.0), window).map(Into::into),
            is_round: false,
        };
    }
    MenuHead {
        title: song.title.clone(),
        subtitle: match song.artists.as_slice() {
            [] => words.t("common.unknownArtist"),
            artists => artists.join(", ").into(),
        },
        second: None,
        picture: parts.covers.cover(song.cover.as_deref(), Stock::Song, css(36.0), window).map(Into::into),
        is_round: false,
    }
}

/// Into the blacklist, or out of it. What was chosen is chosen no longer.
fn block(song: &SongItem, words: &Words, parts: &Parts) -> MenuItem {
    let (id, title, parts) = (song.id.to_string(), song.title.to_string(), parts.clone());
    if song.is_blocked {
        return MenuItem::new(words.t("song.deblacklist"), move |_, cx| {
            if let Some(live) = parts.live(cx) {
                live.block(vec![id.clone()], false);
            }
            parts.selection.update(cx, |selection, cx| selection.clear(cx));
        })
        .icon("settings_backup_restore");
    }
    MenuItem::new(words.count("song.blacklistSong", 1), move |window, cx| {
        block_songs::ask(id.clone(), &title, &parts, window, cx);
        parts.selection.update(cx, |selection, cx| selection.clear(cx));
    })
    .icon("block")
}

/// What steers Smart Shuffle by this song.
fn steering(menu: Menu, song: &SongItem, is_current: bool, words: &Words, parts: &Parts) -> Menu {
    let steer = |words: SharedString, icon: &'static str, act: Steer| {
        let parts = parts.clone();
        MenuItem::new(words, move |_, cx| {
            parts.deck.read(cx).press(Press::Steer(act.clone()));
            let mut notice = Notice::new("smartShuffleSteered", cx.global::<Words>().t("smartShuffle.steeringApplied"));
            notice.duration = Some(Duration::from_secs(4));
            parts.tell(notice, cx);
        })
        .icon(icon)
    };
    let (id, title) = (song.id.to_string(), song.title.to_string());
    let less = song.artists.first().map(|artist| {
        let said = words.with("smartShuffle.lessArtist", &Options::new().text("artist", artist.to_string()));
        steer(said, "trending_down", Steer::LessArtist(artist.to_string()))
    });
    let more = Steer::MoreLike { song: id.clone(), title: title.clone() };
    let not_now =
        (!is_current).then(|| steer(words.t("smartShuffle.notNow"), "schedule", Steer::NotNow { song: id, title }));
    menu.items(less).item(steer(words.t("smartShuffle.moreLike"), "trending_up", more)).items(not_now)
}
