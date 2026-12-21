//! `SearchPage.tsx`: the first results of every kind for the words in the title bar's field.

use std::time::Duration;

use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use nemora_app::events::Batch;
use nemora_i18n::{Options, Value};

use super::PageView;
use crate::cards::Cards;
use crate::css::{css, tw};
use crate::layers::Tip;
use crate::navigation::{Navigation, Page};
use crate::parts::Parts;
use crate::player::{Press, Source};
use crate::primitives::link::link;
use crate::primitives::scrollbar::{ROOM, Scroller};
use crate::primitives::{Button, Variant, icon, text, tracked};
use crate::search::{self, FIRST_SONGS, Found, GATHERED};
use crate::selection::Kind;
use crate::shelf::{self, Changed};
use crate::shell::Size;
use crate::song_list::{Plays, SongList};
use crate::songs;
use crate::theme::Tokens;
use crate::words::Words;

mod blank;
mod lines;
mod relevant;

use relevant::Relevant;

/// Typing goes on this soon.
const TYPING: Duration = Duration::from_millis(120);
/// A search that is not changed for so long is kept.
const KEEP_AFTER: Duration = Duration::from_secs(2);

const FILTERS: [(Option<Kind>, &str, &str); 6] = [
    (None, "searchPage.allFilter", "select_all"),
    (Some(Kind::Songs), "common.song_other", "music_note"),
    (Some(Kind::Albums), "common.album_other", "album"),
    (Some(Kind::Artists), "common.artist_other", "people"),
    (Some(Kind::Playlists), "common.playlist_other", "track_changes"),
    (Some(Kind::Genres), "common.genre_other", "queue_music"),
];

pub struct SearchPage {
    parts: Parts,
    /// The page's stop on the way: the navigation tells its words only while it is open.
    stop: u64,
    query: String,
    /// One kind of results, or all.
    filter: Option<Kind>,
    found: Found,
    /// What was searched for before, shown until something is typed.
    recent: Vec<String>,
    relevant: Entity<Relevant>,
    songs: Entity<SongList>,
    cards: [Entity<Cards>; 4],
    /// The results are of other words, or the library has changed since.
    is_stale: bool,
    /// The results on screen are of the words as they are.
    is_read: bool,
    reading: Task<()>,
    keeping: Task<()>,
    playing: Task<()>,
    scroll: Scroller,
}

impl SearchPage {
    pub fn new(query: &str, parts: &Parts, cx: &mut Context<Self>) -> Self {
        cx.subscribe(&parts.shelf, |page, _, Changed(batch), cx| {
            if is_changed(batch) {
                page.is_stale = true;
                cx.notify();
            }
        })
        .detach();
        cx.observe(&parts.selection, |_, _, cx| cx.notify()).detach();
        cx.observe(&parts.navigation, Self::follow).detach();
        let page = cx.weak_entity();
        let plays = Plays::Place(std::rc::Rc::new(move |at, _, cx| {
            let _ = page.update(cx, |page, cx| page.play(at, cx));
        }));
        let mut page = Self {
            parts: parts.clone(),
            stop: parts.navigation.read(cx).stop(),
            query: query.to_owned(),
            filter: None,
            found: Found::default(),
            recent: Vec::new(),
            relevant: cx.new(|_| Relevant::new(parts)),
            songs: cx.new(|cx| SongList::new(parts, plays, cx)),
            cards: GATHERED.map(|kind| cx.new(|cx| Cards::new(parts, kind, cx))),
            is_stale: true,
            is_read: false,
            reading: Task::ready(()),
            keeping: Task::ready(()),
            playing: Task::ready(()),
            scroll: Scroller::default(),
        };
        page.keep_soon(cx);
        page
    }

