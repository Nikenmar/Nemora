//! The songs of a shelf as cards (`SongsPage/SongCard.tsx`): short ones with how long the song plays,
//! or large ones under their covers.

use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use nemora_app::sound::own_name;
use nemora_i18n::Options;

use super::{ROW_GROUP, SongList, artist};
use crate::covers::Stock;
use crate::css::{css, tw};
use crate::layers::Tip;
use crate::navigation::Page;
use crate::primitives::focus::{focus, outline};
use crate::primitives::link::{cut, link, piece};
use crate::primitives::touch::{Over, Touched, closer, lifted, popped, touch};
use crate::primitives::{Checkbox, glyph, sound_tag, tabular, text};
use crate::selection::Kind;
use crate::shell::placed;
use crate::songs::SongItem;
use crate::theme::Tokens;
use crate::words::Words;

/// The corners of a short card and of a large one's cover.
const SHORT: f32 = 6.0;
const LARGE: f32 = 8.0;

impl SongList {
    /// Short cards, so many in a line.
    pub(super) fn cards(&self, columns: usize, t: &Tokens, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let lines = self.lines(columns, tw(7.0), |at| {
            let card = self.card(at, t, window, cx).into_any_element();
            self.rising(at, card, window, cx)
        });
        lines.gap(tw(1.0))
    }

    /// Large cards, so many in a line.
    pub(super) fn tiles(&self, columns: usize, t: &Tokens, window: &mut Window, cx: &mut Context<Self>) -> Div {
        self.lines(columns, tw(5.0), |at| {
            let tile = self.tile(at, t, window, cx).into_any_element();
            self.rising(at, tile, window, cx)
        })
    }

    /// The card, rising in if the list rises.
    fn rising(&self, at: usize, card: AnyElement, window: &Window, cx: &App) -> AnyElement {
        match &self.rises {
            Some(rising) => rising.tile(self.key(at), at, card, window, cx).into_any_element(),
            None => card,
        }
    }

    fn lines(&self, columns: usize, gap: Pixels, mut card: impl FnMut(usize) -> AnyElement) -> Div {
        let count = self.songs.len().min(self.most);
        let mut lines = placed(div(), &SongList::outer_box()).flex().flex_col();
        for first in (0..count).step_by(columns) {
            let mut line = div().w_full().flex().gap(gap);
            for at in first..first + columns {
                // A place without a song keeps the others as narrow as they are above.
                line = line.child(if at < count { card(at) } else { div().flex_1().into_any_element() });
            }
            lines = lines.child(line);
        }
        lines
    }

