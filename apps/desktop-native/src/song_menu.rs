//! A song's context menu (`CurrentlyPlayingSongInfoContainer.tsx`, `SongsPage/Song.tsx`,
//! `other/versionMenu.tsx`): its versions, its file, its pages, taking it out of the library.

use std::path::{Path, PathBuf};
use std::time::Duration;

use gpui_kit::{App, SharedString, Window};
use nemora_app::notices::{Message, Notice};
use nemora_app::sound::{Owner, Sound};
use nemora_app::version_menu::{self, Act, Item};
use nemora_i18n::Options;
use nemora_shell::native::Native;
use nemora_shell::{Host, tags_cmd};

use crate::covers::Stock;
use crate::css::css;
use crate::data::NowPlaying;
use crate::drag;
use crate::layers::{Menu, MenuHead, MenuItem, Prompts};
use crate::navigation::Page;
use crate::parts::Parts;
use crate::prompts::{add_to_playlists, block_songs, delete_songs, rename_version};
use crate::sound_file::{self, SoundFile};
use crate::words::Words;

mod row;

pub use row::{Row, of_best_song, of_song};

/// What an item does.
type Do = Box<dyn Fn(&Parts, &mut Window, &mut App)>;

/// The menu of the song in the player.
pub fn of_playing(parts: &Parts, window: &Window, cx: &App) -> Option<Menu> {
    let bar = parts.deck.read(cx).bar();
    let song = bar.song.as_ref()?;
    let words = cx.global::<Words>();
    let picture = parts.covers.cover(song.cover.as_deref(), Stock::Song, css(40.0), window);
    let mut menu = Menu::new().head(MenuHead {
        title: song.title.clone().into(),
        subtitle: match song.artists.as_slice() {
            [] => words.t("common.unknownArtist"),
            artists => artists.join(", ").into(),
        },
        second: song.album.clone().map(SharedString::from),
        picture: picture.map(Into::into),
        is_round: false,
    });

    if bar.is_known {
        let songs = vec![song.id.clone()];
        let add = {
            let parts = parts.clone();
            MenuItem::new(words.t("song.addToPlaylists"), move |window, cx| {
                add_to_playlists::open(songs.clone(), &parts, window, cx);
            })
        };
        let version = bar.sound.playing().filter(|playing| matches!(playing.owner, Owner::Version(_)));
        let version = version.map(|playing| (playing.name.as_str(), &playing.sound));
        let items = version_menu::items(&song.id, version, &song.id, &bar.sound, words.catalog());
        menu = versions(menu, items, &song.id, &song.title, parts).item(add.icon("playlist_add")).line();
    }
    let item = |key: &str, icon: &'static str, act: Do| {
        let parts = parts.clone();
        MenuItem::new(words.t(key), move |window, cx| act(&parts, window, cx)).icon(icon)
    };
    let open = |page: Page| -> Do { Box::new(move |parts, _, cx| parts.open(page.clone(), cx)) };
    if let Some(path) = song.path.clone() {
        let file = path.clone();
        menu = menu.item(item("song.showInFileExplorer", "folder_open", Box::new(move |_, _, _| reveal(&path))));
        menu = menu.item(drag_out(file, song.cover.clone(), words));
    }
    if bar.is_known {
        menu = menu.item(item("common.info", "info", open(Page::Song { id: song.id.clone() })));
        if let Some(album) = song.album.clone() {
            menu = menu.item(item("song.goToAlbum", "album", open(Page::Album { id: album })));
        }
        menu = menu.item(item("song.editSongTags", "edit", open(Page::SongTags { id: song.id.clone() })));
    }
    if song.cover.is_some() {
        let song = song.clone();
        menu =
            menu.item(item("common.saveArtwork", "image", Box::new(move |parts, _, cx| save_cover(&song, parts, cx))));
    }
    if !bar.is_known {
        return Some(menu);
    }
    let (id, title) = (song.id.clone(), song.title.clone());
    let block: MenuItem = if song.is_blocked {
        item(
            "song.deblacklist",
            "settings_backup_restore",
            Box::new(move |parts, _, cx| {
                if let Some(live) = parts.live(cx) {
                    live.block(vec![id.clone()], false);
                }
            }),
        )
    } else {
        let words = words.count("song.blacklistSong", 1);
        let parts = parts.clone();
        MenuItem::new(words, move |window, cx| block_songs::ask(id.clone(), &title, &parts, window, cx)).icon("block")
    };
    let id = song.id.clone();
    let delete = item(
        "song.delete",
        "delete",
        Box::new(move |parts, window, cx| delete_songs::ask(vec![id.clone()], parts, window, cx)),
    );
    Some(menu.line().item(block).item(delete))
}

