//! `HomePage.tsx`: what played last and the mix of the day, what Nemora picks for the user, and the
//! shelves of the newest, the recent and the loved.

use std::collections::HashSet;

use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use nemora_app::events::HomeRefresh;

use super::PageView;
use crate::cards::Cards;
use crate::css::{ZOOM, css, tw};
use crate::navigation::Page;
use crate::parts::Parts;
use crate::primitives::scrollbar::{ROOM, Scroller};
use crate::primitives::{Button, EmptyState, Pulse, Size, Variant, skeleton_tiles, text};
use crate::selection::Kind;
use crate::shelf::{self, Changed, Reader};
use crate::shell;
use crate::song_list::{Plays, SongList};
use crate::songs::{self, ADDED_ORDER, SongItem};
use crate::theme::Tokens;
use crate::things::{self, Thing};
use crate::welcome::Welcome;
use crate::words::Words;

mod for_you;
mod today;

use for_you::ForYou;
use today::Today;

/// The order of the songs page that shows them all.
const NEWEST: &str = "dateAddedAscending";
/// The order of the loved songs.
const MOST_HEARD: &str = "allTimeMostListened";
/// How many songs of a shelf are read: more than the widest window shows.
const SHELF: usize = 40;

/// Songs of a playlist the application keeps, and who sings them.
/// A Home was shown in this session.
struct HomeSeen;

impl Global for HomeSeen {}

struct Shelf {
    songs: Entity<SongList>,
    artists: Entity<Cards>,
    reading: Task<()>,
}

type Read = (Vec<SongItem>, Vec<Thing>);

impl Shelf {
    fn new(parts: &Parts, cx: &mut Context<HomePage>) -> Self {
        Self {
            songs: cx.new(|cx| SongList::new(parts, Plays::Song, cx).in_tiles()),
            artists: cx.new(|cx| Cards::new(parts, Kind::Artists, cx)),
            reading: Task::ready(()),
        }
    }

    fn rise(&self, cx: &mut App) {
        self.songs.update(cx, |songs, _| songs.rise());
        self.artists.update(cx, |artists, _| artists.rise());
    }

    fn show(&self, (songs, artists): Read, cx: &mut Context<HomePage>) {
        self.songs.update(cx, |list, cx| list.show(songs, cx));
        self.artists.update(cx, |cards, cx| cards.show(artists, cx));
    }

    fn read(reader: &Reader, playlist: &str, sort: &str) -> Result<Read, String> {
        let mut ids = things::songs_of(reader, Kind::Playlists, &[playlist.to_owned()])?;
        if sort == ADDED_ORDER {
            // A few may be gone.
            ids.truncate(SHELF * 2);
        }
        let songs = songs::shelf(reader, &ids, sort, SHELF)?;
        let mut seen = HashSet::new();
        let names = songs.iter().flat_map(|song| &song.artists).filter(|name| seen.insert((*name).clone()));
        let names: Vec<String> = names.map(ToString::to_string).take(SHELF).collect();
        let artists = if names.is_empty() { Vec::new() } else { things::by_ids(reader, Kind::Artists, &names)? };
        Ok((songs, artists))
    }
}

pub struct HomePage {
    parts: Parts,
    today: Entity<Today>,
    for_you: Entity<ForYou>,
    newest: Entity<SongList>,
    recent: Shelf,
    loved: Shelf,
    /// What is to be read again before it is drawn.
    stale: HomeRefresh,
    is_read: bool,
    reading: Task<()>,
    scroll: Scroller,
}