    /// What every card answers to.
    fn base(&self, at: usize, song: &SongItem, window: &mut Window, cx: &mut Context<Self>) -> Stateful<Div> {
        let focus = focus(&self.key(at), window, cx);
        let ring = focus.visible.then(|| outline(-2.0, Some(SHORT), 0.0, window, cx));
        let touch = touch(&self.key(at), window, cx);
        let card = focus.handle.clone();
        div()
            .id(self.key(at))
            .touched(&touch)
            .debug_selector(|| format!("{}-{at}", self.name))
            .group(ROW_GROUP)
            .relative()
            .flex_1()
            .min_w_0()
            .flex()
            .cursor_pointer()
            .track_focus(&focus.handle)
            .on_click(cx.listener(move |list, event, window, cx| list.click(at, &card, event, window, cx)))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |list, event: &MouseDownEvent, window, cx| {
                    cx.stop_propagation();
                    list.show_menu(at, event.position, window, cx);
                }),
            )
            .when(song.is_blocked, |d| {
                let title = Options::new().text("title", song.title.to_string());
                let words = cx.global::<Words>().with("notifications.songBlacklisted", &title);
                d.child(Tip::new(("song-blocked", at), words))
            })
            .children(ring)
    }

    /// The cover with what lies over it: the button of the song, or the mark of its being chosen.
    fn card_cover(
        &self,
        at: usize,
        song: &SongItem,
        (corner, button_at): (f32, f32),
        t: &Tokens,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let selection = self.parts.selection.read(cx);
        let (is_choosing, is_chosen) = (selection.is_on(Kind::Songs), selection.has(Kind::Songs, &song.id));
        let key = self.key(at);
        let on_card = *touch(&key, window, cx).read(cx);
        let is_playing = self.is_current(song) && self.shown.is_playing;
        let has_button = !is_choosing && (is_playing || on_card.is_over);
        let button = if is_choosing {
            let (parts, id) = (self.parts.clone(), song.id.clone());
            let check = Checkbox::new(("song-check", at), is_chosen).on_change(move |_, _, cx| {
                cx.stop_propagation();
                parts.selection.update(cx, |selection, cx| selection.toggle(Kind::Songs, &id, cx));
            });
            div().absolute().bottom(tw(2.0)).right(tw(2.0)).child(check).into_any_element()
        } else {
            let button = self.card_button(at, is_playing, t, cx).bottom(tw(button_at)).right(tw(button_at));
            let key = (self.key(at), "play").into();
            Over::cover(has_button).draw(key, button, window, cx).into_any_element()
        };
        let picture = self.kept(at, self.parts.covers.picture(song.cover.as_deref(), Stock::Song, px(0.0)));
        let picture = closer(&key, on_card, picture, window, cx);
        div()
            .when(has_button, |d| d.debug_selector(|| format!("{}-with-play-{at}", self.name)))
            .relative()
            .flex_none()
            .rounded(css(corner))
            .bg(t.surface_2)
            .child(div().size_full().rounded(css(corner)).overflow_hidden().child(picture))
            .when(song.is_blocked, |d| {
                d.child(div().absolute().inset_0().rounded(css(corner)).bg(Rgba { a: 0.5, ..t.shade }))
            })
            .child(button)
            .when(is_chosen, |d| d.child(outline(2.0, Some(corner), 0.0, window, cx)))
    }

    /// The title, which opens the song's page, and what its sound is called.
    fn card_title(&self, at: usize, song: &SongItem, t: &Tokens, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let tag = song.version_tag().or_else(|| self.shown.sounds.own_of(&song.id).map(own_name));
        let (open, page) = (self.parts.clone(), Page::Song { id: song.id.to_string() });
        let ink = if self.is_current(song) { t.echo } else { t.ink };
        let title = link(
            ("song-title", at),
            cut(text(song.title.clone(), 13.5, 18.0, 500.0, ink)),
            move |_, cx| {
                cx.stop_propagation();
                open.open(page.clone(), cx);
            },
            window,
            cx,
        );
        let title = title.child(Tip::of_cut_text(("song-title-tip", at), song.title.clone()));
        let tag = sound_tag((self.key(at), "tag"), tag, |tag| text(tag, 12.5, 18.0, 400.0, t.ink_dim).flex_none());
        div().flex().min_w_0().gap(css(4.0)).child(title).child(tag)
    }

    /// The cover, the words, the heart and how long the song plays, in a line.
    fn card(&self, at: usize, t: &Tokens, window: &mut Window, cx: &mut Context<Self>) -> Stateful<Div> {
        let songs = self.songs.clone();
        let song = &songs[at];
        let words = cx.global::<Words>().clone();
        let info = div()
            .flex_1()
            .min_w_0()
            .px(tw(0.5))
            .child(self.card_title(at, song, t, window, cx))
            .child(self.second_line(at, song, t, &words, window, cx).mt(tw(0.5)));
        let length = tabular(text(song.duration.clone(), 12.0, 16.0, 400.0, t.ink_dim)).flex_none();
        let hover = t.glass_hover;
        let cover = self.card_cover(at, song, (SHORT, 1.0), t, window, cx).size(tw(12.0));
        let cover = self.lifted(at, cover, window, cx);
        self.base(at, song, window, cx)
            .items_center()
            .gap(tw(3.0))
            .py(tw(1.5))
            .pr(tw(2.0))
            .rounded(css(SHORT))
            .hover(move |s| s.bg(hover))
            .child(cover)
            .child(info)
            .child(self.heart(at, song, t, &words, window, cx))
            .child(length)
    }

    /// The cover over the words.
    fn tile(&self, at: usize, t: &Tokens, window: &mut Window, cx: &mut Context<Self>) -> Stateful<Div> {
        let songs = self.songs.clone();
        let song = &songs[at];
        let words = cx.global::<Words>().clone();
        let badge = if self.is_current(song) {
            Some("song.playingNow")
        } else if self.shown.next.as_deref() == Some(song.id.as_ref()) {
            Some("song.playingNext")
        } else {
            song.is_blocked.then_some("song.blacklisted")
        };
        let badge = badge.map(|badge| {
            text(words.t(badge), 11.5, 14.0, 500.0, t.on_media)
                .absolute()
                .left(tw(2.0))
                .top(tw(2.0))
                .px(tw(2.0))
                .py(tw(0.5))
                .rounded_full()
                .bg(Rgba { a: 0.6, ..t.shade })
                .backdrop_blur(css(4.0))
        });
        let mut cover = self.card_cover(at, song, (LARGE, 2.0), t, window, cx).w_full();
        cover.style().aspect_ratio = Some(1.0);
        let mut artists = div().flex().min_w_0().overflow_hidden().mt(tw(0.5)).h(css(16.0));
        if song.artists.is_empty() {
            artists = artists.child(text(words.t("common.unknownArtist"), 12.0, 16.0, 400.0, t.ink_dim));
        }
        for (number, name) in song.artists.iter().enumerate() {
            if number > 0 {
                let comma = text(",", 12.0, 16.0, 400.0, t.ink_dim).mr(tw(1.0));
                artists = artists.child(piece(comma, number * 2 - 1));
            }
            let name = artist(("song-artist", at * 100 + number), name, t, &self.parts, window, cx);
            artists = artists.child(piece(name, number * 2));
        }
        let info = div().min_w_0().px(tw(0.5)).child(self.card_title(at, song, t, window, cx)).child(artists);
        let cover = cover.child(self.tile_heart(at, song, t, &words, window, cx)).children(badge);
        let cover = self.lifted(at, cover, window, cx);
        self.base(at, song, window, cx).flex_col().gap(tw(2.0)).child(cover).child(info)
    }

    fn lifted(&self, at: usize, cover: Div, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let id = self.key(at);
        let touch = *touch(&id, window, cx).read(cx);
        lifted(&id, touch, false, cover, window, cx)
    }

    /// The heart over a large cover, there while the mouse is on the card or the song is a favourite.
    fn tile_heart(
        &self,
        at: usize,
        song: &SongItem,
        t: &Tokens,
        words: &Words,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let is_liked = self.is_liked(song);
        let heart = popped((self.key(at), "pop"), is_liked, window, cx);
        let tip = words.t(if is_liked { "song.likedThisSong" } else { "song.dislikedThisSong" });
        div()
            .id(("song-heart", at))
            .debug_selector(|| format!("{}-heart-{at}", self.name))
            .absolute()
            .right(tw(2.0))
            .top(tw(2.0))
            .size(tw(7.0))
            .flex()
            .items_center()
            .justify_center()
            .rounded_full()
            .bg(Rgba { a: 0.5, ..t.shade })
            .backdrop_blur(css(4.0))
            .text_color(t.on_media)
            .when(!is_liked, |d| d.opacity(0.0).group_hover(ROW_GROUP, |s| s.opacity(1.0)))
            .on_click(cx.listener(move |list, _, _, cx| list.like(at, cx)))
            .child(group(glyph("favorite", 16.0, is_liked)).scale(heart.scale))
            .children(heart.ring(cx))
            .child(Tip::new(("song-heart-tip", at), tip))
    }

    /// The button over the cover, there while the mouse is on the card or the song plays.
    fn card_button(&self, at: usize, is_playing: bool, t: &Tokens, cx: &mut Context<Self>) -> Stateful<Div> {
        let shadow = BoxShadow::new(px(0.0), css(6.0), Rgba { a: 0.4, ..t.shade }.into()).blur_radius(css(18.0) / 2.0);
        div()
            .id(("song-play", at))
            .debug_selector(|| format!("{}-play-{at}", self.name))
            .absolute()
            .size(tw(10.0))
            .flex()
            .items_center()
            .justify_center()
            .rounded_full()
            .bg(t.accent)
            .text_color(t.on_accent)
            .shadow(vec![shadow])
            .on_click(cx.listener(move |list, _, window, cx| {
                cx.stop_propagation();
                list.play(at, window, cx);
            }))
            .child(glyph(if is_playing { "pause" } else { "play_arrow" }, 24.0, true))
    }
}
