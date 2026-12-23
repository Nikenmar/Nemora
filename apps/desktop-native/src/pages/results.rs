//! `AllSearchResultsPage.tsx`: every result of one kind.

use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use nemora_i18n::{Options, Piece};

use super::PageView;
use crate::cards::Cards;
use crate::css::{css, tw};
use crate::parts::Parts;
use crate::player::Source;
use crate::primitives::link::cut;
use crate::primitives::scrollbar::Scroller;
use crate::primitives::{Button, EmptyState, text, tracked};
use crate::search;
use crate::selection::Kind;
use crate::shelf::{self, Changed};
use crate::shell::Size;
use crate::song_list::{Plays, SongList};
use crate::songs::SongItem;
use crate::theme::Tokens;
use crate::things::Thing;
use crate::words::{THEIRS, Words};

#[derive(Clone)]
enum Shown {
    Songs(Entity<SongList>),
    Cards(Entity<Cards>),
}

enum Found {
    Songs(Vec<SongItem>),
    Things(Vec<Thing>),
}

pub struct ResultsPage {
    parts: Parts,
    query: String,
    kind: Kind,
    shown: Shown,
    /// The library has changed since it was read.
    is_stale: bool,
    is_read: bool,
    reading: Task<()>,
    scroll: Scroller,
}

impl ResultsPage {
    /// `filter`: the view's name of the kind.
    pub fn new(query: &str, filter: &str, parts: &Parts, cx: &mut Context<Self>) -> Self {
        cx.subscribe(&parts.shelf, |page, _, Changed(batch), cx| {
            if super::search::is_changed(batch) {
                page.is_stale = true;
                cx.notify();
            }
        })
        .detach();
        cx.observe(&parts.selection, |_, _, cx| cx.notify()).detach();
        let kind = search::filter_named(filter).unwrap_or(Kind::Songs);
        let shown = match kind {
            Kind::Songs => {
                Shown::Songs(cx.new(|cx| SongList::new(parts, Plays::List(Source::SONGS), cx).with_tracks()))
            }
            kind => Shown::Cards(cx.new(|cx| Cards::new(parts, kind, cx))),
        };
        Self {
            parts: parts.clone(),
            query: query.to_owned(),
            kind,
            shown,
            is_stale: true,
            is_read: false,
            reading: Task::ready(()),
            scroll: Scroller::default(),
        }
    }

    /// Reads them again; what is on screen stays there until then.
    fn read(&mut self, cx: &mut Context<Self>) {
        self.is_stale = false;
        let (query, kind) = (self.query.clone(), self.kind);
        let shelf = self.parts.shelf.clone();
        self.reading = shelf::ask(
            self,
            &shelf,
            cx,
            move |reader| {
                Ok(match kind {
                    Kind::Songs => Found::Songs(search::all_songs(reader, &query)?),
                    kind => Found::Things(search::all_things(reader, &query, kind)?),
                })
            },
            |page, found, cx| {
                match (found, &page.shown) {
                    (Ok(Found::Songs(songs)), Shown::Songs(list)) => list.update(cx, |list, cx| list.show(songs, cx)),
                    (Ok(Found::Things(things)), Shown::Cards(cards)) => {
                        cards.update(cx, |cards, cx| cards.show(things, cx));
                    }
                    (Err(error), _) => log::warn!("all results: {error}"),
                    _ => {}
                }
                page.is_read = true;
                cx.notify();
            },
        );
    }

    fn is_empty(&self, cx: &App) -> bool {
        match &self.shown {
            Shown::Songs(list) => list.read(cx).songs().is_empty(),
            Shown::Cards(cards) => cards.read(cx).things().is_empty(),
        }
    }

