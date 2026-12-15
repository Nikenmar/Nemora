//! `Sidebar/Sidebar.tsx`: Home, the library, what is yours, and the three icons at the bottom. Under
//! 1024 px it narrows to icons.

use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;

use super::Size;
use crate::css::{css, tw};
use crate::navigation::{Navigation, Page};
use crate::primitives::focus::{focus, outline};
use crate::primitives::{Button, Size as ButtonSize, Variant, glyph, label, text};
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
    navigation: Entity<Navigation>,
    scroll: ScrollHandle,
}

impl Sidebar {
    pub fn new(navigation: Entity<Navigation>, cx: &mut Context<Self>) -> Self {
        cx.observe(&navigation, |_, _, cx| cx.notify()).detach();
        Self { navigation, scroll: ScrollHandle::new() }
    }

    fn link(&self, link: &'static Link, is_narrow: bool, window: &mut Window, cx: &mut Context<Self>) -> Stateful<Div> {
        let t = cx.global::<Tokens>().clone();
        let words = cx.global::<Words>().t(link.words);
        let is_open = *self.navigation.read(cx).page() == link.page;
        let id = ElementId::from(link.words);
        let focus = focus(&id, false, window, cx);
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
            .text_color(if is_open { t.on_accent } else { t.ink })
            .map(|d| if is_open { d.bg(t.accent) } else { d.hover(move |s| s.bg(hover)) })
            .track_focus(&focus.handle)
            .on_click(cx.listener(move |sidebar, _, _, cx| {
                sidebar.navigation.update(cx, |navigation, cx| navigation.open(link.page.clone(), cx));
            }))
            .child(glyph(link.icon, 20.0, is_open).text_color(if is_open { t.on_accent } else { t.ink_dim }))
            .when(!is_narrow, |d| d.child(label(words, 13.5, 18.0, 500.0).min_w_0().overflow_hidden().text_ellipsis()))
            .children(ring)
    }
}

impl Render for Sidebar {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = cx.global::<Tokens>().clone();
        let is_narrow = Size::of(window).is_narrow();
        let is_settings = matches!(self.navigation.read(cx).page(), Page::Settings { .. });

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
            .track_scroll(&self.scroll);
        for (title, links) in GROUPS {
            let header = title.filter(|_| !is_narrow).map(|title| {
                let words = cx.global::<Words>().t(title);
                div().flex_none().px(tw(3.0)).pb(tw(1.0)).pt(tw(4.0)).child(text(words, 11.5, 14.0, 400.0, t.ink_dim))
            });
            list =
                list.child(
                    div().flex_none().flex().flex_col().gap(tw(0.5)).children(header).child(
                        div().flex().flex_col().gap(tw(0.5)).children(
                            links.iter().map(|link| self.link(link, is_narrow, window, cx)).collect::<Vec<_>>(),
                        ),
                    ),
                );
        }

        let dock = |id: &'static str, icon: &'static str, words: &str| {
            Button::new(id).icon(icon).size(ButtonSize::Large).square(36.0).tooltip(cx.global::<Words>().t(words))
        };
        let settings = dock("dock-settings", "settings", "settingsPage.settings")
            .when(is_settings, |b| b.variant(Variant::Primary))
            .on_click(cx.listener(|sidebar, _, _, cx| {
                sidebar.navigation.update(cx, |navigation, cx| navigation.open(Page::Settings { section: None }, cx));
            }));
        // SongGuessr and the duels open with their games (docs/gpui/05-ui-port.md, U5).
        let docks = [
            dock("dock-songguessr", "graphic_eq", "songGuessr.dockName"),
            dock("dock-duel", "swords", "eloDuels.startDuel"),
            settings,
        ];
        let cell = |button: Button| div().flex_1().flex().justify_center().child(button);

        div()
            .flex_none()
            .w(css(if is_narrow { 72.0 } else { 216.0 }))
            .h_full()
            .flex()
            .flex_col()
            .bg(t.chrome)
            .child(list)
            .child(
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
