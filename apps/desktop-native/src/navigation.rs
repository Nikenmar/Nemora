//! The pages and the way through them: what `App.tsx` keeps as `navigationHistory`
//! (`changeCurrentActivePage`, `updatePageHistoryIndex`, `updateCurrentlyActivePageData`).

use std::sync::Arc;

use gpui_kit::{Context, EventEmitter};
use nemora_app::lyrics::SongLyrics;
use serde_json::Value;

/// A page with what it shows (`PageTitles` and its `PageData`).
#[derive(Debug, Clone, PartialEq)]
pub enum Page {
    Home,
    Songs,
    Artists,
    Albums,
    Genres,
    Folders,
    Playlists,
    Tierlists,
    Stats,
    TasteMap,
    Search {
        keyword: String,
    },
    AllSearchResults {
        keyword: String,
        /// The kind of results the page lists, by the view's name.
        filter: String,
    },
    Lyrics,
    Queue,
    Settings {
        /// The section to scroll to (`scrollToId`), without its `#`.
        section: Option<String>,
    },
    Song {
        id: String,
    },
    Artist {
        id: String,
    },
    Album {
        id: String,
    },
    Genre {
        id: String,
    },
    Playlist {
        id: String,
    },
    Folder {
        path: String,
    },
    SmartList {
        id: String,
    },
    SongTags {
        id: String,
    },
    LyricsEditor {
        /// The song they are for.
        id: String,
        /// The lyrics to begin with; none for those the library keeps.
        lyrics: Option<Arc<SongLyrics>>,
    },
    Tierlist {
        id: String,
    },
}

impl Page {
    /// A page by the view's title and data, as settings and agents name it. `None` for a page that
    /// is not there or lacks what it needs.
    pub fn from_view(title: &str, data: Option<&Value>) -> Option<Self> {
        let text = |key: &str| data.and_then(|data| data.get(key)).and_then(Value::as_str).map(str::to_owned);
        Some(match title {
            "Home" => Page::Home,
            "Songs" => Page::Songs,
            "Artists" => Page::Artists,
            "Albums" => Page::Albums,
            "Genres" => Page::Genres,
            "Folders" => Page::Folders,
            "Playlists" => Page::Playlists,
            "Tierlists" => Page::Tierlists,
            "Stats" => Page::Stats,
            "TasteMap" => Page::TasteMap,
            "Search" => Page::Search { keyword: text("keyword").unwrap_or_default() },
            "AllSearchResults" => Page::AllSearchResults {
                keyword: text("searchQuery")?,
                filter: text("searchFilter").unwrap_or_else(|| "All".to_owned()),
            },
            "Lyrics" => Page::Lyrics,
            "CurrentQueue" => Page::Queue,
            "Settings" => {
                Page::Settings { section: text("scrollToId").map(|id| id.trim_start_matches('#').to_owned()) }
            }
            "SongInfo" => Page::Song { id: text("songId")? },
            "ArtistInfo" => Page::Artist { id: text("artistId")? },
            "AlbumInfo" => Page::Album { id: text("albumId")? },
            "GenreInfo" => Page::Genre { id: text("genreId")? },
            "PlaylistInfo" => Page::Playlist { id: text("playlistId")? },
            "MusicFolderInfo" => Page::Folder { path: text("folderPath")? },
            "SmartList" => Page::SmartList { id: text("list").unwrap_or_else(|| "mix".to_owned()) },
            "SongTagsEditor" => Page::SongTags { id: text("songId")? },
            "TierlistEditor" => Page::Tierlist { id: text("tierlistId")? },
            "LyricsEditor" => Page::LyricsEditor { id: text("songId")?, lyrics: None },
            _ => return None,
        })
    }
}

impl Page {
    /// Whether the page rises as a whole when it opens (`appear-from-bottom` on its container).
    pub fn rises(&self) -> bool {
        !matches!(
            self,
            Page::Home
                | Page::Playlist { .. }
                | Page::Search { .. }
                | Page::AllSearchResults { .. }
                | Page::Settings { .. }
                | Page::SmartList { .. }
                | Page::Tierlist { .. }
        )
    }
}

/// A page passed on the way. Its number is never another stop's, so what the window keeps of the
/// page (how far it is scrolled, its filter) is found again on the way back.
#[derive(Debug, Clone, PartialEq)]
struct Stop {
    page: Page,
    id: u64,
}

/// Where the last step led, which the page's transition follows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    Forward,
    Back,
}