    fn header(&self, window: &Window, cx: &mut Context<Self>) -> Div {
        let (t, words, kind) = (cx.global::<Tokens>(), cx.global::<Words>(), self.kind);
        let part = |said: String, ink: Rgba| tracked(text(said, 30.0, 34.0, 600.0, ink), -0.01);
        let mut title = div().flex().flex_1().min_w_0().gap(tw(2.0));
        for piece in heading(words, &self.query, kind) {
            title = match piece {
                Piece::Text(said) if said.trim().is_empty() => title,
                Piece::Text(said) => title.child(part(said.trim().to_owned(), t.ink).flex_none()),
                Piece::Component { children, .. } | Piece::Element { children, .. } => {
                    let said = children.unwrap_or_default().into_iter();
                    let said = said.map(|piece| if let Piece::Text(said) = piece { said } else { String::new() });
                    // What was searched for gives way where the line is too long.
                    title.child(cut(part(said.collect(), t.echo)))
                }
            };
        }
        let is_choosing = self.parts.selection.read(cx).is_on(kind);
        let label = words.t(if is_choosing { "common.unselectAll" } else { "common.select" });
        let select = Button::new("results-select");
        // `md`: the label goes, the icon stays.
        let select = match Size::of(window).is_tight() {
            true => select.tooltip(label),
            false => select.label(label).label_size(14.0),
        };
        let select = select
            .icon(if is_choosing { "remove_done" } else { "checklist" })
            .active(is_choosing)
            .disabled(self.is_empty(cx))
            .on_click(cx.listener(move |page, _, _, cx| {
                page.parts.selection.update(cx, |selection, cx| selection.toggle_mode(kind, cx));
            }));
        div().flex_none().h(tw(8.5)).flex().items_center().justify_between().pr(tw(8.0)).child(title).child(select)
    }
}

/// What was searched for and among what, each in a mark of its own.
fn heading(words: &Words, query: &str, kind: Kind) -> Vec<Piece> {
    let filter = words.t(&format!("common.{}_other", kind.noun()));
    let options = Options::new().text("query", THEIRS).text("filter", &*filter);
    words.marked("searchPage.showingResultsForWithFilter", &options, &["span"], query)
}

impl PageView for ResultsPage {
    fn select_all(&mut self, cx: &mut Context<Self>) {
        match self.shown.clone() {
            Shown::Songs(list) => list.update(cx, |list, cx| list.select_all(cx)),
            Shown::Cards(cards) => cards.update(cx, |cards, cx| cards.select_all(cx)),
        }
    }
}

impl Render for ResultsPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.is_stale {
            self.read(cx);
        }
        let shown = match self.shown.clone() {
            Shown::Songs(list) => div().child(list),
            Shown::Cards(cards) => div().pb(tw(8.0)).child(cards),
        };
        let body = div().flex_1().min_h_0().mt(tw(8.0)).flex().flex_col();
        let body = if self.is_empty(cx) {
            let empty = EmptyState::new("search_off", cx.global::<Words>().t("searchPage.noResults"));
            body.justify_center().when(self.is_read, |body| body.child(empty))
        } else {
            body.child(self.scroll.show("results-scroll", shown, cx))
        };
        let page = div().flex().flex_col().size_full().pl(css(26.0)).pr(tw(4.0)).pt(tw(5.0));
        page.child(self.header(window, cx)).child(body)
    }
}

#[cfg(test)]
mod tests {
    use nemora_i18n::bundled::LOCALES;

    use super::{Kind, Piece, Words, heading};

    /// What is said in every mark of the heading.
    fn marked(pieces: &[Piece]) -> Vec<String> {
        pieces.iter().filter(|piece| !matches!(piece, Piece::Text(_))).map(Piece::words).collect()
    }

    #[test]
    fn a_search_with_a_tag_in_it_is_shown_whole() {
        let queries = ["I <3 you", "<b>x", "</span>", "<br/>", "a > b & \"c'", "{{filter}}", "$t(common.cancel)"];
        for (language, _) in LOCALES {
            let words = Words::saved(Some(language));
            let plain = heading(&words, "0", Kind::Songs);
            let songs = words.t("common.song_other");
            assert_eq!(marked(&plain).len(), 2, "{language}: {plain:?}");
            for query in queries {
                let pieces = heading(&words, query, Kind::Songs);
                // As for a plain word, with the query in its place.
                let expected: Vec<_> = marked(&plain).iter().map(|said| said.replace('0', query)).collect();
                assert_eq!(marked(&pieces), expected, "{language}: {pieces:?}");
                assert!(expected.contains(&songs.to_string()), "{language}: {expected:?}");
                assert_eq!(pieces.len(), plain.len(), "{language}: {pieces:?}");
            }
        }
    }
}