    /// Takes the words from the field.
    fn follow(&mut self, navigation: Entity<Navigation>, cx: &mut Context<Self>) {
        let navigation = navigation.read(cx);
        let Page::Search { keyword } = navigation.page() else { return };
        if navigation.stop() != self.stop || *keyword == self.query {
            return;
        }
        self.query.clone_from(keyword);
        self.is_read = false;
        self.scroll.to_top();
        self.keep_soon(cx);
        if self.parts.live(cx).is_none() || self.is_blank() {
            self.is_stale = true;
            return cx.notify();
        }
        self.reading = cx.spawn(async move |page, cx| {
            cx.background_executor().timer(TYPING).await;
            let _ = page.update(cx, |page, cx| {
                page.is_stale = true;
                cx.notify();
            });
        });
    }

    fn is_blank(&self) -> bool {
        self.query.trim().is_empty()
    }

    fn keep_soon(&mut self, cx: &mut Context<Self>) {
        let (parts, query) = (self.parts.clone(), self.query.clone());
        self.keeping = if self.is_blank() || parts.live(cx).is_none() {
            Task::ready(())
        } else {
            cx.spawn(async move |_, cx| {
                cx.background_executor().timer(KEEP_AFTER).await;
                cx.update(|cx| search::remember(query, &parts, cx));
            })
        };
    }

    /// Writes other words into the field.
    fn search_for(&self, query: String, cx: &mut App) {
        self.parts.navigation.update(cx, |pages, cx| pages.replace(Page::Search { keyword: query }, cx));
    }

    /// Searches again; what is on screen stays there until then.
    fn read(&mut self, cx: &mut Context<Self>) {
        self.is_stale = false;
        let shelf = self.parts.shelf.clone();
        if self.is_blank() {
            self.reading = shelf::ask(self, &shelf, cx, search::recent, |page, recent, cx| {
                page.recent = recent.unwrap_or_else(|error| {
                    log::warn!("the recent searches: {error}");
                    Vec::new()
                });
                page.show(Found::default(), cx);
            });
            return;
        }
        if let Some(live) = self.parts.live(cx) {
            live.index_lyrics(cx);
        }
        let (query, filter) = (self.query.clone(), self.filter);
        self.reading = shelf::ask(
            self,
            &shelf,
            cx,
            move |reader| search::find(reader, &query, filter),
            |page, found, cx| {
                page.show(
                    found.unwrap_or_else(|error| {
                        log::warn!("search: {error}");
                        Found::default()
                    }),
                    cx,
                );
            },
        );
    }

    fn show(&mut self, found: Found, cx: &mut Context<Self>) {
        self.songs.update(cx, |list, cx| list.show(found.songs.first.clone(), cx));
        for (cards, group) in self.cards.iter().zip(&found.things) {
            cards.update(cx, |cards, cx| cards.show(group.first.clone(), cx));
        }
        self.relevant.update(cx, |relevant, cx| relevant.show(&found, cx));
        self.found = found;
        self.is_read = true;
        cx.notify();
    }

    /// Plays this song of the results, all of which become the queue.
    fn play(&mut self, at: usize, cx: &mut Context<Self>) {
        let Some(song) = self.found.songs.first.get(at).map(|song| song.id.to_string()) else { return };
        let play = |list: Vec<String>, page: &Self, cx: &mut Context<Self>| {
            page.parts.deck.read(cx).press(Press::Song { list, song, from: Source::SONGS });
        };
        if self.found.songs.total <= self.found.songs.first.len() {
            return play(songs::playable(&self.found.songs.first), self, cx);
        }
        let (shelf, query) = (self.parts.shelf.clone(), self.query.clone());
        self.playing = shelf::ask(
            self,
            &shelf,
            cx,
            move |reader| search::playable(reader, &query),
            move |page, list, cx| match list {
                Ok(list) => play(list, page, cx),
                Err(error) => log::warn!("the songs found: {error}"),
            },
        );
    }

