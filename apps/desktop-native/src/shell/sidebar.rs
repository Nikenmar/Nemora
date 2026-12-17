//! `Sidebar/Sidebar.tsx`: Home, the library, what is yours, and the three icons at the bottom. Under
//! 1024 px it narrows to icons.

use std::cell::RefCell;
use std::rc::Rc;

use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;

use super::Size;
use crate::css::{css, tw};
use crate::deck::Deck;
use crate::drag::Dragged;
use crate::games::{Game, Games};
use crate::layers::{Menu, MenuItem, Menus, Tip};
use crate::motion::{self, Curve, Glide, Timing, glide, ms};
use crate::navigation::Page;
use crate::parts::Parts;
use crate::pins::Pinned;
use crate::primitives::focus::{focus, outline};
use crate::primitives::link::cut;
use crate::primitives::{Button, Size as ButtonSize, Variant, glyph, label, text};
use crate::prompts::add_to_playlists;
use crate::theme::Tokens;
use crate::words::Words;

struct Link {
    page: Page,
    icon: &'static str,
    /// The key of its words.
    words: &'static str,
}

const fn link(page: Page, icon: &'static str, words: &'static str) -> Link {
    Link { page, icon, words }
}

const HOME: [Link; 1] = [link(Page::Home, "home", "sideBar.home")];
const LIBRARY: [Link; 5] = [
    link(Page::Songs, "music_note", "common.song_other"),
    link(Page::Artists, "group", "common.artist_other"),
    link(Page::Albums, "album", "common.album_other"),
    link(Page::Genres, "category", "common.genre_other"),
    link(Page::Folders, "folder", "common.folder_other"),
];
const YOURS: [Link; 4] = [
    link(Page::Playlists, "queue_music", "common.playlist_other"),
    link(Page::Tierlists, "leaderboard", "sideBar.tierlists"),
    link(Page::Stats, "monitoring", "sideBar.stats"),
    link(Page::TasteMap, "explore", "tasteMap.title"),
];

/// The groups with the key of their title.
const GROUPS: [(Option<&str>, &[Link]); 3] =
    [(None, &HOME), (Some("sideBar.library"), &LIBRARY), (Some("sideBar.yours"), &YOURS)];

pub struct Sidebar {
    parts: Parts,
    games: Entity<Games>,
    /// How many duels the user has earned.
    waiting_duels: usize,
    hides_taste_map: bool,
    scroll: ScrollHandle,
    pill: Rc<RefCell<Pill>>,
}

/// The one mark of the open page, which slides from link to link.
#[derive(Default)]
struct Pill {
    /// Where the link of the open page is in this frame, if it has one.
    link: Option<Bounds<Pixels>>,
    top: Glide<Pixels>,
    opacity: Glide<f32>,
    /// Its place and size when it last had a link to be on.
    last: Bounds<Pixels>,
}

impl Sidebar {
    pub fn new(parts: Parts, games: Entity<Games>, cx: &mut Context<Self>) -> Self {
        cx.observe(&games, |_, _, cx| cx.notify()).detach();
        cx.observe(&parts.navigation, |_, _, cx| cx.notify()).detach();
        cx.observe(&parts.pins, |_, _, cx| cx.notify()).detach();
        let hides_taste_map = |deck: &Entity<Deck>, cx: &App| deck.read(cx).bar().preferences.hides_taste_map;
        cx.observe(&parts.deck, move |sidebar, deck, cx| {
            let hides = hides_taste_map(&deck, cx);
            let waiting = deck.read(cx).bar().settings.waiting_duels;
            if (sidebar.hides_taste_map, sidebar.waiting_duels) != (hides, waiting) {
                (sidebar.hides_taste_map, sidebar.waiting_duels) = (hides, waiting);
                cx.notify();
            }
        })
        .detach();
        let waiting_duels = parts.deck.read(cx).bar().settings.waiting_duels;
        let hides_taste_map = hides_taste_map(&parts.deck, cx);
        Self { parts, games, waiting_duels, hides_taste_map, scroll: ScrollHandle::new(), pill: Rc::default() }
    }

