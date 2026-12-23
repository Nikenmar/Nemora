//! What Nemora picks for the user, a shelf with a tab for every list (`ForYouShelf.tsx`). Rediscover
//! is the playlist of that name, the one of the day this Home was opened on. Every list stands in
//! its own order: 3.0.5 has Rediscover in that of the Songs page, where the newest always came first.

use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;

use super::{Room, SHELF, shelf_head};
use crate::css::{css, tw};
use crate::navigation::Page;
use crate::parts::Parts;
use crate::primitives::focus::{focus, outline};
use crate::primitives::{Button, Size, Variant, label, text};
use crate::selection::Kind;
use crate::shelf::{self, Changed};
use crate::song_list::{Plays, SongList};
use crate::songs::{self, ADDED_ORDER};
use crate::theme::Tokens;
use crate::things;
use crate::words::Words;

const REDISCOVER: &str = "rediscover";
const PLAYLIST: &str = "Rediscover";

pub struct ForYou {
    parts: Parts,
    /// The songs of the Rediscover playlist.
    rediscover: Vec<String>,
    active: &'static str,
    list: Entity<SongList>,
    /// The tab and the songs the list was read for.
    shown: Option<(&'static str, Vec<String>)>,
    /// Rediscover was read, or could not be.
    is_read: bool,
    reading: Task<()>,
    finding: Task<()>,
}

impl ForYou {
    pub fn new(parts: &Parts, cx: &mut Context<Self>) -> Self {
        cx.observe(&parts.picks, |shelf, _, cx| shelf.read(false, cx)).detach();
        cx.subscribe(&parts.shelf, |shelf, _, Changed(batch), cx| {
            if batch.refreshes_playlist(PLAYLIST) {
                shelf.find(false, cx);
            }
            if batch.songs_structural || batch.song_likes || batch.blacklist {
                shelf.read(true, cx);
            }
        })
        .detach();
        parts.picks.update(cx, |picks, cx| picks.load_lists(cx));
        let mut shelf = Self {
            parts: parts.clone(),
            rediscover: Vec::new(),
            active: REDISCOVER,
            list: cx.new(|cx| SongList::new(parts, Plays::Song, cx).in_tiles().named("for-you-song")),
            shown: None,
            is_read: false,
            reading: Task::ready(()),
            finding: Task::ready(()),
        };
        shelf.find(true, cx);
        shelf
    }

    /// Whether the shelf knows what to show: Home waits for that, so it opens with today's list.
    pub fn is_read(&self) -> bool {
        self.is_read
    }

    /// Its cards rise in, one after another (the first Home of a session).
    pub fn rise(&self, cx: &mut App) {
        self.list.update(cx, |list, _| list.rise());
    }

    /// Reads Rediscover; when Home opens, today's.
    fn find(&mut self, is_opening: bool, cx: &mut Context<Self>) {
        let shelf = self.parts.shelf.clone();
        self.finding = shelf::ask(
            self,
            &shelf,
            cx,
            move |reader| {
                if is_opening {
                    reader.begin_day();
                }
                let ids = things::songs_of(reader, Kind::Playlists, &[PLAYLIST.to_owned()])?;
                let songs = songs::shelf(reader, &ids, ADDED_ORDER, SHELF)?;
                Ok((ids, songs))
            },
            |shelf, found, cx| {
                let (ids, songs) = found.unwrap_or_else(|error| {
                    log::warn!("Rediscover: {error}");
                    Default::default()
                });
                if shelf.active == REDISCOVER && !ids.is_empty() {
                    shelf.shown = Some((REDISCOVER, ids.clone()));
                    shelf.reading = Task::ready(());
                    shelf.list.update(cx, |list, cx| list.show(songs, cx));
                }
                shelf.rediscover = ids;
                shelf.is_read = true;
                shelf.read(false, cx);
            },
        );
    }

    /// The lists there are, by name, with their songs.
    fn tabs(&self, cx: &App) -> Vec<(&'static str, Vec<String>)> {
        let mut tabs = Vec::new();
        if !self.rediscover.is_empty() {
            tabs.push((REDISCOVER, self.rediscover.clone()));
        }
        for (name, list) in self.parts.picks.read(cx).lists() {
            if name != REDISCOVER {
                tabs.push((name, list.entries.iter().map(|entry| entry.song_id.clone()).collect()));
            }
        }
        tabs
    }