/// The versions' items, as the core lists them; what cannot be done now is left out.
fn versions(menu: Menu, items: Vec<Item>, song: &str, title: &str, parts: &Parts) -> Menu {
    items.into_iter().fold(menu, |menu, item| match item {
        Item::Entry { is_disabled: true, .. } => menu,
        Item::Entry { label, icon, act, .. } => {
            let (song, title, parts) = (song.to_owned(), title.to_owned(), parts.clone());
            let entry = MenuItem::new(label, move |window, cx| version(act.clone(), &song, &title, &parts, window, cx));
            menu.item(match icon {
                Some(icon) => entry.icon(icon),
                None => entry,
            })
        }
        Item::Menu { label, icon, items } => {
            menu.item(MenuItem::submenu(label, versions(Menu::new(), items, song, title, parts)).icon(icon))
        }
        Item::Line => menu.line(),
    })
}

fn version(act: Act, song: &str, title: &str, parts: &Parts, window: &mut Window, cx: &mut App) {
    match act {
        Act::ChangeSound => parts.sound_panel.update(cx, |panel, cx| panel.set_open(true, cx)),
        Act::Rename(id) => Prompts::show(rename_version::prompt(id, title, parts, window, cx), window, cx),
        Act::Save { name, format } => {
            let sound: Option<Sound> = None;
            let file = SoundFile { song: song.to_owned(), title: title.to_owned(), name, sound, format };
            sound_file::save(file, &parts.deck, &parts.notices, window, cx);
        }
        act => {
            if let Some(live) = parts.live(cx) {
                live.version(song.to_owned(), act);
            }
        }
    }
}

/// A handle to drag the song's file out of the window by.
fn drag_out(file: PathBuf, cover: Option<PathBuf>, words: &Words) -> MenuItem {
    MenuItem::handle(words.t("song.dragOutFile"), move |window, cx| {
        drag::hand_over(vec![file.clone()], cover.clone(), window, cx);
    })
    .icon("drag_indicator")
}

fn reveal(path: &Path) {
    let path = path.to_string_lossy().into_owned();
    if let Err(error) = nemora_shell::shellops::reveal_song_in_file_explorer(path) {
        log::warn!("show the song's file: {error}");
    }
}

/// The song's picture as its file holds it, where the user says.
fn save_cover(song: &NowPlaying, parts: &Parts, cx: &mut App) {
    let Some(cover) = song.cover.clone() else { return };
    save_picture(&song.title, parts, cx, move |host, to| {
        let [cover, to] = [&cover, to].map(|path| path.to_string_lossy().into_owned());
        tags_cmd::artwork_save(host.app(), cover, to).map_err(|error| error.to_string())
    });
}

/// Asks where to save the picture of `title`, does it with `save` and says what came of it.
pub fn save_picture(
    title: &str,
    parts: &Parts,
    cx: &mut App,
    save: impl FnOnce(&Native, &Path) -> Result<(), String> + Send + 'static,
) {
    let proposed = nemora_app::sound::without_refused(&format!("{title} song artwork")).replace(' ', "_");
    let asked = cx.prompt_for_new_path(Path::new(""), Some(&(proposed + ".jpg")));
    let parts = parts.clone();
    cx.spawn(async move |cx| {
        let code = match asked.await {
            Ok(Ok(Some(to))) => {
                let saved = cx.update(|cx| {
                    parts.live(cx).map(|live| live.work("save a picture", cx, move |host| save(host, &to)))
                });
                let Some(saved) = saved else { return };
                if saved.await.is_ok() { "ARTWORK_SAVED" } else { "ARTWORK_SAVE_FAILED" }
            }
            _ => "DESTINATION_NOT_SELECTED",
        };
        cx.update(|cx| {
            parts.notices.update(cx, |board, cx| board.message(Message { code: code.to_owned(), data: None }, cx));
        });
    })
    .detach();
}

/// Says that a song is in the blacklist now.
pub fn told_blocked(title: &str, words: &Words) -> Notice {
    let said = words.with("notifications.songBlacklisted", &Options::new().text("title", title));
    let mut notice = Notice::new(format!("{title}Blacklisted"), said).icon("block");
    notice.duration = Some(Duration::from_secs(5));
    notice
}
