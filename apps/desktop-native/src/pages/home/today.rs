//! The two cards at the top of Home: what played last (`ContinueHero.tsx`) and the mix of the day
//! (`MixOfTheDay.tsx`).

use std::path::PathBuf;

use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use nemora_app::for_you::{length_text, mix_summary};

use super::Room;
use crate::covers::{FAN, Stock};
use crate::css::{css, tw};
use crate::layers::Tip;
use crate::motion::{Curve, LONG, Timing, glide};
use crate::navigation::Page;
use crate::parts::Parts;
use crate::player::{Bar, Press, Source};
use crate::primitives::focus::{focus, outline};
use crate::primitives::sleeve::sleeve;
use crate::primitives::touch::{Touched, touch};
use crate::primitives::{Button, Headline, Size, Variant, glyph, text, tracked};
use crate::shapes::Shape;
use crate::shelf::{self, Changed};
use crate::song_list::bars::bars;
use crate::songs::{self, SongItem};
use crate::theme::Tokens;
use crate::words::Words;

/// The corners of the two cards.
const CORNER: f32 = 20.0;
const JACKET: &str = "home-cover";

/// A song as the first card shows it.
#[derive(Debug, Clone, PartialEq)]
struct Song {
    title: String,
    artists: Vec<String>,
    cover: Option<PathBuf>,
}

/// What the first card shows of the player.
#[derive(Debug, Clone, PartialEq)]
struct Playing {
    song: Option<Song>,
    is_playing: bool,
    has_light: bool,
}

impl Playing {
    fn of(bar: &Bar) -> Self {
        let song = bar.song.as_ref().map(|song| Song {
            title: song.title.clone(),
            artists: song.artists.clone(),
            cover: song.cover.clone(),
        });
        Self { is_playing: bar.is_playing && song.is_some(), song, has_light: bar.preferences.has_cover_light }
    }
}

/// The songs of the mix put together.
#[derive(Default)]
struct Mix {
    ids: Vec<String>,
    /// Up to four covers, all of them different.
    covers: Vec<Option<PathBuf>>,
    seconds: f64,
}

pub struct Today {
    parts: Parts,
    playing: Playing,
    /// What played last, for while the player is empty.
    last: Option<SongItem>,
    mix: Mix,
    reading: Task<()>,
}

impl Today {
    pub fn new(parts: &Parts, cx: &mut Context<Self>) -> Self {
        cx.observe(&parts.deck, |today, deck, cx| {
            let playing = Playing::of(deck.read(cx).bar());
            if today.playing != playing {
                today.playing = playing;
                cx.notify();
            }
        })
        .detach();
        cx.observe(&parts.picks, |today, _, cx| {
            today.read(false, cx);
            cx.notify();
        })
        .detach();
        cx.subscribe(&parts.shelf, |today, _, Changed(batch), cx| {
            if batch.songs_structural {
                today.read(true, cx);
            }
        })
        .detach();
        parts.picks.update(cx, |picks, cx| picks.load_mix(cx));
        let mut today = Self {
            playing: Playing::of(parts.deck.read(cx).bar()),
            last: None,
            mix: Mix::default(),
            reading: Task::ready(()),
            parts: parts.clone(),
        };
        today.read(false, cx);
        today
    }

    pub fn show_last(&mut self, last: Option<SongItem>, cx: &mut Context<Self>) {
        if self.last != last {
            self.last = last;
            cx.notify();
        }
    }

    /// Reads the covers and the length of the mix, if it is another one or its songs have changed.
    fn read(&mut self, is_changed: bool, cx: &mut Context<Self>) {
        let picks = self.parts.picks.read(cx);
        let ids: Vec<String> =
            picks.mix().map(|mix| mix.songs.iter().map(|song| song.song_id.clone()).collect()).unwrap_or_default();
        if !is_changed && self.mix.ids == ids {
            return;
        }
        self.mix.ids.clone_from(&ids);
        let shelf = self.parts.shelf.clone();
        self.reading = shelf::ask(
            self,
            &shelf,
            cx,
            move |reader| songs::shelf(reader, &ids, songs::ADDED_ORDER, usize::MAX),
            |today, songs, cx| {
                match songs {
                    Ok(songs) => {
                        let mut covers = Vec::new();
                        for cover in songs.iter().filter_map(|song| song.cover.as_ref()) {
                            if covers.len() < 4 && !covers.iter().flatten().any(|there| there == cover) {
                                covers.push(Some(cover.clone()));
                            }
                        }
                        // With no picture at all, the application's own.
                        today.mix.covers = if covers.is_empty() { vec![None] } else { covers };
                        today.mix.seconds = songs.iter().map(|song| song.duration_ms as f64 / 1000.0).sum();
                    }
                    Err(error) => log::warn!("the songs of the mix: {error}"),
                }
                cx.notify();
            },
        );
    }