    /// Reads the songs of the chosen tab, if they are others than shown or have changed.
    fn read(&mut self, is_changed: bool, cx: &mut Context<Self>) {
        cx.notify();
        let mut tabs = self.tabs(cx);
        if tabs.is_empty() {
            self.shown = None;
            return;
        }
        let (name, ids) = tabs.swap_remove(tabs.iter().position(|(name, _)| *name == self.active).unwrap_or(0));
        let wanted = Some((name, ids.clone()));
        if !is_changed && self.shown == wanted {
            return;
        }
        self.shown = wanted;
        let shelf = self.parts.shelf.clone();
        self.reading = shelf::ask(
            self,
            &shelf,
            cx,
            move |reader| songs::shelf(reader, &ids, ADDED_ORDER, SHELF),
            |shelf, songs, cx| match songs {
                Ok(songs) => shelf.list.update(cx, |list, cx| list.show(songs, cx)),
                Err(error) => log::warn!("a list for the user: {error}"),
            },
        );
    }

    fn tab(
        &self,
        name: &'static str,
        is_chosen: bool,
        t: &Tokens,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let id = ElementId::Name(format!("for-you-{name}").into());
        let focus = focus(&id, window, cx);
        let ring = focus.visible.then(|| outline(0.0, None, 0.0, window, cx));
        let (fill, ink) = if is_chosen { (t.accent, t.on_accent) } else { (t.surface_2, t.ink_dim) };
        let hover = t.ink;
        div()
            .id(id)
            .debug_selector(|| format!("for-you-{name}"))
            .relative()
            .flex_none()
            .h(tw(7.0))
            .px(tw(3.0))
            .flex()
            .items_center()
            .rounded_full()
            .cursor_pointer()
            .bg(fill)
            .text_color(ink)
            .when(!is_chosen, |d| d.hover(move |s| s.text_color(hover)))
            .track_focus(&focus.handle)
            .on_click(cx.listener(move |shelf, _, _, cx| {
                shelf.active = name;
                shelf.read(false, cx);
            }))
            .child(label(cx.global::<Words>().t(&format!("forYou.list.{name}")), 12.0, 16.0, 400.0))
            .children(ring)
    }
}

impl Render for ForYou {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some((chosen, _)) = self.shown.clone() else { return div() };
        let (t, words, room) = (cx.global::<Tokens>().clone(), cx.global::<Words>().clone(), Room::of(window));
        self.list.update(cx, |list, cx| list.show_columns(room.songs(), 1, cx));
        let is_wrapped = room.width <= 850.0;
        let names: Vec<&'static str> = self.tabs(cx).into_iter().map(|(name, _)| name).collect();
        let tabs: Vec<_> = names.into_iter().map(|name| self.tab(name, name == chosen, &t, window, cx)).collect();
        let tabs = div()
            .id("for-you-tabs")
            .min_w_0()
            .flex()
            .gap(tw(1.0))
            .map(|d| if is_wrapped { d.flex_wrap().gap_y(css(6.0)) } else { d.overflow_x_scroll() })
            .children(tabs);
        let title = div()
            .min_w_0()
            .flex()
            .items_center()
            .gap_x(tw(4.0))
            .when(is_wrapped, |d| d.flex_wrap().gap_y(css(6.0)))
            .child(text(words.t("forYou.title"), 20.0, 26.0, 600.0, t.ink).flex_none())
            .child(tabs);
        let page = if chosen == REDISCOVER {
            Page::Playlist { id: PLAYLIST.to_owned() }
        } else {
            Page::SmartList { id: chosen.to_owned() }
        };
        let parts = self.parts.clone();
        let all = Button::new("for-you-all")
            .label(words.t("common.showAll"))
            .variant(Variant::Ghost)
            .size(Size::Small)
            .on_click(move |_, _, cx| parts.open(page.clone(), cx));
        div()
            .mb(css(room.under))
            .child(shelf_head(title, Some(all)).when(is_wrapped, |d| d.items_start()))
            .child(div().pr(tw(4.0)).child(self.list.clone().cached_measured(SongList::outer_box())))
    }
}