    /// A playlist of the user's, with the way to take it out of here in its menu.
    fn pinned(&self, playlist: &Pinned, window: &mut Window, cx: &mut Context<Self>) -> Stateful<Div> {
        let t = cx.global::<Tokens>().clone();
        let page = Page::Playlist { id: playlist.id.clone() };
        let is_open = *self.parts.navigation.read(cx).page() == page;
        let id = ElementId::from(SharedString::from(format!("pinned-{}", playlist.id)));
        let focus = focus(&id, window, cx);
        let ring = focus.visible.then(|| outline(-2.0, None, 0.0, window, cx));
        let cover = self.parts.covers.cover(playlist.cover.as_deref(), playlist.stock(), css(22.0), window);
        let (hover, over) = (t.surface_2, t.accent_soft);
        div()
            .id(id)
            .debug_selector(|| "pinned-playlist".into())
            .flex_none()
            .relative()
            .h(tw(8.0))
            .w_full()
            .rounded_full()
            .flex()
            .items_center()
            .gap(tw(2.5))
            .px(tw(3.0))
            .cursor_pointer()
            .when(is_open, |d| d.bg(t.surface_2))
            .hover(move |s| s.bg(hover))
            .track_focus(&focus.handle)
            .on_click(cx.listener(move |sidebar, _, _, cx| sidebar.parts.open(page.clone(), cx)))
            .drag_over::<Dragged>(move |s, _, _, _| s.bg(over))
            .on_drop({
                let (parts, id) = (self.parts.clone(), playlist.id.clone());
                move |dragged: &Dragged, _, cx| add_to_playlists::add(dragged.songs.clone(), id.clone(), &parts, cx)
            })
            .on_mouse_down(MouseButton::Right, {
                let (pins, id) = (self.parts.pins.clone(), playlist.id.clone());
                move |event, window, cx| {
                    cx.stop_propagation();
                    let (pins, id) = (pins.clone(), id.clone());
                    let unpin = MenuItem::new(cx.global::<Words>().t("sideBar.unpin"), move |_, cx| {
                        pins.update(cx, |pins, cx| pins.toggle(&id, cx));
                    });
                    Menus::show(Menu::new().item(unpin.icon("keep_off")), event.position, window, cx);
                }
            })
            .children(cover.map(|cover| img(cover).flex_none().size(css(22.0)).rounded(css(4.0))))
            .child(
                cut(text(playlist.name.clone(), 12.5, 18.0, 400.0, t.ink))
                    .child(Tip::of_cut_text(format!("pinned-name-{}", playlist.id), playlist.name.clone())),
            )
            .children(ring)
    }

    /// `EloDuelDock.tsx`: the button of the duels, with how many are earned, or a dot for one put
    /// away. It is not there while a duel is open.
    fn duel_dock(&self, t: &Tokens, cx: &mut Context<Self>) -> Option<AnyElement> {
        let games = self.games.read(cx);
        let (has_duel, is_finding, waiting) = (games.duel().is_some(), games.is_finding(), self.waiting_duels);
        if games.shown() == Some(Game::Duel) {
            return None;
        }
        let words = cx.global::<Words>();
        let name = match (has_duel, waiting) {
            (true, _) => words.t("eloDuels.resumeDuel"),
            (false, 0) => words.t("eloDuels.startDuel"),
            (false, waiting) => words.count("eloDuels.maximize", waiting),
        };
        let button = Button::new("dock-duel")
            .icon(if is_finding { "progress_activity" } else { "swords" })
            .turning(is_finding, Curve::Linear)
            .size(ButtonSize::Large)
            .square(36.0)
            .tooltip(name)
            .on_click(cx.listener(|sidebar, _, window, cx| {
                sidebar.games.update(cx, |games, cx| games.open_duel(window, cx));
            }));
        let count = (waiting > 0).then(|| {
            let count = if waiting > 99 { "99+".to_owned() } else { waiting.to_string() };
            text(count, 10.0, 10.0, 600.0, t.on_accent)
                .debug_selector(|| "dock-duel-count".into())
                .absolute()
                .right(tw(-0.5))
                .top(tw(-0.5))
                .flex()
                .items_center()
                .justify_center()
                .h(tw(4.0))
                .min_w(tw(4.0))
                .px(tw(1.0))
                .rounded_full()
                .bg(t.accent)
        });
        let dot = (has_duel && waiting == 0).then(|| put_away_dot("dock-duel-dot", t));
        Some(div().relative().child(button).children(count).children(dot).into_any_element())
    }