    fn header(&self, cx: &mut Context<Self>) -> Div {
        let (t, words) = (cx.global::<Tokens>(), cx.global::<Words>());
        let help = div()
            .mt(px(9.0))
            .child(icon("help", 18.0, false, t.ink_dim))
            .child(Tip::new("search-help", words.t("searchPage.separateKeywords")));
        let title = div()
            .flex()
            .items_start()
            .gap(tw(3.0))
            .child(tracked(text(words.t("sideBar.search"), 30.0, 34.0, 600.0, t.ink), -0.01))
            .child(help);
        let filters = FILTERS.map(|(kind, label, icon)| {
            let name = search::filter_name(kind);
            Button::new(ElementId::Name(format!("search-{name}").into()))
                .label(words.t(label))
                .icon(icon)
                .variant(Variant::Choice)
                .active(self.filter == kind)
                .on_click(cx.listener(move |page, _, _, cx| {
                    if page.filter != kind {
                        page.filter = kind;
                        page.is_stale = true;
                        page.scroll.to_top();
                        cx.notify();
                    }
                }))
        });
        div()
            .flex_none()
            .child(title)
            .child(div().mt(tw(4.0)).mb(tw(6.0)).flex().flex_wrap().gap(tw(2.0)).children(filters))
    }

    /// The title of a kind of results, with how many there are.
    fn title(&self, kind: Kind, total: usize, shown: usize, window: &Window, cx: &mut Context<Self>) -> Div {
        let (t, words) = (cx.global::<Tokens>(), cx.global::<Words>());
        let is_choosing = self.parts.selection.read(cx).is_on(kind);
        let options = Options::new().count(total as f64).with("noVisible", Value::Number(shown as f64));
        let key = if total > shown { "searchPage.resultAndVisibleCount" } else { "searchPage.resultCount" };
        let name = search::filter_name(Some(kind));
        let label = words.t(if is_choosing { "common.unselectAll" } else { "common.select" });
        let select = Button::new(ElementId::Name(format!("select-{name}").into()));
        // `md`: the label goes, the icon stays.
        let select = match Size::of(window).is_tight() {
            true => select.tooltip(label),
            false => select.label(label).label_size(14.0),
        };
        let select = select.icon(if is_choosing { "remove_done" } else { "checklist" }).active(is_choosing).on_click(
            cx.listener(move |page, _, _, cx| {
                page.parts.selection.update(cx, |selection, cx| selection.toggle_mode(kind, cx));
            }),
        );
        let all = (total > shown).then(|| {
            let show = cx.listener(move |page: &mut Self, _, _, cx| {
                let (keyword, filter) = (page.query.clone(), name.to_owned());
                page.parts.open(Page::AllSearchResults { keyword, filter }, cx);
            });
            Button::new(ElementId::Name(format!("all-{name}").into()))
                .label(words.t("common.showAll"))
                .icon("apps")
                .on_click(show)
        });
        let said = div()
            .flex()
            .items_center()
            .gap(tw(12.0))
            .child(text(words.t(&format!("common.{}_other", kind.noun())), 20.0, 26.0, 600.0, t.ink))
            .child(text(words.with(key, &options), 12.0, 16.0, 600.0, t.ink));
        div()
            .flex()
            .items_center()
            .justify_between()
            .mb(tw(8.0))
            .pr(tw(8.0))
            .child(said)
            .child(div().flex().gap(tw(4.0)).child(select).children(all))
    }

