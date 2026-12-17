//! `FullScreenPlayer/`: the playing song over the whole screen, its cover blurred behind it.

use std::time::Duration;

use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use nemora_shell::shellops::{ScreenSleepState, allow_screen_sleeping, stop_screen_sleeping};
use nemora_shell::system::read_power_state;

use super::ambient::Ambient;
use super::backdrop::Backdrop;
use super::controls::{PlayButton, volume_icon, volume_slider};
use super::faces::faces;
use super::lyrics_view::LyricsView;
use super::seek_bar::SeekBar;
use super::spectrum::SpectrumBars;
use super::up_next;
use crate::covers::Stock;
use crate::css::{css, tw};
use crate::filter::Filter;
use crate::layers::Tip;
use crate::lyrics::{Found, Lyrics};
use crate::motion::{Curve, LONG, Timing, landing};
use crate::parts::Parts;
use crate::player::{Bar, Press};
use crate::primitives::link::cut;
use crate::primitives::{Button, Size, Variant, tabular, text};
use crate::shapes::Shape;
use crate::theme::Tokens;
use crate::timing::Stillness;
use crate::words::Words;

/// The volume goes after the mouse has been still for this long.
const IDLE: Duration = Duration::from_secs(4);
/// The side of the cover and of its column, in CSS pixels.
const COLUMN: f32 = 384.0;

pub struct FullScreen {
    parts: Parts,
    seek_bar: Entity<SeekBar>,
    lyrics: Entity<LyricsView>,
    spectrum: Entity<SpectrumBars>,
    ambient: Entity<Ambient>,
    backdrop: Backdrop,
    /// The mouse has moved over it lately.
    is_mouse_active: bool,
    stillness: Stillness,
    /// Around the volume, which the keyboard shows too.
    volume_focus: FocusHandle,
    awake: ScreenSleepState,
    is_awake: bool,
}

impl FullScreen {
    pub fn new(parts: Parts, ambient: Entity<Ambient>, cx: &mut Context<Self>) -> Self {
        cx.observe(&ambient, |_, _, cx| cx.notify()).detach();
        let seek_bar = cx.new(|_| SeekBar::new(parts.deck.clone()));
        cx.observe(&seek_bar, |_, _, cx| cx.notify()).detach();
        cx.observe(&parts.up_next, |_, _, cx| cx.notify()).detach();
        cx.observe(&parts.faces, |_, _, cx| cx.notify()).detach();
        cx.observe(&parts.lyrics, |_, _, cx| cx.notify()).detach();
        cx.observe(&parts.deck, |full, _, cx| {
            full.hold_awake(cx);
            cx.notify();
        })
        .detach();
        cx.observe(&parts.shapes, |full, _, cx| {
            full.hold_awake(cx);
            full.rest(cx);
        })
        .detach();
        Self {
            lyrics: cx.new(|cx| LyricsView::new(parts.clone(), Shape::Full, cx)),
            spectrum: cx.new(|cx| SpectrumBars::new(parts.clone(), cx)),
            ambient,
            parts,
            seek_bar,
            backdrop: Backdrop::default(),
            is_mouse_active: false,
            stillness: Stillness::default(),
            volume_focus: cx.focus_handle(),
            awake: ScreenSleepState::default(),
            is_awake: false,
        }
    }

    /// The screen does not go dark while this is open, if the user wants so and the power is not the
    /// battery's.
    fn hold_awake(&mut self, cx: &App) {
        let is_open = self.parts.shapes.read(cx).shape() == Shape::Full;
        let is_wanted = is_open
            && self.parts.deck.read(cx).bar().preferences.keeps_screen_on
            && !read_power_state().is_ok_and(|power| power.is_on_battery_power);
        if is_wanted == self.is_awake {
            return;
        }
        self.is_awake = is_wanted;
        let held = if is_wanted { stop_screen_sleeping(&self.awake) } else { allow_screen_sleeping(&self.awake) };
        if let Err(error) = held {
            log::warn!("the screen's sleep: {error}");
        }
    }

    fn rest(&mut self, cx: &mut Context<Self>) {
        self.stillness.stop();
        self.is_mouse_active = false;
        cx.notify();
    }

    fn on_mouse_move(&mut self, _: &MouseMoveEvent, _: &mut Window, cx: &mut Context<Self>) {
        if !self.is_mouse_active {
            self.is_mouse_active = true;
            cx.notify();
        }
        self.stillness.touch(IDLE, Self::rest, cx);
    }