    /// `SongGuessrDock.tsx`: the button of Song Guessr, with a dot for a game put away. It is not
    /// there while the game is open.
    fn guessr_dock(&self, t: &Tokens, cx: &mut Context<Self>) -> Option<AnyElement> {
        let games = self.games.read(cx);
        if games.shown() == Some(Game::Guessr) {
            return None;
        }
        let dot = games.guessr().is_some().then(|| put_away_dot("dock-songguessr-dot", t));
        let button = Button::new("dock-songguessr")
            .icon("graphic_eq")
            .size(ButtonSize::Large)
            .square(36.0)
            .tooltip(cx.global::<Words>().t("songGuessr.dockName"))
            .on_click(cx.listener(|sidebar, _, window, cx| {
                sidebar.games.update(cx, |games, cx| games.open_guessr(window, cx));
            }));
        Some(div().relative().child(button).children(dot).into_any_element())
    }

    /// The mark of the open page, under the links.
    fn pill(&self, color: Rgba) -> impl IntoElement + use<> {
        let pill = self.pill.clone();
        let begin = {
            let pill = pill.clone();
            move |_: Bounds<Pixels>, _: &mut Window, _: &mut App| pill.borrow_mut().link = None
        };
        let paint = move |list: Bounds<Pixels>, (): (), window: &mut Window, cx: &mut App| {
            let pill = &mut *pill.borrow_mut();
            // Where it is in the list does not change as that is scrolled.
            pill.last = pill.link.map_or(pill.last, |link| link - list.origin);
            let opacity = if pill.link.is_some() { 1.0 } else { 0.0 };
            let timing = Timing::new(motion::MEDIUM, Curve::Spring);
            let opacity = pill.opacity.to(opacity, timing, window, cx).clamp(0.0, 1.0);
            let top = pill.top.to(pill.last.top(), timing, window, cx);
            let shown = Bounds { origin: point(pill.last.left(), top), size: pill.last.size } + list.origin;
            let color = Hsla::from(color).opacity(opacity);
            window.paint_quad(fill(shown, color).corner_radii(shown.size.height / 2.0));
        };
        canvas(begin, paint).absolute().top_0().left_0()
    }

    fn link(&self, link: &'static Link, is_narrow: bool, window: &mut Window, cx: &mut Context<Self>) -> Stateful<Div> {
        let t = cx.global::<Tokens>().clone();
        let words = cx.global::<Words>().t(link.words);
        let is_open = *self.parts.navigation.read(cx).page() == link.page;
        let id = ElementId::from(link.words);
        let timing = Timing::new(ms(150), Curve::Colour);
        let inks = if is_open { (t.on_accent, t.on_accent) } else { (t.ink, t.ink_dim) };
        let ink = glide((id.clone(), "ink"), Hsla::from(inks.0), timing, window, cx);
        let sign = glide((id.clone(), "sign"), Hsla::from(inks.1), timing, window, cx);
        let pill = self.pill.clone();
        let place = canvas(move |bounds, _, _| pill.borrow_mut().link = Some(bounds), |_, _, _, _| ());
        let focus = focus(&id, window, cx);
        let ring = focus.visible.then(|| outline(-2.0, None, 0.0, window, cx));
        let hover = t.surface_2;
        div()
            .id(id)
            .debug_selector(|| format!("sidebar-{}", link.icon))
            .flex_none()
            .relative()
            .h(css(34.0))
            .w_full()
            .rounded_full()
            .flex()
            .items_center()
            .map(|d| if is_narrow { d.justify_center() } else { d.px(tw(3.0)).gap(tw(3.0)) })
            .cursor_pointer()
            .text_color(ink)
            .map(|d| {
                if is_open {
                    d.child(place.absolute().top_0().left_0().size_full())
                } else {
                    d.hover(move |s| s.bg(hover))
                }
            })
            .track_focus(&focus.handle)
            .on_click(cx.listener(move |sidebar, _, _, cx| {
                sidebar.parts.navigation.update(cx, |navigation, cx| navigation.open(link.page.clone(), cx));
            }))
            .child(glyph(link.icon, 20.0, is_open).text_color(sign))
            .when(!is_narrow, |d| d.child(label(words, 13.5, 18.0, 500.0).min_w_0().overflow_hidden().text_ellipsis()))
            .children(ring)
    }
}