impl HomePage {
    pub fn new(parts: &Parts, cx: &mut Context<Self>) -> Self {
        cx.subscribe(&parts.shelf, |page, _, Changed(batch), cx| {
            let refresh = batch.refreshes_home();
            page.stale.latest |= refresh.latest;
            page.stale.recent |= refresh.recent || refresh.recent_artists_only;
            page.stale.loved |= refresh.loved || refresh.loved_artists_only;
            cx.notify();
        })
        .detach();
        let for_you = cx.new(|cx| ForYou::new(parts, cx));
        let mut waits = true;
        cx.observe(&for_you, move |_, for_you, cx| {
            if waits && for_you.read(cx).is_read() {
                waits = false;
                cx.notify();
            }
        })
        .detach();
        let page = Self {
            today: cx.new(|cx| Today::new(parts, cx)),
            for_you,
            // The newest stand as the other shelves do, under their covers in a line (the user's
            // word, 2026-12-18; 3.0.5 has three columns of short cards).
            newest: cx.new(|cx| SongList::new(parts, Plays::Song, cx).in_tiles()),
            recent: Shelf::new(parts, cx),
            loved: Shelf::new(parts, cx),
            stale: HomeRefresh { latest: true, recent: true, loved: true, ..HomeRefresh::default() },
            is_read: false,
            reading: Task::ready(()),
            scroll: Scroller::default(),
            parts: parts.clone(),
        };
        // A13: the shelves of the first Home of a session rise in.
        if !cx.has_global::<HomeSeen>() {
            cx.set_global(HomeSeen);
            page.for_you.update(cx, |for_you, cx| for_you.rise(cx));
            page.newest.update(cx, |newest, _| newest.rise());
            page.recent.rise(cx);
            page.loved.rise(cx);
        }
        page
    }

