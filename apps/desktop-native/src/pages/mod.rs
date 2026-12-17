//! The pages the window opens (docs/gpui/05-ui-port.md, U3 to U5). A page is made when its stop on
//! the way is first shown and kept with it ([`crate::navigation`]), so going back finds it as it was.

use std::rc::Rc;

use gpui_kit::*;

use crate::layers::{Menu, MenuItem};
use crate::navigation::Page;
use crate::parts::Parts;
use crate::primitives::EmptyState;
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
}

impl Opened {
    fn new<V: PageView>(view: Entity<V>) -> Self {
        let select = view.clone();
        Self { view: view.into(), select_all: Rc::new(move |cx| select.update(cx, V::select_all)) }
    }
}

pub fn open(page: &Page, parts: &Parts, cx: &mut App) -> Opened {
    match page {
        Page::Artist { id } => return Opened::new(cx.new(|cx| ArtistPage::new(id, parts, cx))),
        Page::Folder { path } => return Opened::new(cx.new(|cx| FolderPage::new(path, parts, cx))),
        Page::Search { keyword } => return Opened::new(cx.new(|cx| SearchPage::new(keyword, parts, cx))),
        Page::AllSearchResults { keyword, filter } => {
            return Opened::new(cx.new(|cx| ResultsPage::new(keyword, filter, parts, cx)));
        }
        Page::Song { id } => return Opened::new(cx.new(|cx| SongPage::new(id, parts, cx))),
        Page::SongTags { id } => return Opened::new(cx.new(|cx| TagsPage::new(id, parts, cx))),
        Page::Settings { section } => {
            return Opened::new(cx.new(|cx| SettingsPage::new(section.as_deref(), parts, cx)));
        }
        Page::SmartList { id } => return Opened::new(cx.new(|cx| SmartListPage::new(id, parts, cx))),
        Page::LyricsEditor { id, lyrics } => {
            return Opened::new(cx.new(|cx| LyricsEditorPage::new(id, lyrics.clone(), parts, cx)));
        }
        Page::Tierlist { id } => return Opened::new(cx.new(|cx| TierlistPage::new(id, parts, cx))),
        Page::Album { id } => return collection(Kind::Albums, id, parts, cx),
        Page::Genre { id } => return collection(Kind::Genres, id, parts, cx),
        Page::Playlist { id } => return collection(Kind::Playlists, id, parts, cx),
        _ => {}
    }
    let mut catalog = |kind| Opened::new(cx.new(|cx| CatalogPage::new(kind, parts, cx)));
    match page {
        Page::Home => Opened::new(cx.new(|cx| HomePage::new(parts, cx))),
        Page::Queue => Opened::new(cx.new(|cx| QueuePage::new(parts, cx))),
        Page::Lyrics => Opened::new(cx.new(|cx| LyricsPage::new(parts, cx))),
        Page::Folders => Opened::new(cx.new(|cx| FoldersPage::new(parts, cx))),
        Page::Tierlists => Opened::new(cx.new(|cx| TierlistsPage::new(parts, cx))),
        Page::Songs => Opened::new(cx.new(|cx| SongsPage::new(parts, cx))),
        Page::Stats => Opened::new(cx.new(|cx| StatsPage::new(parts, cx))),
        Page::Artists => catalog(Kind::Artists),
        Page::Albums => catalog(Kind::Albums),
        Page::Genres => catalog(Kind::Genres),
        Page::Playlists => catalog(Kind::Playlists),
        // The other pages come with the library (docs/gpui/05-ui-port.md, U3 to U5).
        page => Opened::new(cx.new(|_| Unported(format!("{page:?}").into()))),
    }
}

fn collection(kind: Kind, id: &str, parts: &Parts, cx: &mut App) -> Opened {
    Opened::new(cx.new(|cx| CollectionPage::new(kind, id, parts, cx)))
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

struct Unported(SharedString);

impl PageView for Unported {}

impl Render for Unported {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        EmptyState::new("construction", self.0.clone())
    }
}