impl Render for Sidebar {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = cx.global::<Tokens>().clone();
        let is_narrow = Size::of(window).is_narrow();
        let is_settings = matches!(self.parts.navigation.read(cx).page(), Page::Settings { .. });

        let mut list = div()
            .id("sidebar-links")
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .px(tw(2.5))
            .pt(tw(2.5))
            .pb(tw(2.0))
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .child(self.pill(t.accent));
        let header = |title: &str, cx: &App| {
            let words = cx.global::<Words>().t(title);
            div().flex_none().px(tw(3.0)).pb(tw(1.0)).pt(tw(4.0)).child(text(words, 11.5, 14.0, 400.0, t.ink_dim))
        };
        let is_shown = |link: &&Link| !self.hides_taste_map || link.page != Page::TasteMap;
        for (title, links) in GROUPS {
            let header = title.filter(|_| !is_narrow).map(|title| header(title, cx));
            list = list.child(
                div().flex_none().flex().flex_col().gap(tw(0.5)).children(header).child(
                    div().flex().flex_col().gap(tw(0.5)).children(
                        links
                            .iter()
                            .filter(is_shown)
                            .map(|link| self.link(link, is_narrow, window, cx))
                            .collect::<Vec<_>>(),
                    ),
                ),
            );
        }

        let pinned = self.parts.pins.read(cx).pinned().to_vec();
        if !pinned.is_empty() && !is_narrow {
            let links: Vec<_> = pinned.iter().map(|playlist| self.pinned(playlist, window, cx)).collect();
            list = list.child(
                div()
                    .flex_none()
                    .flex()
                    .flex_col()
                    .gap(tw(0.5))
                    .child(header("sideBar.pinned", cx))
                    .child(div().flex().flex_col().gap(tw(0.5)).children(links)),
            );
        }

        let settings = Button::new("dock-settings")
            .icon("settings")
            .size(ButtonSize::Large)
            .square(36.0)
            .tooltip(cx.global::<Words>().t("settingsPage.settings"))
            .when(is_settings, |b| b.variant(Variant::Primary))
            .on_click(cx.listener(|sidebar, _, _, cx| {
                sidebar
                    .parts
                    .navigation
                    .update(cx, |navigation, cx| navigation.open(Page::Settings { section: None }, cx));
            }));
        let cell = |button: Option<AnyElement>| div().flex_1().flex().justify_center().children(button);
        let docks = [self.guessr_dock(&t, cx), self.duel_dock(&t, cx), Some(settings.into_any_element())];

        div().flex_none().w(Size::of(window).sidebar()).h_full().flex().flex_col().bg(t.chrome).child(list).child(
            div()
                .flex_none()
                .w_full()
                .flex()
                .when(is_narrow, |d| d.flex_col().gap(tw(1.0)))
                .border_t(px(1.0))
                .border_color(t.line)
                .px(tw(2.5))
                .py(tw(2.0))
                .children(docks.map(cell)),
        )
    }
}

/// A game waits where it was left.
fn put_away_dot(name: &'static str, t: &Tokens) -> Div {
    let dot = div().debug_selector(|| name.into()).absolute().right(tw(1.5)).top(tw(1.5));
    dot.size(tw(1.5)).rounded_full().bg(t.echo)
}