    /// Goes on with the song, or pauses it; with an empty player, plays what played last.
    fn resume(&self) -> impl Fn(&mut App) + 'static {
        let deck = self.parts.deck.clone();
        let last = self.last.as_ref().filter(|_| self.playing.song.is_none()).map(|song| song.id.to_string());
        move |cx| deck.read(cx).press(last.clone().map_or(Press::PlayPause, Press::Play))
    }

    fn hero(&self, room: &Room, window: &mut Window, cx: &mut Context<Self>) -> Option<Div> {
        let (t, words) = (cx.global::<Tokens>().clone(), cx.global::<Words>().clone());
        let song = self.playing.song.clone().or_else(|| {
            let last = self.last.as_ref()?;
            let artists = last.artists.iter().map(ToString::to_string).collect();
            Some(Song { title: last.title.to_string(), artists, cover: last.cover.clone() })
        })?;
        let is_playing = self.playing.is_playing;
        let dim = lighter(&t);
        let label = words.t(if is_playing { "song.playingNow" } else { "homePage.continue" });
        let mark = match is_playing {
            true => bars(&self.parts, window, cx).into_any_element(),
            false => glyph("history", 17.0, false).into_any_element(),
        };
        let artists = match song.artists.as_slice() {
            [] => words.t("common.unknownArtist"),
            artists => artists.join(", ").into(),
        };
        let size = if room.is_small() { 24.0 } else { room.share(0.029, 26.0, 50.0) };
        let title = Headline::new(song.title.clone(), size, size * 1.09).weight(650.0).tracking(-0.04).most(3);
        let resume = self.resume();
        let button = Button::new("home-resume")
            .label(words.t(if is_playing { "player.pause" } else { "homePage.resume" }))
            .icon(if is_playing { "pause" } else { "play_arrow" })
            .variant(Variant::Ink)
            .size(Size::Large)
            .on_click(move |_, _, cx| resume(cx));
        let parts = self.parts.clone();
        let lyrics = self.playing.song.is_some().then(|| {
            Button::new("home-lyrics")
                .icon("lyrics")
                .variant(Variant::InkSoft)
                .size(Size::Large)
                .tooltip(words.t("player.lyrics"))
                .on_click(move |_, _, cx| parts.open(Page::Lyrics, cx))
        });
        let actions = div().flex().items_center().gap(tw(2.0)).child(button).children(lyrics);
        let state = text(label, 13.5, 18.0, 500.0, dim);
        let about = div()
            .flex_1()
            .min_w_0()
            .child(div().flex().items_center().gap(tw(2.0)).text_color(dim).child(mark).child(state))
            .child(div().mt(css(10.0)).child(title))
            .child(text(artists, 15.0, 20.0, 400.0, dim).mt(tw(1.5)).truncate())
            .child(actions.mt(css(room.share(0.017, 16.0, 30.0))));
        let has_light = self.playing.has_light && song.cover.is_some();
        let light = has_light.then(|| self.parts.covers.reflection(song.cover.as_deref()));
        let inside = div()
            .relative()
            .size_full()
            .flex()
            .items_center()
            .gap(css(room.share(0.026, 22.0, 48.0)))
            .p(css(room.share(0.022, 20.0, 40.0)))
            .child(self.jacket(&song, room, &t, &words, window, cx))
            .child(about);
        Some(card(&t).child(div().absolute().inset_0().children(light)).child(inside))
    }

    /// The cover as a jacket with its disc, which opens the full screen, or plays what played last.
    fn jacket(
        &self,
        song: &Song,
        room: &Room,
        t: &Tokens,
        words: &Words,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let is_loaded = self.playing.song.is_some();
        let side = if room.is_small() { 126.0 } else { room.share(0.15, 136.0, 238.0) };
        let black = |a: f32| Hsla::from(Rgba { a, ..t.shade });
        let shadows = vec![
            BoxShadow::new(px(0.0), css(10.0), black(0.38)).blur_radius(css(22.0) / 2.0).spread_radius(css(-6.0)),
            BoxShadow::new(css(5.0), px(0.0), black(0.35)).blur_radius(css(10.0) / 2.0),
        ];
        let mark = div()
            .id("jacket-mark")
            .absolute()
            .right(css(8.0))
            .bottom(css(8.0))
            .p(css(7.0))
            .rounded_full()
            .bg(Rgba { a: 0.7, ..t.shade })
            .text_color(t.on_media)
            .opacity(0.0)
            .group_hover(JACKET, |s| s.opacity(1.0))
            .child(glyph(if is_loaded { "open_in_full" } else { "play_arrow" }, 21.0, false));
        let picture = self.parts.covers.picture(song.cover.as_deref(), Stock::Song, px(0.0));
        let picture = div().size_full().relative().child(picture).child(mark);
        let focus = focus(&JACKET.into(), window, cx);
        let ring = focus.visible.then(|| outline(2.0, Some(10.0), 0.0, window, cx));
        let touched = touch(&JACKET.into(), window, cx);
        let out = moved("jacket-disc", touched.read(cx).is_over || focus.visible, window, cx);
        let (resume, parts) = (self.resume(), self.parts.clone());
        let tip = words.t(if is_loaded { "player.openInFullScreen" } else { "homePage.resume" });
        div()
            .id(JACKET)
            .debug_selector(|| JACKET.to_owned())
            .group(JACKET)
            .relative()
            .flex_none()
            .cursor_pointer()
            .track_focus(&focus.handle)
            .touched(&touched)
            .on_click(move |_, _, cx| {
                if is_loaded {
                    parts.shapes.update(cx, |shapes, cx| shapes.show(Shape::Full, cx));
                } else {
                    resume(cx);
                }
            })
            .child(sleeve(css(side), picture, shadows, out))
            .child(Tip::new("home-cover-tip", tip))
            .children(ring)
    }

    /// The second card; `width` is its own, in CSS pixels.
    fn mix(
        &self,
        room: &Room,
        width: f32,
        is_alone: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Stateful<Div>> {
        let (t, words) = (cx.global::<Tokens>().clone(), cx.global::<Words>().clone());
        let mix = self.parts.picks.read(cx).mix().filter(|mix| !mix.songs.is_empty())?;
        let summary = mix_summary(mix, words.catalog());
        let stops = css_color_stops(&[(t.surface_1.into(), Some(0.32)), (t.accent_soft.into(), None)]);

        let size = room.share(0.0212, 23.0, 36.0);
        let title = tracked(text(words.t("forYou.mixTitle"), size, size * 1.1, 650.0, t.ink), -0.035);
        let strong = |words: SharedString| text(words, 12.0, 16.0, 500.0, t.ink);
        let length = (self.mix.seconds > 0.0).then(|| strong(length_text(self.mix.seconds, words.catalog()).into()));
        let count = strong(words.count("forYou.songCount", self.mix.ids.len()));
        let length = div().flex().gap(tw(3.0)).child(count).children(length);
        let actions = self.mix_actions(room, &words, cx);
        let copy = if room.is_narrow() {
            let (around, before) = if room.is_small() { (12.0, 94.0) } else { (14.0, 130.0) };
            div()
                .w_full()
                .flex()
                .items_center()
                .gap(css(12.0))
                .py(css(around))
                .pr(css(18.0))
                .pl(css(before))
                .child(title.min_w_0().truncate())
                .when(!room.is_small(), |d| d.child(length.flex_none()))
                .child(actions.ml_auto())
        } else {
            let dim = lighter(&t);
            let summary = text(summary, 13.5, 18.0, 400.0, dim).whitespace_normal().line_clamp(2).text_ellipsis();
            div()
                .w(css(width * 0.59))
                .py(css(20.0))
                .pl(css(room.share(0.02, 18.0, 36.0)))
                .child(text(words.t("forYou.madeToday"), 12.0, 16.0, 500.0, dim))
                .child(title.mt(css(6.0)))
                .child(summary.mt(css(strut(size) + 9.0)))
                .child(length.mt(tw(2.0)))
                .child(actions.mt(css(room.share(0.017, 16.0, 30.0))))
        };
        let parts = self.parts.clone();
        // The title takes the whole card (`.mix-open::after`): the mouse on it turns the covers.
        let touched = touch(&"mix-of-the-day".into(), window, cx);
        let turned = moved("mix-fan", touched.read(cx).is_over, window, cx);
        Some(
            card(&t)
                .bg(css_linear_gradient(110.0, &stops))
                .id("mix-of-the-day")
                .touched(&touched)
                .debug_selector(|| "mix-of-the-day".to_owned())
                .cursor_pointer()
                .on_click(move |_, _, cx| parts.open(Page::SmartList { id: "mix".to_owned() }, cx))
                .flex()
                .items_center()
                .child(self.fan(room, width, is_alone, turned))
                .child(copy.relative()),
        )
    }

    /// The covers of the mix, in the corner of its card.
    fn fan(&self, room: &Room, width: f32, is_alone: bool, turned: f32) -> Group {
        let (sleeve, left) = if room.is_small() {
            (55.0, 15.0)
        } else if room.is_narrow() {
            (78.0, 24.0)
        } else if is_alone {
            ((width * 0.25).min(160.0), width * 0.75)
        } else {
            ((width * 0.34).min(196.0), width * 0.63)
        };
        let side = sleeve * FAN;
        let covers = (!self.mix.covers.is_empty()).then(|| self.parts.covers.fan(&self.mix.covers));
        let fan = div()
            .absolute()
            .left(css(left - (side - sleeve) / 2.0))
            .top(relative(0.5))
            .mt(css(sleeve * 0.14 - side / 2.0))
            .size(css(side))
            .children(covers);
        // From `translateY(14%) rotate(12deg)` to `translate(-4%, 11%) rotate(8deg)`, of a sleeve.
        group(fan)
            .shift(point(css(-0.04 * sleeve * turned), css(-0.03 * sleeve * turned)))
            .turn(radians((-4.0 * turned).to_radians()))
    }

    fn mix_actions(&self, room: &Room, words: &Words, cx: &App) -> Div {
        let (ids, deck) = (self.mix.ids.clone(), self.parts.deck.clone());
        let play = Button::new("mix-play").icon("play_arrow").variant(Variant::Primary).size(Size::Large).on_click(
            move |_, _, cx| {
                cx.stop_propagation();
                deck.read(cx).press(Press::List { list: ids.clone(), is_shuffled: false, from: Source::SONGS });
            },
        );
        // A long label would put the other button over the covers on a laptop's screen.
        let is_tight = !room.is_narrow() && room.width <= 1320.0;
        let label = words.t("forYou.play");
        let play = if is_tight { play.tooltip(label) } else { play.label(label) };
        let picks = self.parts.picks.clone();
        let another = Button::new("mix-new")
            .icon("autorenew")
            .variant(Variant::Ghost)
            .size(Size::Large)
            .tooltip(words.t("forYou.newMix"))
            .disabled(picks.read(cx).is_making())
            .turning(picks.read(cx).is_making(), Curve::EaseInOut)
            .on_click(move |_, _, cx| {
                cx.stop_propagation();
                picks.update(cx, |picks, cx| picks.new_mix(cx));
            });
        div().flex().flex_none().items_center().gap(tw(2.0)).child(play).child(another)
    }
}

