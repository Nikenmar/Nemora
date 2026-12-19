//! `MusicFolderInfoPage/MusicFolderInfoPage.tsx`: the songs of a folder and of those below it.

use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;

use super::order::{self, EVERYTHING};
use super::{PageView, resync};
use crate::css::{css, tw};
use crate::folders;
use crate::fonts::SANS;
use crate::layers::Menus;
use crate::motion;
use crate::parts::Parts;
use crate::primitives::balanced::{longest_word, width_of};
use crate::primitives::scrollbar::Scroller;
use crate::primitives::{Button, EmptyState, hairline, text, tracked};
use crate::selection::Kind;
use crate::shelf::{self, Changed};
use crate::song_list::{Plays, SongList};
use crate::songs;
use crate::theme::Tokens;
use crate::words::Words;

/// The songs are in the order of the page of all the songs.
const SORT: &str = "songsPage";

pub struct FolderPage {
    parts: Parts,
    path: String,
    list: Entity<SongList>,
    filter: &'static str,
    /// The order, by the view's name.
    sort: String,
    /// The library has changed since it was read.
    is_stale: bool,
    is_read: bool,
    reading: Task<()>,
    scroll: Scroller,
}

impl FolderPage {
    pub fn new(path: &str, parts: &Parts, cx: &mut Context<Self>) -> Self {
        cx.subscribe(&parts.shelf, |page, _, Changed(batch), cx| {
            if batch.music_folders || batch.refreshes_songs(&page.sort) {
                page.is_stale = true;
                cx.notify();
            }
        })
        .detach();
        cx.observe(&parts.selection, |_, _, cx| cx.notify()).detach();
        let source = Kind::Folders.source(path);
        Self {
            path: path.to_owned(),
            list: cx.new(|cx| SongList::new(parts, Plays::List(source), cx).with_tracks()),
            filter: EVERYTHING,
            sort: parts.sort(SORT, "aToZ", cx),
            is_stale: true,
            is_read: false,
            reading: Task::ready(()),
            scroll: Scroller::default(),
            parts: parts.clone(),
        }
    }

    /// Reads it again; what is on screen stays there until then.
    fn read(&mut self, cx: &mut Context<Self>) {
        self.is_stale = false;
        let (path, filter, sort) = (self.path.clone(), self.filter, self.sort.clone());
        let shelf = self.parts.shelf.clone();
        self.reading = shelf::ask(
            self,
            &shelf,
            cx,
            move |reader| songs::arranged(reader, &folders::songs_of(reader, &[path])?, filter, &sort),
            |page, songs, cx| {
                match songs {
                    Ok(songs) => page.list.update(cx, |list, cx| list.show(songs, cx)),
                    Err(error) => log::warn!("a folder: {error}"),
                }
                page.is_read = true;
                cx.notify();
            },
        );
    }

    /// Reads another list in place of this one, from its top.
    fn turn(&mut self, cx: &mut Context<Self>) {
        self.scroll.to_top();
        self.is_stale = true;
        cx.notify();
    }