    fn press(&self, press: Press) -> impl Fn(&ClickEvent, &mut Window, &mut App) + 'static {
        let deck = self.parts.deck.clone();
        move |_, _, cx| deck.read(cx).press(press.clone())
    }

    /// The song's name and who plays it, or the song after it.
    fn names(&self, t: &Tokens, bar: &Bar, window: &mut Window, cx: &mut Context<Self>) -> Option<Div> {
        let song = bar.song.as_ref()?;
        let soft = Rgba { a: 0.7, ..t.on_media };
        let title = cut(text(song.title.clone(), 28.0, 35.0, 600.0, t.on_media))
            .max_w_full()
            .child(Tip::of_cut_text("full-title", song.title.clone()));
        let [next, reason] = [0.8, 0.6].map(|a| Rgba { a, ..t.on_media });
        let below = up_next::line(&self.parts, next, reason, window, cx).unwrap_or_else(|| {
            let artists = match song.artists.is_empty() {
                true => cx.global::<Words>().t("common.unknownArtist"),
                false => song.artists.join(", ").into(),
            };
            let names =
                cut(text(artists.clone(), 13.5, 18.0, 400.0, soft)).child(Tip::of_cut_text("full-artists", artists));
            match faces(&self.parts, false, window, cx) {
                Some(faces) => div().flex().items_center().min_w_0().child(faces).child(names),
                None => names,
            }
        });
        Some(
            div()
                .w_full()
                .mt(tw(2.0))
                .flex()
                .flex_col()
                .items_start()
                .child(title)
                .child(below.mt(tw(1.0)).max_w_full()),
        )
    }

    fn seek(&self, t: &Tokens, cx: &App) -> Div {
        let (now, length) = self.seek_bar.read(cx).times(cx);
        let time = |time: String| {
            let ink = Rgba { a: 0.7, ..t.on_media };
            tabular(text(time, 11.5, 14.0, 400.0, ink)).flex_none().w(tw(10.0)).flex()
        };
        let slider = SeekBar::slider(&self.seek_bar, "seek-bar", cx).ink(t.on_media);
        div()
            .w_full()
            .flex()
            .items_center()
            .gap(tw(3.0))
            .child(time(now).justify_end())
            .child(div().flex_1().min_w_0().child(slider))
            .child(time(length))
    }

    fn controls(&self, t: &Tokens, bar: &Bar, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let words = cx.global::<Words>().clone();
        let button = |id: &'static str, icon: &'static str, tip: &str| {
            Button::new(id).icon(icon).variant(Variant::Glass).square(44.0).tooltip(words.t(tip))
        };
        let skip = |id: &'static str, icon: &'static str, tip: &str| button(id, icon, tip).filled().size(Size::Large);
        let like =
            button("like", "favorite", if bar.is_known { "player.likeDislike" } else { "player.likeDislikeDisabled" })
                .active(bar.is_liked)
                .disabled(!bar.is_known)
                .on_click(self.press(Press::Like));
        let lyrics = self.parts.lyrics.read(cx);
        let is_wanted = lyrics.is_wanted_in(Shape::Full);
        // 3.0.5 says nothing when there are no lines to show.
        let tip = match lyrics.found() {
            Found::Nothing if is_wanted => "lyricsPage.noLyrics",
            Found::Unsynced { .. } if is_wanted => "lyricsPage.noSyncedLyrics",
            _ => "player.lyrics",
        };
        let has_lines = lyrics.has_lines();
        let lyrics = button("lyrics", "lyrics", tip).active(is_wanted && has_lines).on_click({
            let lyrics = self.parts.lyrics.clone();
            move |_, _, cx| lyrics.update(cx, Lyrics::toggle)
        });
        let lyrics = if is_wanted { lyrics.filled() } else { lyrics };
        let play = PlayButton { side: 56.0, icon: 30.0, fill: t.on_media, ink: t.shade };
        div()
            .w_full()
            .flex()
            .items_center()
            .justify_center()
            .gap(tw(3.0))
            .child(like)
            .child(skip("previous", "skip_previous", "player.prevSong").on_click(self.press(Press::Back)))
            .child(play.draw(&self.parts.deck, window, cx))
            .child(skip("next", "skip_next", "player.nextSong").on_click(self.press(Press::Next)))
            .child(lyrics)
    }

    /// The volume, while the mouse moves or the keyboard is on it.
    fn volume(&self, t: &Tokens, bar: &Bar, window: &Window, cx: &App) -> Div {
        let is_shown = self.is_mouse_active || self.volume_focus.contains_focused(window, cx);
        let mute = Button::new("mute")
            .icon(volume_icon(bar))
            .variant(Variant::OnMedia)
            .tooltip(cx.global::<Words>().t("player.muteUnmute"))
            .on_click(self.press(Press::Mute));
        div()
            .track_focus(&self.volume_focus)
            .w_full()
            .flex()
            .items_center()
            .justify_center()
            .gap(tw(2.0))
            .when(!is_shown, |d| d.opacity(0.0))
            .child(mute)
            .child(div().w(tw(32.0)).child(volume_slider("volume-bar", &self.parts.deck, cx).ink(t.on_media)))
    }
}

