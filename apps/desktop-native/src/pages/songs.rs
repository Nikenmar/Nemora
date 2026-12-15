//! `SongsPage/SongsPage.tsx`: the whole library as a list.

use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;

use super::PageView;
use crate::css::{css, tw};
use crate::layers::{Menu, MenuItem};
use crate::parts::Parts;
use crate::player::Source;
use crate::primitives::scrollbar::scrollbar;
use crate::primitives::{Button, Dropdown, EmptyState, Pulse, TitleContainer, Variant, skeleton_rows};
use crate::selection::Kind;
use crate::shelf::{self, Changed};
use crate::song_list::{Plays, SongList};
use crate::songs;
use crate::theme::Tokens;
use crate::words::{SONG_SORT_OPTIONS, Words};

/// The order's name among `sortingStates`.
const SORT: &str = "songsPage";
const EVERYTHING: &str = "notSelected";
const FILTERS: [&str; 3] = [EVERYTHING, "blacklistedSongs", "whitelistedSongs"];

#[derive(Clone, Copy, PartialEq)]
enum State {
    Reading,
    Shown,
    Failed,
}

pub struct SongsPage {
    parts: Parts,
    list: Entity<SongList>,
    filter: &'static str,
    /// The order, by the view's name.
    sort: String,
    state: State,
    /// The library has changed since it was read.
    is_stale: bool,
    reading: Task<()>,
    scroll: ScrollHandle,
}

impl SongsPage {
    pub fn new(parts: &Parts, cx: &mut Context<Self>) -> Self {
        cx.subscribe(&parts.shelf, |page, _, Changed(batch), cx| {
            if batch.refreshes_songs(&page.sort) {
                page.is_stale = true;
                cx.notify();
            }
        })
        .detach();
        cx.observe(&parts.selection, |_, _, cx| cx.notify()).detach();
        Self {
            list: cx.new(|cx| SongList::new(parts, Plays::List(Source::SONGS), cx)),
            filter: EVERYTHING,
            sort: parts.sort(SORT, "aToZ", cx),
            state: State::Reading,
            is_stale: true,
            reading: Task::ready(()),
            scroll: ScrollHandle::new(),
            parts: parts.clone(),
        }
    }

    /// Reads the list again; the one on screen stays there until then.
    fn read(&mut self, cx: &mut Context<Self>) {
        self.is_stale = false;
        let (filter, sort) = (self.filter, self.sort.clone());
        let shelf = self.parts.shelf.clone();
        self.reading = shelf::ask(
            self,
            &shelf,
            cx,
            move |reader| songs::all(reader, filter, &sort),
            |page, songs, cx| {
                page.state = match songs {
                    Ok(songs) => {
                        page.list.update(cx, |list, cx| list.show(songs, cx));
                        State::Shown
                    }
                    Err(error) => {
                        log::warn!("the songs: {error}");
                        State::Failed
                    }
                };
                cx.notify();
            },
        );
    }

    /// Reads another list in place of this one, from its top.
    fn turn(&mut self, cx: &mut Context<Self>) {
        self.scroll.set_offset(Point::default());
        self.is_stale = true;
        cx.notify();
    }

