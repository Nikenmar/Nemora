//! The pages the window opens. A page is made when its stop on
//! the way is first shown and kept with it ([`crate::navigation`]), so going back finds it as it was.

use std::rc::Rc;

use gpui_kit::*;

use crate::layers::{Menu, MenuItem};
use crate::navigation::Page;
use crate::parts::Parts;
use crate::selection::Kind;
use crate::words::Words;

mod about;
mod artist;
mod catalog;
mod collection;
mod folder;
mod folders;
pub mod home;
mod lyrics;
mod lyrics_editor;
mod order;
mod queue;
mod results;
mod search;
mod settings;
mod smart_list;
mod song;
mod songs;
mod stats;
mod suggestions;
mod tags;
mod tastemap;
mod tierlist;
mod tierlists;

use artist::ArtistPage;
use catalog::CatalogPage;
use collection::CollectionPage;
use folder::FolderPage;
use folders::FoldersPage;
use home::HomePage;
use lyrics::LyricsPage;
use lyrics_editor::LyricsEditorPage;
use queue::QueuePage;
use results::ResultsPage;
use search::SearchPage;
use settings::SettingsPage;
use smart_list::SmartListPage;
use song::SongPage;
use songs::SongsPage;
use stats::StatsPage;
use tags::TagsPage;
use tastemap::TasteMapPage;
use tierlist::TierlistPage;
use tierlists::TierlistsPage;

/// What the window asks of any page.
trait PageView: Render {
    /// Ctrl+A.
    fn select_all(&mut self, _: &mut Context<Self>)
    where
        Self: Sized,
    {
    }
}

/// A page that is open, or was and is kept.
pub struct Opened {
    pub view: AnyView,
    pub select_all: Rc<dyn Fn(&mut App)>,
    /// The day of a page that shows what is picked for a day. On another day it opens anew.
    day: Option<String>,
}

impl Opened {
    fn new<V: PageView>(view: Entity<V>) -> Self {
        let select = view.clone();
        Self { view: view.into(), select_all: Rc::new(move |cx| select.update(cx, V::select_all)), day: None }
    }

    /// The page shows what is picked for today.
    fn of_today(self) -> Self {
        Self { day: Some(nemora_shell::clock::local_day()), ..self }
    }

    /// Whether what the page shows was picked for another day than `today`.
    pub fn is_of_another_day(&self, today: &str) -> bool {
        self.day.as_ref().is_some_and(|day| day != today)
    }
}

pub fn open(page: &Page, parts: &Parts, cx: &mut App) -> Opened {
    let catalog = |kind, cx: &mut App| Opened::new(cx.new(|cx| CatalogPage::new(kind, parts, cx)));
    let collection = |kind, id, cx: &mut App| Opened::new(cx.new(|cx| CollectionPage::new(kind, id, parts, cx)));
    match page {
        Page::Home => Opened::new(cx.new(|cx| HomePage::new(parts, cx))).of_today(),
        Page::Songs => Opened::new(cx.new(|cx| SongsPage::new(parts, cx))),
        Page::Artists => catalog(Kind::Artists, cx),
        Page::Albums => catalog(Kind::Albums, cx),
        Page::Genres => catalog(Kind::Genres, cx),
        Page::Folders => Opened::new(cx.new(|cx| FoldersPage::new(parts, cx))),
        Page::Playlists => catalog(Kind::Playlists, cx).of_today(),
        Page::Tierlists => Opened::new(cx.new(|cx| TierlistsPage::new(parts, cx))),
        Page::Stats => Opened::new(cx.new(|cx| StatsPage::new(parts, cx))),
        Page::TasteMap => Opened::new(cx.new(|cx| TasteMapPage::new(parts, cx))),
        Page::Search { keyword } => Opened::new(cx.new(|cx| SearchPage::new(keyword, parts, cx))),
        Page::AllSearchResults { keyword, filter } => {
            Opened::new(cx.new(|cx| ResultsPage::new(keyword, filter, parts, cx)))
        }
        Page::Lyrics => Opened::new(cx.new(|cx| LyricsPage::new(parts, cx))),
        Page::Queue => Opened::new(cx.new(|cx| QueuePage::new(parts, cx))),
        Page::Settings { section } => Opened::new(cx.new(|cx| SettingsPage::new(section.as_deref(), parts, cx))),
        Page::Song { id } => Opened::new(cx.new(|cx| SongPage::new(id, parts, cx))),
        Page::Artist { id } => Opened::new(cx.new(|cx| ArtistPage::new(id, parts, cx))),
        Page::Album { id } => collection(Kind::Albums, id, cx),
        Page::Genre { id } => collection(Kind::Genres, id, cx),
        Page::Playlist { id } if id == "Rediscover" => collection(Kind::Playlists, id, cx).of_today(),
        Page::Playlist { id } => collection(Kind::Playlists, id, cx),
        Page::Folder { path } => Opened::new(cx.new(|cx| FolderPage::new(path, parts, cx))),
        Page::SmartList { id } => Opened::new(cx.new(|cx| SmartListPage::new(id, parts, cx))),
        Page::SongTags { id } => Opened::new(cx.new(|cx| TagsPage::new(id, parts, cx))),
        Page::LyricsEditor { id, lyrics } => {
            Opened::new(cx.new(|cx| LyricsEditorPage::new(id, lyrics.clone(), parts, cx)))
        }
        Page::Tierlist { id } => Opened::new(cx.new(|cx| TierlistPage::new(id, parts, cx))),
    }
}

/// The menu that looks through the music folders again.
fn resync(parts: &Parts, cx: &App) -> Menu {
    let parts = parts.clone();
    let rescan = MenuItem::new(cx.global::<Words>().t("settingsPage.resyncLibrary"), move |_, cx| {
        if let Some(live) = parts.live(cx) {
            live.rescan();
        }
    });
    Menu::new().item(rescan.icon("sync"))
}