impl Render for FullScreen {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = cx.global::<Tokens>().clone();
        let bar = self.parts.deck.read(cx).bar().clone();
        let file = bar.song.as_ref().and_then(|song| song.cover.clone());
        let filter = Filter { blur: 64.0, saturate: 1.25, ..Filter::default() };
        let backdrop = self.backdrop.draw(file.as_deref(), filter, 1.25, window, cx);
        let shade = |a: f32| (Hsla::from(Rgba { a, ..t.shade }), None);
        let dusk = css_linear_gradient(90.0, &css_color_stops(&[shade(0.55), shade(0.85)]));

        let cover = self.parts.covers.cover(file.as_deref(), Stock::Song, css(COLUMN), window);
        let cover = div()
            .debug_selector(|| "full-cover".into())
            .flex_none()
            .size(css(COLUMN))
            .rounded(css(12.0))
            .shadow(vec![
                // GPUI's blur radius is the Gaussian's sigma; CSS's is twice that.
                BoxShadow::new(px(0.0), css(24.0), Rgba { a: 0.55, ..t.shade }.into()).blur_radius(css(60.0) / 2.0),
            ])
            .children(cover.map(|cover| img(cover).size_full().rounded(css(12.0))));
        let travels = Timing::new(LONG, Curve::Spring);
        let cover = landing("full-cover", "player-cover", cover).timing(travels, travels);
        let lyrics = self.parts.lyrics.read(cx);
        let has_lyrics = lyrics.is_wanted_in(Shape::Full) && lyrics.has_lines();
        let has_spectrum = self.spectrum.read(cx).are_wanted(cx);
        let (is_ambient, controls) = (self.ambient.read(cx).is_on(), self.ambient.read(cx).controls(cx));
        let column = div()
            .flex_none()
            .w(css(COLUMN))
            .flex()
            .flex_col()
            .gap(tw(4.0))
            .child(cover)
            .when(has_spectrum, |d| d.child(div().mt(tw(-1.0)).child(self.spectrum.clone())))
            .children(self.names(&t, &bar, window, cx))
            .child(self.seek(&t, cx).opacity(controls))
            .child(landing("full-controls", "player-bar", self.controls(&t, &bar, window, cx).opacity(controls)))
            .child(div().opacity(controls).child(self.volume(&t, &bar, window, cx)));
        div()
            .id("full-screen")
            .relative()
            .size_full()
            .overflow_hidden()
            .bg(t.shade)
            .children(backdrop)
            .child(div().absolute().size_full().bg(dusk))
            .child(self.ambient.clone())
            .child(
                // Under the title bar, the cover and the lyrics as one block in the middle of the window.
                div()
                    .id("full-song")
                    .absolute()
                    .top(tw(12.0))
                    .bottom_0()
                    .left_0()
                    .right_0()
                    .flex()
                    .justify_center()
                    .on_mouse_move(cx.listener(Self::on_mouse_move))
                    .on_hover(cx.listener(|full, is_over: &bool, _, cx| {
                        if !is_over {
                            full.rest(cx);
                        }
                    }))
                    .child(
                        div()
                            .size_full()
                            .max_w(css(1344.0))
                            .px(tw(16.0))
                            .pb(tw(12.0))
                            .flex()
                            .items_center()
                            .justify_center()
                            .gap(tw(16.0))
                            .child(column)
                            .when(has_lyrics, |d| {
                                d.child(div().flex_1().min_w_0().h_full().child(self.lyrics.clone()))
                            }),
                    ),
            )
            // With the cursor gone nothing is under it.
            .when(is_ambient, |d| d.child(div().absolute().inset_0().occlude()))
    }
}