    fn header(&self, cx: &mut Context<Self>) -> TitleContainer {
        let words = cx.global::<Words>();
        let selection = self.parts.selection.read(cx);
        let (chosen, is_choosing) = (selection.ids(Kind::Songs).len(), selection.is_on(Kind::Songs));
        let count = self.list.read(cx).songs().len();
        let is_empty = count == 0;
        let page = cx.weak_entity();
        let filters = FILTERS.map(|filter| (words.t(&format!("filterTypes.{filter}")), filter)).to_vec();
        let sorts = SONG_SORT_OPTIONS.map(|sort| (words.song_sort(sort), sort)).to_vec();
        let resync = words.t("settingsPage.resyncLibrary");
        let parts = self.parts.clone();
        let header = TitleContainer::new(words.t("common.song_other"));
        let header = match chosen {
            0 => header.meta(words.count("common.songWithCount", count)),
            chosen => header.chosen(words.count("common.selectionWithCount", chosen)),
        };
        let select = Button::new("songs-select")
            .icon(if is_choosing { "remove_done" } else { "checklist" })
            .active(is_choosing)
            .disabled(is_empty)
            .tooltip(words.t(if is_choosing { "common.unselectAll" } else { "common.select" }));
        header
            .button(
                Button::new("play-all")
                    .label(words.t("common.playAll"))
                    .icon("play_arrow")
                    .variant(Variant::Primary)
                    .disabled(is_empty)
                    .on_click(cx.listener(|page, _, _, cx| page.list.read(cx).play_all(false, cx))),
            )
            .button(
                Button::new("play-shuffled")
                    .label(words.t("common.shuffleAndPlay"))
                    .icon("shuffle")
                    .disabled(is_empty)
                    .on_click(cx.listener(|page, _, _, cx| page.list.read(cx).play_all(true, cx))),
            )
            .icon_button(select.on_click(cx.listener(|page, _, _, cx| {
                page.parts.selection.update(cx, |selection, cx| selection.toggle_mode(Kind::Songs, cx));
            })))
            .overflow(move |_| {
                let parts = parts.clone();
                let rescan = MenuItem::new(resync.clone(), move |_, cx| {
                    if let Some(live) = parts.live(cx) {
                        live.rescan();
                    }
                });
                Menu::new().item(rescan.icon("sync"))
            })
            .dropdown(
                Dropdown::new("songs-filter", "filter_list", words.t(&format!("filterTypes.{}", self.filter)))
                    .tooltip(words.t("common.filterBy"))
                    .choices(filters, self.filter, {
                        let page = page.clone();
                        move |filter, _, cx| {
                            let _ = page.update(cx, |page, cx| {
                                page.filter = filter;
                                page.turn(cx);
                            });
                        }
                    }),
            )
            .dropdown(
                Dropdown::new("songs-sort", "swap_vert", words.song_sort(&self.sort))
                    .tooltip(words.t("common.sortBy"))
                    .choices(sorts, &self.sort, move |sort, _, cx| {
                        let _ = page.update(cx, |page, cx| {
                            page.sort = sort.to_owned();
                            page.parts.set_sort(SORT, sort, cx);
                            page.turn(cx);
                        });
                    }),
            )
    }

    fn body(&self, cx: &mut Context<Self>) -> AnyElement {
        let words = cx.global::<Words>();
        match self.state {
            State::Reading => skeleton_rows(cx.global::<Tokens>(), 10, Pulse::REST).into_any_element(),
            State::Failed => EmptyState::new("error_outline", words.t("songsPage.pageLoadFailed"))
                .action(Button::new("songs-retry").label(words.t("common.retry")).icon("refresh").on_click(
                    cx.listener(|page, _, _, cx| {
                        page.state = State::Reading;
                        page.turn(cx);
                    }),
                ))
                .into_any_element(),
            State::Shown if self.list.read(cx).songs().is_empty() => {
                EmptyState::new("filter_list", words.t("searchPage.noResults")).into_any_element()
            }
            State::Shown => div()
                .relative()
                .size_full()
                .child(
                    div()
                        .id("songs-scroll")
                        .size_full()
                        .overflow_y_scroll()
                        .track_scroll(&self.scroll)
                        // The scrollbar's room.
                        .pr(px(9.0))
                        .child(self.list.clone()),
                )
                .child(scrollbar("songs-scrollbar", &self.scroll, cx))
                .into_any_element(),
        }
    }
}

impl PageView for SongsPage {
    fn select_all(&mut self, cx: &mut Context<Self>) {
        self.list.update(cx, |list, cx| list.select_all(cx));
    }
}

impl Render for SongsPage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.is_stale {
            self.read(cx);
        }
        let is_empty = self.list.read(cx).songs().is_empty();
        let page = div().flex().flex_col().size_full().pl(css(26.0)).pr(tw(4.0)).pt(tw(5.0));
        if self.filter == EVERYTHING && is_empty && self.state != State::Failed {
            return match self.state {
                State::Reading => page.child(self.body(cx)),
                _ => page.child(crate::welcome::Welcome),
            };
        }
        page.child(self.header(cx)).child(
            div()
                .flex_1()
                .min_h_0()
                .mt(tw(5.0))
                .flex()
                .flex_col()
                .when(is_empty, |d| d.justify_center())
                .child(self.body(cx)),
        )
    }
}
