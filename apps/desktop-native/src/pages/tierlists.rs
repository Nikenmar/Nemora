//! The page of all the tierlists (`TierlistsPage.tsx`, `TierlistCard.tsx`).

use std::path::PathBuf;

use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;

use super::{PageView, tierlist};
use crate::covers::{MosaicSize, Stock};
use crate::css::{css, tw};
use crate::data::Mosaic;
use crate::layers::{Prompts, Tip, lifted};
use crate::navigation::Page;
use crate::parts::Parts;
use crate::primitives::focus::{focus, outline};
use crate::primitives::link::cut;
use crate::primitives::scrollbar::Scroller;
use crate::primitives::{Button, Dropdown, EmptyState, TitleContainer, Variant, glyph, text};
use crate::prompts::{delete_tierlist, tier_sources, tier_suggestions};
use crate::shelf::{self, Changed};
use crate::theme::Tokens;
use crate::tierlists::{self, Summary};
use crate::words::Words;

/// The orders with the words for them. The two by date go the other way than those of the songs,
/// and are saved so since 1.x: the words are swapped instead.
const SORTS: [(&str, &str); 4] = [
    ("aToZ", "aToZ"),
    ("zToA", "zToA"),
    ("dateAddedAscending", "dateAddedDescending"),
    ("dateAddedDescending", "dateAddedAscending"),
];
/// The list's name among `sortingStates`.
const SORT: &str = "tierlistsPage";

/// The corners of a card, and the group its button appears with.
const CARD: f32 = 12.0;
const GROUP: &str = "tierlist";

pub struct TierlistsPage {
    parts: Parts,
    lists: Vec<Summary>,
    sort: String,
    mosaics: Mosaic,
    /// They have changed since they were read.
    is_stale: bool,
    is_read: bool,
    /// Whether the covers of the pages behind the cards have been asked for.
    is_ahead: bool,
    reading: Task<()>,
    scroll: Scroller,
}

impl TierlistsPage {
    pub fn new(parts: &Parts, cx: &mut Context<Self>) -> Self {
        cx.subscribe(&parts.shelf, |page, _, Changed(batch), cx| {
            if tierlists::is_changed(batch) || tierlists::is_stuff_changed(batch) {
                page.is_stale = true;
                cx.notify();
            }
        })
        .detach();
        Self {
            lists: Vec::new(),
            sort: parts.sort(SORT, "dateAddedDescending", cx),
            mosaics: Mosaic::InOrder,
            is_stale: true,
            is_read: false,
            is_ahead: false,
            reading: Task::ready(()),
            scroll: Scroller::default(),
            parts: parts.clone(),
        }
    }

    fn read(&mut self, cx: &mut Context<Self>) {
        self.is_stale = false;
        let (sort, mosaics, shelf) = (self.sort.clone(), self.mosaics, self.parts.shelf.clone());
        self.reading = shelf::ask(
            self,
            &shelf,
            cx,
            move |reader| tierlists::all(reader, &sort, mosaics),
            |page, lists, cx| {
                match lists {
                    Ok(lists) => page.lists = lists,
                    Err(error) => log::warn!("the tierlists: {error}"),
                }
                page.is_read = true;
                page.is_ahead = false;
                cx.notify();
            },
        );
    }

    fn add_button(&self, cx: &mut Context<Self>) -> Button {
        Button::new("tierlist-add")
            .label(cx.global::<Words>().t("tierlistsPage.addTierlist"))
            .icon("add")
            .variant(Variant::Primary)
            .on_click(cx.listener(|page, _, window, cx| {
                let prompt = tier_sources::new(&page.parts, window, cx);
                Prompts::show(prompt, window, cx);
            }))
    }

    fn header(&self, cx: &mut Context<Self>) -> TitleContainer {
        let header = TitleContainer::new(cx.global::<Words>().t("tierlistsPage.title")).button(self.add_button(cx));
        if self.lists.is_empty() {
            return header;
        }
        let (words, page) = (cx.global::<Words>(), cx.weak_entity());
        let parts = self.parts.clone();
        let suggestions = Button::new("tier-suggestions")
            .label(words.t("tierSuggestions.open"))
            .icon("swap_vert")
            .on_click(move |_, window, cx| Prompts::show(tier_suggestions::prompt(&parts, cx), window, cx));
        let say = |label: &str| words.t(&format!("sortTypes.{label}"));
        let label = SORTS.iter().find(|(id, _)| *id == self.sort).map_or("dateAddedAscending", |(_, label)| *label);
        let sorts = SORTS.iter().map(|(id, label)| (say(label), *id)).collect();
        let sort = Dropdown::new("tierlists-sort", "swap_vert", say(label));
        let sort = sort.tooltip(words.t("common.sortBy")).choices(sorts, &self.sort, move |sort, _, cx| {
            let _ = page.update(cx, |page, cx| {
                page.sort = sort.to_owned();
                page.parts.set_sort(SORT, sort, cx);
                page.scroll.to_top();
                page.is_stale = true;
                cx.notify();
            });
        });
        header
            .meta(words.count("tierlistsPage.tierlistWithCount", self.lists.len()))
            .button(suggestions)
            .dropdown(sort)
            .dropdowns_after(4.0)
    }

