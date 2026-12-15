//! `SongsPage/SongsPage.tsx`: the whole library as a list. Its filter, selection and menus come with
//! the library (docs/gpui/05-ui-port.md, U3).

use std::rc::Rc;
use std::sync::Arc;

use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;

use crate::covers::{CoverCache, Stock};
use crate::css::{css, tw};
use crate::data::{Library, SongItem};
use crate::deck::Deck;
use crate::player::Press;
use crate::primitives::{Button, Dropdown, TitleContainer, Variant, tabular, text};
use crate::theme::Tokens;
use crate::words::Words;

pub struct SongsPage {
    deck: Entity<Deck>,
    covers: Rc<CoverCache>,
    songs: Arc<Vec<SongItem>>,
    /// The order, by the view's name.
    sort: String,
    scroll: UniformListScrollHandle,
}

impl SongsPage {
    pub fn new(library: &Library, deck: Entity<Deck>, covers: Rc<CoverCache>) -> Self {
        Self {
            deck,
            covers,
            songs: Arc::new(library.songs.clone()),
            sort: library.songs_sort.clone(),
            scroll: UniformListScrollHandle::new(),
        }
    }

    /// What plays from the page: its list as it is ordered, without the blocked songs.
    fn playable(&self) -> Vec<String> {
        self.songs.iter().filter(|song| !song.is_blocked).map(|song| song.id.clone()).collect()
    }

    fn play_all(&self, is_shuffled: bool, cx: &App) {
        self.deck.read(cx).press(Press::List { list: self.playable(), is_shuffled });
    }

    fn header(&self, cx: &mut Context<Self>) -> TitleContainer {
        let words = cx.global::<Words>();
        TitleContainer::new(words.t("common.song_other"))
            .meta(words.count("common.songWithCount", self.songs.len()))
            .button(
                Button::new("play-all")
                    .label(words.t("common.playAll"))
                    .icon("play_arrow")
                    .variant(Variant::Primary)
                    .on_click(cx.listener(|page, _, _, cx| page.play_all(false, cx))),
            )
            .button(
                Button::new("play-shuffled")
                    .label(words.t("common.shuffleAndPlay"))
                    .icon("shuffle")
                    .on_click(cx.listener(|page, _, _, cx| page.play_all(true, cx))),
            )
            .icon_button(Button::new("songs-select").icon("checklist"))
            .overflow()
            .dropdown(Dropdown::new("songs-filter", "filter_list", words.t("filterTypes.notSelected")))
            .dropdown(Dropdown::new("songs-sort", "swap_vert", words.song_sort(&self.sort)))
    }

    fn list(&self, cx: &mut Context<Self>) -> UniformList {
        let (songs, covers) = (self.songs.clone(), self.covers.clone());
        let page = cx.weak_entity();
        uniform_list("songs", songs.len(), move |range, window, cx| {
            let t = cx.global::<Tokens>().clone();
            range
                .map(|i| {
                    let song = &songs[i];
                    let cover = covers.cover(song.cover.as_deref(), Stock::Song, css(38.0), window);
                    let (page, id) = (page.clone(), song.id.clone());
                    song_row(&t, song, cover)
                        .id(SharedString::from(song.id.clone()))
                        .debug_selector(|| format!("song-{i}"))
                        .on_click(move |event, _, cx| {
                            if event.click_count() == 2 {
                                let _ = page.update(cx, |page, cx| {
                                    let press = Press::Song { list: page.playable(), song: id.clone() };
                                    page.deck.read(cx).press(press);
                                });
                            }
                        })
                })
                .collect::<Vec<_>>()
        })
        .track_scroll(&self.scroll)
        .flex_1()
        .w_full()
    }
}

impl Render for SongsPage {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = cx.global::<Tokens>().clone();
        div().flex().flex_col().size_full().pl(css(26.0)).pr(tw(4.0)).pt(tw(5.0)).child(self.header(cx)).child(
            div()
                .relative()
                .flex_1()
                .min_h_0()
                .mt(tw(5.0))
                .flex()
                .flex_col()
                // Measured: the rows stop 12 CSS px plus the 9 px scrollbar short of the list.
                .pr(px(20.4))
                .child(self.list(cx))
                .child(div().absolute().top(px(0.9)).right(px(0.8)).w(px(7.0)).h(px(16.0)).rounded_full().bg(t.line)),
        )
    }
}

/// One song of a list (`SongCard.tsx` as a row).
fn song_row(t: &Tokens, song: &SongItem, cover: Option<Arc<RenderImage>>) -> Div {
    let cut = |text: Div| text.overflow_hidden().text_ellipsis();
    let cover = div()
        .flex_none()
        .size(css(38.0))
        .rounded(css(6.0))
        .bg(t.surface_2)
        .overflow_hidden()
        .when_some(cover, |d, cover| d.child(img(cover).size_full()));
    let info = div()
        .flex_1()
        .min_w_0()
        .flex()
        .flex_col()
        .gap(tw(0.5))
        .child(cut(text(song.title.clone(), 13.5, 18.0, 500.0, t.ink).h(css(18.0))))
        .child(cut(text(song.artists.clone(), 12.0, 16.0, 400.0, t.ink_dim)));
    let number = |content: &str, width: f32, color: Rgba| {
        let content = tabular(text(content.to_owned(), 12.0, 16.0, 400.0, color));
        div().flex_none().w(css(width)).flex().justify_end().child(content)
    };
    let row = div()
        .flex_1()
        .min_w_0()
        .flex()
        .items_center()
        .gap(tw(4.0))
        .child(info)
        // Measured: the album column's share of the row in the reference.
        .child(div().flex_none().w(px(404.2)).child(cut(text(song.album.clone(), 12.0, 16.0, 400.0, t.ink_dim))))
        .child(number(&song.year, 44.0, t.ink_faint))
        .child(div().flex_none().w(css(28.0)))
        .child(number(&song.duration, 48.0, t.ink_dim));
    div().h(css(52.0)).child(
        div()
            .h(css(50.0))
            .w_full()
            .rounded(css(8.0))
            .flex()
            .items_center()
            .px(css(10.0))
            .gap(css(14.0))
            .child(cover)
            .child(row),
    )
}
