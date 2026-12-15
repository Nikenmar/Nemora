//! `HomePage.tsx`. So far its frame: the welcome of an empty library and the newest songs. What else
//! stands on it comes in U4 (docs/gpui/05-ui-port.md).

use gpui_kit::*;

use super::PageView;
use crate::css::{ZOOM, css, tw};
use crate::navigation::Page;
use crate::parts::Parts;
use crate::primitives::scrollbar::{ROOM, Scroller};
use crate::primitives::{Button, Pulse, Size, Variant, skeleton_tiles, text};
use crate::shelf::{self, Changed};
use crate::shell;
use crate::song_list::{Plays, SongList};
use crate::songs;
use crate::theme::Tokens;
use crate::welcome::Welcome;
use crate::words::Words;

/// The most columns the newest songs stand in, and their rows.
const COLUMNS: usize = 3;
const ROWS: usize = 3;
/// The order of the songs page that shows them all.
const NEWEST: &str = "dateAddedAscending";

pub struct HomePage {
    parts: Parts,
    newest: Entity<SongList>,
    is_stale: bool,
    is_read: bool,
    reading: Task<()>,
    scroll: Scroller,
}

impl HomePage {
    pub fn new(parts: &Parts, cx: &mut Context<Self>) -> Self {
        cx.subscribe(&parts.shelf, |page, _, Changed(batch), cx| {
            if batch.songs_structural || batch.song_likes || batch.blacklist {
                page.is_stale = true;
                cx.notify();
            }
        })
        .detach();
        Self {
            newest: cx.new(|cx| SongList::new(parts, Plays::Song, cx).in_columns()),
            is_stale: true,
            is_read: false,
            reading: Task::ready(()),
            scroll: Scroller::default(),
            parts: parts.clone(),
        }
    }

    fn read(&mut self, cx: &mut Context<Self>) {
        self.is_stale = false;
        let shelf = self.parts.shelf.clone();
        self.reading = shelf::ask(
            self,
            &shelf,
            cx,
            |reader| songs::first(reader, NEWEST, COLUMNS * ROWS),
            |page, songs, cx| {
                match songs {
                    Ok(songs) => {
                        page.newest.update(cx, |list, cx| list.show(songs, cx));
                        page.is_read = true;
                    }
                    Err(error) => log::warn!("the newest songs: {error}"),
                }
                cx.notify();
            },
        );
    }

    /// `RecentlyAddedSongs.tsx`.
    fn recently_added(&self, cx: &App) -> Div {
        let (t, words, parts) = (cx.global::<Tokens>(), cx.global::<Words>(), self.parts.clone());
        let all = Button::new("newest-all")
            .label(words.t("common.showAll"))
            .tooltip(words.t("homePage.openSongsWithNewestSortOption"))
            .variant(Variant::Ghost)
            .size(Size::Small)
            .on_click(move |_, _, cx| {
                parts.set_sort("songsPage", NEWEST, cx);
                parts.open(Page::Songs, cx);
            });
        let title = text(words.t("homePage.recentlyAddedSongs"), 20.0, 26.0, 600.0, t.ink);
        div()
            .pb(tw(8.0))
            .pr(tw(4.0))
            .child(div().mb(tw(3.0)).flex().items_center().justify_between().child(title).child(all))
            .child(self.newest.clone())
    }
}

impl PageView for HomePage {
    fn select_all(&mut self, cx: &mut Context<Self>) {
        self.newest.update(cx, |list, cx| list.select_all(cx));
    }
}

/// The width of what stands on a page that keeps room for its scrollbar.
pub fn room(window: &Window) -> Pixels {
    shell::Size::of(window).page() - css(26.0) - tw(4.0) - px(ROOM)
}

impl Render for HomePage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.is_stale {
            self.read(cx);
        }
        let page = div().pl(css(26.0)).pr(tw(4.0) + px(ROOM)).pt(tw(5.0)).pb(tw(8.0));
        if !self.is_read {
            let tiles = skeleton_tiles(cx.global::<Tokens>(), 6, Pulse::REST);
            return div().size_full().child(page.child(div().pr(tw(4.0)).pt(tw(2.0)).child(tiles)));
        }
        if self.newest.read(cx).songs().is_empty() {
            return div().size_full().child(Welcome::new(&self.parts));
        }
        let width = f32::from(room(window)) / ZOOM;
        let columns = if width >= 1200.0 { COLUMNS } else { 1 + usize::from(width >= 600.0) };
        self.newest.update(cx, |list, cx| list.show_columns(columns, ROWS, cx));
        let content = page.child(self.recently_added(cx));
        div().size_full().child(self.scroll.show("home-scroll", content, cx))
    }
}