    fn card(&self, at: usize, list: &Summary, window: &mut Window, cx: &mut Context<Self>) -> Stateful<Div> {
        let (t, words) = (cx.global::<Tokens>().clone(), cx.global::<Words>().clone());
        let id = ElementId::Name(format!("tierlist-{}", list.id).into());
        let focus = focus(&id, window, cx);
        let cover = if list.covers.is_empty() {
            div().size_full().opacity(0.9).child(self.parts.covers.picture(None, Stock::Playlist, px(0.0)))
        } else {
            let mosaic = self.parts.covers.mosaic(&list.covers, MosaicSize::Small);
            // It falls on the words below.
            div().size_full().shadow(shadow_md(&t)).child(mosaic)
        };
        let dim = Rgba { a: 0.6 * t.ink.a, ..t.ink };
        let fact = |words: SharedString| text(words, 12.0, 16.0, 400.0, dim);
        let name = cut(text(list.name.clone(), 16.0, 24.0, 500.0, t.ink))
            .child(Tip::of_cut_text(("tierlist-name", at), list.name.clone()));
        let facts = div()
            .flex()
            .items_center()
            .justify_between()
            .child(fact(words.count("common.playlistWithCount", list.playlists)))
            .child(fact(words.count("tierlistsPage.rankedCount", list.ranked)));
        let info = div().flex_1().w_full().flex().flex_col().justify_between().p(tw(3.0)).child(name).child(facts);
        let ring = |width: f32, ink: Rgba| BoxShadow::new(px(0.0), px(0.0), ink.into()).spread_radius(css(width));
        let mut at_rest = shadow_md(&t);
        at_rest.push(ring(1.0, Rgba { a: 0.05, ..t.shade }));
        let hovered = vec![lifted((20.0, 25.0, -5.0), &t), lifted((8.0, 10.0, -6.0), &t), ring(2.0, t.echo)];
        let open = Page::Tierlist { id: list.id.to_string() };
        let inside = div()
            .size_full()
            .flex()
            .flex_col()
            .overflow_hidden()
            .rounded(css(CARD))
            .bg(Rgba { a: 0.7 * t.surface_2.a, ..t.surface_2 })
            .child(div().w_full().h(relative(0.6)).child(cover))
            .child(info);
        div()
            .id(id)
            .debug_selector(|| format!("tierlist-{at}"))
            .group(GROUP)
            .relative()
            .flex_none()
            .size(tw(48.0))
            .rounded(css(CARD))
            .shadow(at_rest)
            .hover(move |card| card.shadow(hovered))
            .cursor_pointer()
            .track_focus(&focus.handle)
            .on_click(cx.listener(move |page, _, _, cx| page.parts.open(open.clone(), cx)))
            .child(inside)
            .when(focus.visible, |card| card.child(outline(2.0, Some(CARD), 0.0, window, cx)))
            .child(self.delete_button(at, list, &t, &words, window, cx))
    }

    /// There while the mouse is on the card or the keyboard on the button.
    fn delete_button(
        &self,
        at: usize,
        list: &Summary,
        t: &Tokens,
        words: &Words,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let id: ElementId = ("tierlist-delete", at).into();
        let focus = focus(&id, window, cx);
        let (selector, hover) = (id.to_string(), t.danger);
        let (parts, list, name) = (self.parts.clone(), list.id.to_string(), list.name.clone());
        div()
            .id(id)
            .debug_selector(|| selector)
            .absolute()
            .top(tw(2.0))
            .right(tw(2.0))
            .size(css(26.0))
            .flex()
            .items_center()
            .justify_center()
            .rounded_full()
            .bg(Rgba { a: 0.55, ..t.shade })
            .text_color(t.on_media)
            .when(!focus.visible, |button| button.opacity(0.0).group_hover(GROUP, |button| button.opacity(1.0)))
            .hover(move |button| button.bg(hover))
            .track_focus(&focus.handle)
            .on_click(move |_, window, cx| {
                cx.stop_propagation();
                let prompt = delete_tierlist::prompt(list.clone(), name.clone(), &parts);
                Prompts::show(prompt, window, cx);
            })
            .child(glyph("delete", 18.0, false))
            .child(Tip::new(("tierlist-delete-tip", at), words.t("tierlistsPage.deleteTierlist")))
    }
}

/// `shadow-md`.
fn shadow_md(t: &Tokens) -> Vec<BoxShadow> {
    vec![lifted((4.0, 6.0, -1.0), t), lifted((2.0, 4.0, -2.0), t)]
}

impl PageView for TierlistsPage {}

impl Render for TierlistsPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let mosaics = self.parts.deck.read(cx).bar().preferences.mosaics.unwrap_or(Mosaic::InOrder);
        self.is_stale |= mosaics != self.mosaics;
        self.mosaics = mosaics;
        if self.is_stale {
            self.read(cx);
        }
        let page = div().flex().flex_col().size_full().pl(css(26.0)).pr(tw(4.0)).pt(tw(5.0)).child(self.header(cx));
        if self.lists.is_empty() {
            let words = cx.global::<Words>().t("tierlistsPage.empty");
            let empty = EmptyState::new("leaderboard", words).action(self.add_button(cx));
            let empty = div().flex_1().flex().flex_col().justify_center().child(empty);
            return page.when(self.is_read, |page| page.child(empty));
        }
        if !std::mem::replace(&mut self.is_ahead, true) {
            let covers = self.lists.iter().flat_map(|list| &list.first).map(PathBuf::as_path);
            self.parts.covers.ahead(covers, tierlist::cover_size(window));
        }
        let lists = std::mem::take(&mut self.lists);
        let cards: Vec<_> = lists.iter().enumerate().map(|(at, list)| self.card(at, list, window, cx)).collect();
        self.lists = lists;
        let cards = div().flex().flex_wrap().gap(tw(4.0)).p(tw(1.0)).pb(tw(8.0)).children(cards);
        page.child(div().flex_1().min_h_0().mt(tw(5.0)).child(self.scroll.show("tierlists-scroll", cards, cx)))
    }
}