    /// The parts of the page, each with the margins over and under it, of which two that meet are one.
    fn results(&self, window: &mut Window, cx: &mut Context<Self>) -> Vec<(f32, Div, f32)> {
        let mut parts = Vec::new();
        if let Some(meant) = self.found.did_you_mean.clone() {
            parts.push((0.0, self.did_you_mean(meant, window, cx), 4.0));
        }
        if self.relevant.read(cx).has_some() {
            let title = cx.global::<Words>().t("searchPage.mostRelevant");
            let title = text(title, 20.0, 26.0, 600.0, cx.global::<Tokens>().ink).mb(tw(8.0));
            parts.push((4.0, div().child(title).child(self.relevant.clone()), 4.0));
        }
        if self.found.songs.total > 0 {
            // A row has a part of the margin under it.
            let title = self.title(Kind::Songs, self.found.songs.total, FIRST_SONGS, window, cx);
            parts.push((8.0, div().child(title).child(self.songs.clone()), 11.5));
        }
        if !self.found.lines.is_empty() {
            parts.push((4.0, lines::lines(&self.found.lines, &self.parts, cx), 8.0));
        }
        // The content's own width, in the units of the web view.
        let width = (Size::of(window).page() - css(26.0) - tw(4.0) - px(ROOM)) / css(1.0);
        for ((kind, cards), group) in GATHERED.into_iter().zip(&self.cards).zip(&self.found.things) {
            if group.total == 0 {
                continue;
            }
            let (card, or) = match kind {
                Kind::Artists => (175.0, 5),
                Kind::Albums => (210.0, 4),
                Kind::Playlists => (172.0, 4),
                _ => (300.0, 3),
            };
            let most = match (width / card).floor() as usize {
                0 => or,
                most => most,
            };
            cards.update(cx, |cards, cx| cards.show_first(most, cx));
            parts.push((4.0, div().child(self.title(kind, group.total, most, window, cx)).child(cards.clone()), 12.0));
        }
        parts
    }

    fn did_you_mean(&self, meant: String, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let (t, words) = (cx.global::<Tokens>(), cx.global::<Words>());
        let said = text(words.t("searchPage.didYouMean"), 13.5, 18.0, 400.0, t.ink_dim);
        let name = text(meant.clone(), 13.5, 18.0, 600.0, t.accent);
        let page = cx.weak_entity();
        let search = move |_: &mut Window, cx: &mut App| {
            let _ = page.update(cx, |page, cx| page.search_for(meant.clone(), cx));
        };
        div().flex().gap(css(3.5)).child(said).child(link("did-you-mean", name, search, window, cx))
    }
}

pub fn is_changed(batch: &Batch) -> bool {
    batch.songs_structural
        || batch.song_likes
        || batch.artists
        || batch.albums
        || batch.genres
        || batch.playlists_catalog
        || batch.playlists_general
        || batch.blacklist
}

impl PageView for SearchPage {
    /// Of the kind being chosen; the songs while none is.
    fn select_all(&mut self, cx: &mut Context<Self>) {
        let is_on = |kind: &Kind| self.parts.selection.read(cx).is_on(*kind);
        match GATHERED.iter().position(is_on) {
            Some(at) => self.cards[at].update(cx, |cards, cx| cards.select_all(cx)),
            None => self.songs.update(cx, |list, cx| list.select_all(cx)),
        }
    }
}

impl Render for SearchPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        crate::bench::page_drawn(cx);
        if self.is_stale {
            self.read(cx);
        }
        let blank = if self.is_blank() {
            Some(blank::start(&self.recent, window, cx))
        } else if self.is_read && self.found.is_empty() {
            Some(blank::nothing(&self.found.suggestions, cx))
        } else {
            None
        };
        let is_start = self.is_blank();
        let mut content = div()
            .flex()
            .flex_col()
            .when(is_start, |content| content.h_full())
            .pl(css(26.0))
            .pr(tw(4.0))
            // The scrollbar's room is kept while there is none (`scrollbar-gutter: stable`).
            .when(blank.is_some(), |content| content.pr(tw(4.0) + px(ROOM)))
            .pt(tw(5.0))
            .child(self.header(cx));
        if blank.is_none() {
            let mut over = 0.0_f32;
            for (top, part, bottom) in self.results(window, cx) {
                content = content.child(part.flex_none().mt(tw(over.max(top))));
                over = bottom;
            }
            content = content.pb(tw(over));
        }
        div().size_full().child(self.scroll.show("search-scroll", content.children(blank), cx))
    }
}