/// What both cards lie on.
fn card(t: &Tokens) -> Div {
    // `inset 0 0 0 1px`, which is under whatever the card holds.
    let edge = div().absolute().inset_0().rounded(css(CORNER)).border(css(1.0));
    div()
        .relative()
        .overflow_hidden()
        .rounded(css(CORNER))
        .bg(t.surface_1)
        .text_color(t.ink)
        .child(edge.border_color(Rgba { a: 0.045, ..t.ink }))
}

/// What the mix's title has under it: it is a button in a line of 16 px text 24 px high, and that line
/// reaches lower than a small title. A line's middle is 0.35 of its text's size over the baseline
/// (Geologica), so the line goes 12 - 0.35 * 16 under it and the title 1.1 / 2 - 0.35 of its size.
fn strut(title: f32) -> f32 {
    (6.4 - 0.2 * title).max(0.0)
}

/// The dim text over a cover's light (`color-mix(in srgb, <ink-dim> 80%, <ink>)`).
fn lighter(t: &Tokens) -> Rgba {
    let mix = |dim: f32, ink: f32| dim * 0.8 + ink * 0.2;
    Rgba { r: mix(t.ink_dim.r, t.ink.r), g: mix(t.ink_dim.g, t.ink.g), b: mix(t.ink_dim.b, t.ink.b), a: 1.0 }
}