    /// Reads what is stale; what is on screen stays there until then.
    fn read(&mut self, cx: &mut Context<Self>) {
        let stale = std::mem::take(&mut self.stale);
        let shelf = self.parts.shelf.clone();
        if stale.latest {
            self.reading = shelf::ask(
                self,
                &shelf,
                cx,
                |reader| songs::first(reader, NEWEST, SHELF),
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
        if stale.recent {
            self.recent.reading = shelf::ask(
                self,
                &shelf,
                cx,
                |reader| Shelf::read(reader, "History", ADDED_ORDER),
                |page, read, cx| match read {
                    Ok(read) => {
                        let last = read.0.first().cloned();
                        page.today.update(cx, |today, cx| today.show_last(last, cx));
                        page.recent.show(read, cx);
                        cx.notify();
                    }
                    Err(error) => log::warn!("the songs played last: {error}"),
                },
            );
        }
        if stale.loved {
            self.loved.reading = shelf::ask(
                self,
                &shelf,
                cx,
                |reader| Shelf::read(reader, "Favorites", MOST_HEARD),
                |page, read, cx| match read {
                    Ok(read) => {
                        page.loved.show(read, cx);
                        cx.notify();
                    }
                    Err(error) => log::warn!("the loved songs: {error}"),
                },
            );
        }
    }

    /// The button of a shelf that opens all there is, in this order.
    fn all(&self, id: &'static str, tip: &str, sort: &'static str, page: Page, cx: &App) -> Button {
        let (words, parts) = (cx.global::<Words>(), self.parts.clone());
        Button::new(id)
            .label(words.t("common.showAll"))
            .tooltip(words.t(tip))
            .variant(Variant::Ghost)
            .size(Size::Small)
            .on_click(move |_, _, cx| {
                parts.set_sort("songsPage", sort, cx);
                parts.open(page.clone(), cx);
            })
    }

    /// `RecentlyAddedSongs.tsx`, `RecentlyPlayedSongs.tsx`, `MostLovedSongs.tsx` and the artists of
    /// the last two, each with something on it.
    fn shelves(&self, room: &Room, cx: &mut Context<Self>) -> Vec<Div> {
        for shelf in [&self.recent, &self.loved] {
            shelf.songs.update(cx, |list, cx| list.show_columns(room.songs(), 1, cx));
            shelf.artists.update(cx, |cards, cx| cards.spread(room.artists(), cx));
        }
        self.newest.update(cx, |list, cx| list.show_columns(room.songs(), 1, cx));
        let songs = |title, list: &Entity<SongList>, id, tip, sort, page| {
            let is_empty = list.read(cx).songs().is_empty();
            let list = list.clone().cached_measured(SongList::outer_box());
            (!is_empty).then(|| shelf(title, Some(self.all(id, tip, sort, page, cx)), list, room, cx))
        };
        let artists = |title, cards: &Entity<Cards>| {
            let is_empty = cards.read(cx).things().is_empty();
            (!is_empty).then(|| shelf(title, None, cards.clone().cached_measured(Cards::outer_box()), room, cx))
        };
        let playlist = |id: &str| Page::Playlist { id: id.to_owned() };
        let tip = "homePage.openSongsWithNewestSortOption";
        let newest = songs("homePage.recentlyAddedSongs", &self.newest, "newest-all", tip, NEWEST, Page::Songs);
        let (tip, page) = ("homePage.openPlaybackHistory", playlist("History"));
        let recent = songs("homePage.recentlyPlayedSongs", &self.recent.songs, "recent-all", tip, ADDED_ORDER, page);
        let (tip, page) = ("homePage.openFavoritesWithAllTimeMostListenedSortOption", playlist("Favorites"));
        let loved = songs("homePage.mostLovedSongs", &self.loved.songs, "loved-all", tip, MOST_HEARD, page);
        let of_recent = artists("homePage.recentArtists", &self.recent.artists);
        let of_loved = artists("homePage.mostLovedArtists", &self.loved.artists);
        [newest, recent, loved, of_recent, of_loved].into_iter().flatten().collect()
    }
}

fn shelf(title: &str, all: Option<Button>, content: impl IntoElement, room: &Room, cx: &App) -> Div {
    let title = text(cx.global::<Words>().t(title), 20.0, 26.0, 600.0, cx.global::<Tokens>().ink);
    div().mb(css(room.under)).child(shelf_head(title, all)).child(div().pr(tw(4.0)).child(content))
}

/// The head of a shelf: its title, and the way to all there is.
fn shelf_head(title: impl IntoElement, all: Option<Button>) -> Div {
    let head = div().mb(tw(3.0)).pr(tw(4.0)).flex().items_center().justify_between().gap(tw(4.0));
    head.child(title).children(all)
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

/// The page's own width, which its cards and shelves follow, in CSS pixels (`@container home`).
struct Room {
    width: f32,
    /// What is left under every part of the page.
    under: f32,
}

impl Room {
    fn of(window: &Window) -> Self {
        let is_low = f32::from(window.viewport_size().height) / ZOOM <= 720.0;
        Self { width: f32::from(room(window)) / ZOOM, under: if is_low { 22.0 } else { 32.0 } }
    }

    /// A share of the width between two lengths (`clamp(<least>, <share>cqw, <most>)`).
    fn share(&self, share: f32, least: f32, most: f32) -> f32 {
        (self.width * share).clamp(least, most)
    }

    /// How many large cards of songs stand in a line, and how many artists.
    fn songs(&self) -> usize {
        ((self.width / 176.0) as usize).clamp(1, SHELF)
    }

    fn artists(&self) -> usize {
        ((self.width / 175.0) as usize).clamp(1, SHELF)
    }

    /// The two cards of today stand one under another, and then shrink.
    fn is_narrow(&self) -> bool {
        self.width <= 980.0
    }

    fn is_small(&self) -> bool {
        self.width <= 785.0
    }
}

impl Render for HomePage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        crate::bench::page_drawn(cx);
        self.read(cx);
        let page = div().pl(css(26.0)).pr(tw(4.0)).pt(tw(4.0)).pb(tw(8.0));
        if !self.is_read || !self.for_you.read(cx).is_read() {
            let pulse = Pulse::skeleton(window, cx);
            let tiles = skeleton_tiles(cx.global::<Tokens>(), 6, pulse);
            return div().size_full().child(page.child(div().pr(tw(4.0)).pt(tw(2.0)).child(tiles)));
        }
        if self.newest.read(cx).songs().is_empty() {
            return div().size_full().child(Welcome::new(&self.parts));
        }
        let is_unheard = self.recent.songs.read(cx).songs().is_empty();
        let content =
            page.child(self.today.clone()).child(self.for_you.clone()).children(self.shelves(&Room::of(window), cx));
        let content = content.when(is_unheard, |d| {
            let more = cx.global::<Words>().t("homePage.listenMoreToShowMetrics");
            d.child(div().py(tw(10.0)).child(EmptyState::new("headphones", more)))
        });
        div().size_full().child(self.scroll.show("home-scroll", content, cx))
    }
}