    fn header(&self, window: &Window, cx: &mut Context<Self>) -> Div {
        let (t, words) = (cx.global::<Tokens>(), cx.global::<Words>());
        let selection = self.parts.selection.read(cx);
        let (chosen, is_choosing) = (selection.ids(Kind::Songs).len(), selection.is_on(Kind::Songs));
        let count = self.list.read(cx).songs().len();
        let is_empty = count == 0;
        let title = format!("'{}' {}", folders::split(&self.path).1, words.t("common.folder_one"));
        let stats = match chosen {
            0 if is_empty => None,
            0 => Some((words.count("common.songWithCount", count), 12.0, 16.0, t.ink)),
            chosen => Some((words.count("common.selectionWithCount", chosen), 14.0, 20.0, t.echo)),
        };
        // As 3.0.5's title, a text in a flex box: in a narrow window it wraps between its words and
        // is never narrower than the longest of them; the buttons beside it go past the page's edge.
        let font = Font { family: SANS.into(), weight: FontWeight::SEMIBOLD, ..window.text_style().font() };
        let stats_width =
            stats.as_ref().map_or(px(0.0), |(stats, size, ..)| width_of(stats, css(*size), &font, window) + tw(12.0));
        let narrowest = longest_word(&title, css(30.0), &font, window) + stats_width;
        let stats = stats.map(|(stats, size, line, color)| text(stats, size, line, 600.0, color));
        let parts = self.parts.clone();
        let more = Button::new("folder-more")
            .icon("more_horiz")
            .tooltip(words.t("common.moreOptions"))
            .on_open(move |button, window, cx| Menus::show_under(resync(&parts, cx), button, window, cx));
        let select = Button::new("songs-select")
            .icon(if is_choosing { "remove_done" } else { "checklist" })
            .active(is_choosing)
            .disabled(is_empty)
            .tooltip(words.t(if is_choosing { "common.unselectAll" } else { "common.select" }))
            .on_click(cx.listener(|page, _, _, cx| {
                page.parts.selection.update(cx, |selection, cx| selection.toggle_mode(Kind::Songs, cx));
            }));
        let play = |id: &'static str, icon: &'static str, key: &str, is_shuffled: bool| {
            let list = self.list.clone();
            Button::new(id)
                .icon(icon)
                .tooltip(words.t(key))
                .disabled(is_empty)
                .on_click(move |_, _, cx| list.read(cx).play_all(is_shuffled, cx))
        };
        let page = cx.weak_entity();
        let filter = order::filter(self.filter, words, {
            let page = page.clone();
            move |filter, _, cx| {
                let _ = page.update(cx, |page, cx| {
                    page.filter = filter;
                    page.turn(cx);
                });
            }
        });
        let sort = order::sort(&self.sort, None, words, move |sort, _, cx| {
            let _ = page.update(cx, |page, cx| {
                page.sort = sort.to_owned();
                page.parts.set_sort(SORT, sort, cx);
                page.turn(cx);
            });
        });
        let title = div()
            .min_w(narrowest)
            .flex()
            .items_center()
            .gap(tw(12.0))
            .child(tracked(text(title, 30.0, 34.0, 600.0, t.ink), -0.01).whitespace_normal().min_w_0())
            .children(stats.map(|stats| tracked(stats, -0.025).flex_none()));
        let buttons = div()
            .flex_none()
            .flex()
            .items_center()
            .gap(tw(4.0))
            .child(more)
            .child(select)
            .child(play("play-all", "play_arrow", "common.playAll", false))
            .child(play("play-shuffled", "shuffle", "common.shuffleAndPlay", true));
        let dropdowns = div().flex_none().flex().gap(tw(2.0)).child(filter).child(sort);
        let settled = motion::settled(self.scroll.handle(), cx);
        div()
            .relative()
            .when(settled > 0.0, |d| d.child(hairline(settled, t)))
            .flex_none()
            .flex()
            .items_center()
            .justify_between()
            .gap(tw(4.0))
            .pr(tw(4.0))
            .child(title)
            .child(div().flex_none().flex().items_center().gap(tw(6.0)).child(buttons).child(dropdowns))
    }
}

impl PageView for FolderPage {
    fn select_all(&mut self, cx: &mut Context<Self>) {
        self.list.update(cx, |list, cx| list.select_all(cx));
    }
}

impl Render for FolderPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.is_stale {
            self.read(cx);
        }
        let body = div().flex_1().min_h_0().mt(tw(8.0)).pb(tw(2.0)).flex().flex_col();
        let body = if self.list.read(cx).songs().is_empty() {
            let words = cx.global::<Words>();
            let empty = match self.filter {
                EVERYTHING => EmptyState::new("brightness_empty", words.t("playlist.empty")),
                _ => EmptyState::new("filter_list", words.t("searchPage.noResults")),
            };
            body.justify_center().when(self.is_read, |body| body.child(empty))
        } else {
            body.child(self.scroll.show("folder-scroll", self.list.clone(), cx))
        };
        let page = div().flex().flex_col().size_full().pl(css(26.0)).pr(tw(4.0)).pt(tw(6.0));
        page.child(self.header(window, cx)).child(body)
    }
}