impl Render for Today {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let room = Room::of(window);
        let whole = room.width - 16.0;
        let hero = self.hero(&room, window, cx);
        let is_column = room.is_narrow();
        // `flex: 1.95 1 0` beside `flex: 1 1 0` with a gap of 20; only what its padding leaves is shared.
        let padding = room.share(0.022, 20.0, 40.0) * 2.0;
        let is_alone = hero.is_none() || is_column;
        let width = if is_alone { whole } else { ((whole - 20.0 - padding) / 2.95).max(330.0) };
        let mix = self.mix(&room, width, hero.is_none(), window, cx);
        if hero.is_none() && mix.is_none() {
            return div();
        }
        let row = div().mb(css(room.under)).mr(tw(4.0)).flex();
        if is_column {
            return row.flex_col().gap(css(14.0)).children(hero).children(mix);
        }
        row.gap(tw(5.0))
            .children(hero.map(|hero| hero.flex_1().min_w_0()))
            .children(mix.map(|mix| mix.flex_none().w(css(width))))
    }
}

/// How far a sleeve has gone the way the mouse takes it (`--dur-4`, `--ease-spring`); with motion
/// off it stays.
fn moved(id: &'static str, is_on: bool, window: &mut Window, cx: &mut App) -> f32 {
    let to = if is_on && !cx.reduce_motion() { 1.0 } else { 0.0 };
    glide(id, to, Timing::new(LONG, Curve::Spring), window, cx)
}