/// The pages passed so far and the one that is open. Whoever draws it observes the entity.
#[derive(Debug, Clone)]
pub struct Navigation {
    stops: Vec<Stop>,
    current: usize,
    step: Step,
    /// The number of the next stop.
    next: u64,
    /// The open page takes the whole window.
    is_spread: bool,
}

/// A page was asked for that is open already.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AlreadyOpen;

impl EventEmitter<AlreadyOpen> for Navigation {}

impl Navigation {
    pub fn new(start: Page) -> Self {
        Self { stops: vec![Stop { page: start, id: 0 }], current: 0, step: Step::Forward, next: 1, is_spread: false }
    }

    pub fn page(&self) -> &Page {
        &self.stops[self.current].page
    }

    /// The number of the stop that is open.
    pub fn stop(&self) -> u64 {
        self.stops[self.current].id
    }

    /// The numbers of every stop on the way.
    pub fn stops(&self) -> impl Iterator<Item = u64> {
        self.stops.iter().map(|stop| stop.id)
    }

    pub fn step(&self) -> Step {
        self.step
    }

    /// Whether the open page takes the whole window.
    pub fn is_spread(&self) -> bool {
        self.is_spread
    }

    /// Gives the open page the whole window, or takes it back; any step on the way does that too.
    pub fn spread(&mut self, is_spread: bool, cx: &mut Context<Self>) {
        self.is_spread = is_spread;
        cx.notify();
    }

    pub fn can_go_back(&self) -> bool {
        self.current > 0
    }

    pub fn can_go_forward(&self) -> bool {
        self.current + 1 < self.stops.len()
    }

    /// Opens a page after the one that is open; the pages ahead are forgotten. The open page is not
    /// opened again: whoever subscribes hears [`AlreadyOpen`].
    pub fn open(&mut self, page: Page, cx: &mut Context<Self>) {
        if self.go_to(page) {
            cx.notify();
        } else {
            cx.emit(AlreadyOpen);
        }
    }

    /// Changes what the open page shows without a step of its own (the search's words).
    pub fn replace(&mut self, page: Page, cx: &mut Context<Self>) {
        self.stops[self.current].page = page;
        cx.notify();
    }

    /// What the page `gone` was of is there no more: wherever the way leads to it, it leads to `by`.
    pub fn supersede(&mut self, gone: &Page, by: &Page, cx: &mut Context<Self>) {
        if self.stops.iter().all(|stop| stop.page != *gone) {
            return;
        }
        for at in 0..self.stops.len() {
            if self.stops[at].page == *gone {
                self.stops[at] = Stop { page: by.clone(), id: self.take_number() };
            }
        }
        // Two stops in a row at one page are one.
        let mut at = 1;
        while at < self.stops.len() {
            if self.stops[at].page == self.stops[at - 1].page {
                self.stops.remove(at);
                self.current -= usize::from(self.current >= at);
            } else {
                at += 1;
            }
        }
        cx.notify();
    }

    pub fn back(&mut self, cx: &mut Context<Self>) {
        if self.can_go_back() {
            self.is_spread = false;
            (self.current, self.step) = (self.current - 1, Step::Back);
            cx.notify();
        }
    }

    pub fn forward(&mut self, cx: &mut Context<Self>) {
        if self.can_go_forward() {
            self.is_spread = false;
            (self.current, self.step) = (self.current + 1, Step::Forward);
            cx.notify();
        }
    }

    /// Home, with the way there forgotten.
    pub fn home(&mut self, cx: &mut Context<Self>) {
        let id = self.take_number();
        self.is_spread = false;
        (self.stops, self.current, self.step) = (vec![Stop { page: Page::Home, id }], 0, Step::Back);
        cx.notify();
    }

    /// What the player's Lyrics and queue buttons do: open the page, or leave it for the one it was
    /// opened from (Home when there is none).
    pub fn toggle(&mut self, page: Page, cx: &mut Context<Self>) {
        if *self.page() != page {
            self.open(page, cx);
        } else if self.can_go_back() {
            self.back(cx);
        } else {
            self.open(Page::Home, cx);
        }
    }

    fn go_to(&mut self, page: Page) -> bool {
        if *self.page() == page {
            return false;
        }
        self.is_spread = false;
        self.stops.truncate(self.current + 1);
        let id = self.take_number();
        self.stops.push(Stop { page, id });
        self.current += 1;
        self.step = Step::Forward;
        true
    }

    fn take_number(&mut self) -> u64 {
        self.next += 1;
        self.next - 1
    }
}

#[cfg(test)]
mod tests {
    use gpui_kit::{AppContext, TestAppContext};
    use serde_json::json;

    use super::*;

    fn album(id: &str) -> Page {
        Page::Album { id: id.to_owned() }
    }

    #[gpui_kit::test]
    fn a_new_page_forgets_the_pages_ahead(cx: &mut TestAppContext) {
        let navigation = cx.new(|_| Navigation::new(Page::Home));
        navigation.update(cx, |n, cx| {
            assert!(!n.can_go_back() && !n.can_go_forward());
            n.open(Page::Songs, cx);
            let songs = n.stop();
            n.open(album("a"), cx);
            let ahead = n.stop();
            assert_ne!(ahead, songs);
            n.back(cx);
            assert_eq!((n.page(), n.stop(), n.step()), (&Page::Songs, songs, Step::Back));
            assert!(n.can_go_forward());
            n.open(Page::Artists, cx);
            assert!(!n.can_go_forward());
            assert!(n.stops().all(|stop| stop != ahead));
            n.forward(cx);
            assert_eq!(n.page(), &Page::Artists);
        });
    }

    #[gpui_kit::test]
    fn the_open_page_is_not_opened_again(cx: &mut TestAppContext) {
        let navigation = cx.new(|_| Navigation::new(Page::Songs));
        let mut asked_again = cx.events::<AlreadyOpen, _>(&navigation);
        navigation.update(cx, |n, cx| {
            n.open(Page::Songs, cx);
            assert!(!n.can_go_back());
            n.open(album("a"), cx);
            n.open(album("a"), cx);
            n.open(album("b"), cx);
            n.back(cx);
            n.back(cx);
            assert_eq!(n.page(), &Page::Songs);
        });
        assert_eq!(asked_again.try_recv(), Ok(AlreadyOpen));
        assert_eq!(asked_again.try_recv(), Ok(AlreadyOpen));
        assert!(asked_again.try_recv().is_err());
    }

    #[gpui_kit::test]
    fn a_page_of_what_is_gone_gives_way_to_another(cx: &mut TestAppContext) {
        let navigation = cx.new(|_| Navigation::new(Page::Songs));
        navigation.update(cx, |n, cx| {
            n.open(album("a"), cx);
            n.open(album("b"), cx);
            let b = n.stop();
            // It is passed over on the way back.
            n.supersede(&album("a"), &album("c"), cx);
            assert_eq!((n.page(), n.stop()), (&album("b"), b));
            n.supersede(&album("c"), &Page::Songs, cx);
            assert_eq!((n.page(), n.stop()), (&album("b"), b));
            // The open one is a page of its own, not the old one with another name.
            n.supersede(&album("b"), &album("d"), cx);
            assert_eq!(n.page(), &album("d"));
            assert_ne!(n.stop(), b);
            n.supersede(&album("nowhere"), &Page::Home, cx);
            // Beside the page that takes its place it is not a step of its own.
            n.supersede(&album("d"), &Page::Songs, cx);
            assert_eq!(n.page(), &Page::Songs);
            assert!(!n.can_go_back() && !n.can_go_forward());
        });
    }

    #[gpui_kit::test]
    fn a_toggled_page_leads_back_to_where_it_was_opened(cx: &mut TestAppContext) {
        let navigation = cx.new(|_| Navigation::new(Page::Songs));
        navigation.update(cx, |n, cx| {
            n.toggle(Page::Lyrics, cx);
            assert_eq!(n.page(), &Page::Lyrics);
            n.toggle(Page::Lyrics, cx);
            assert_eq!(n.page(), &Page::Songs);
        });
        let navigation = cx.new(|_| Navigation::new(Page::Queue));
        navigation.update(cx, |n, cx| {
            n.toggle(Page::Queue, cx);
            assert_eq!(n.page(), &Page::Home);
            n.home(cx);
            assert!(!n.can_go_back());
        });
    }

    #[test]
    fn pages_are_found_by_the_views_names() {
        assert_eq!(Page::from_view("CurrentQueue", None), Some(Page::Queue));
        assert_eq!(Page::from_view("AlbumInfo", Some(&json!({ "albumId": "x" }))), Some(album("x")));
        assert_eq!(Page::from_view("AlbumInfo", None), None);
        assert_eq!(
            Page::from_view("Settings", Some(&json!({ "scrollToId": "#equalizer" }))),
            Some(Page::Settings { section: Some("equalizer".to_owned()) })
        );
        assert_eq!(Page::from_view("Nowhere", None), None);
    }
}
