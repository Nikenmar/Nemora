//! `MostRelevantSearchResultsContainer.tsx`: the best result of each kind, as large cards in a line
//! that the wheel moves along.

use std::cell::Cell;
use std::rc::Rc;

use gpui_kit::*;

use crate::cards;
use crate::css::{css, tw};
use crate::layers::{Menus, Tip};
use crate::parts::Parts;
use crate::player::Press;
use crate::primitives::focus::{focus, outline};
use crate::primitives::link::cut;
use crate::primitives::scrollbar::Sideways;
use crate::primitives::{glyph, text};
use crate::search::{Found, GATHERED};
use crate::selection::Kind;
use crate::song_menu;
use crate::songs::SongItem;
use crate::theme::Tokens;
use crate::things::Thing;
use crate::words::Words;

const CARD: &str = "relevant";
const CORNER: f32 = 8.0;

#[derive(Clone)]
enum Best {
    Song(Box<SongItem>),
    Thing(Kind, Box<Thing>),
}

impl Best {
    fn kind(&self) -> Kind {
        match self {
            Best::Song(_) => Kind::Songs,
            Best::Thing(kind, _) => *kind,
        }
    }

    fn title(&self, words: &Words) -> SharedString {
        match self {
            Best::Song(song) => song.title.clone(),
            Best::Thing(Kind::Artists, artist) if artist.title.is_empty() => words.t("common.unknownArtist"),
            Best::Thing(_, thing) => thing.title.clone(),
        }
    }

    /// What is told of it under its name.
    fn about(&self, words: &Words) -> (SharedString, Option<SharedString>) {
        let artists = |artists: &[SharedString]| match artists {
            [] => words.t("common.unknownArtist"),
            artists => artists.join(", ").into(),
        };
        match self {
            Best::Song(song) => {
                let album = song.album.clone().unwrap_or_else(|| words.t("common.unknownAlbum"));
                (artists(&song.artists), Some(album))
            }
            Best::Thing(kind, thing) => {
                let songs = words.count("common.songWithCount", thing.song_count);
                if *kind == Kind::Albums { (artists(&thing.artists), Some(songs)) } else { (songs, None) }
            }
        }
    }

    fn id(&self) -> &SharedString {
        match self {
            Best::Song(song) => &song.id,
            Best::Thing(_, thing) => &thing.id,
        }
    }
}

pub struct Relevant {
    parts: Parts,
    best: Vec<Best>,
    scroll: Sideways,
    /// Where the line was when the wheel last turned.
    place: Rc<Cell<Pixels>>,
}

impl Relevant {
    pub fn new(parts: &Parts) -> Self {
        Self { parts: parts.clone(), best: Vec::new(), scroll: Sideways::default(), place: Rc::default() }
    }

    pub fn has_some(&self) -> bool {
        !self.best.is_empty()
    }

    pub fn show(&mut self, found: &Found, cx: &mut Context<Self>) {
        let song = found.songs.first.first().map(|song| {
            let cover = found.cover.clone();
            Best::Song(Box::new(SongItem { cover, ..song.clone() }))
        });
        let things = GATHERED.into_iter().zip(&found.things);
        let things = things.filter_map(|(kind, group)| Some(Best::Thing(kind, Box::new(group.first.first()?.clone()))));
        self.best = song.into_iter().chain(things).collect();
        self.scroll.handle().set_offset(Point::default());
        self.place.set(px(0.0));
        cx.notify();
    }

    fn play(&self, at: usize, cx: &mut App) {
        match self.best.get(at) {
            Some(Best::Song(song)) => self.parts.deck.read(cx).press(Press::Play(song.id.to_string())),
            Some(Best::Thing(kind, thing)) => cards::play(*kind, vec![thing.id.to_string()], false, &self.parts, cx),
            None => {}
        }
    }

    fn open(&self, at: usize, cx: &mut App) {
        if let Some(best) = self.best.get(at) {
            self.parts.open(best.kind().page(best.id()), cx);
        }
    }

    fn show_menu(&self, at: usize, place: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let menu = match self.best.get(at) {
            Some(Best::Song(song)) => {
                let selection = self.parts.selection.read(cx);
                let view = cx.weak_entity();
                let row = song_menu::Row {
                    chosen: selection.with(Kind::Songs, &song.id),
                    is_chosen: selection.has(Kind::Songs, &song.id),
                    is_liked: song.is_liked,
                    has_reason: false,
                    extra: Vec::new(),
                    play: Rc::new(move |_, cx| {
                        let _ = view.update(cx, |relevant, cx| relevant.play(at, cx));
                    }),
                };
                song_menu::of_song(song, row, &self.parts, window, cx)
            }
            Some(Best::Thing(kind, thing)) => cards::menu::of(thing, *kind, &self.parts, window, cx),
            None => return,
        };
        Menus::show(menu, place, window, cx);
    }

    fn card(&self, at: usize, best: &Best, window: &mut Window, cx: &mut Context<Self>) -> Stateful<Div> {
        let (t, words) = (cx.global::<Tokens>().clone(), cx.global::<Words>().clone());
        let covers = &self.parts.covers;
        let side = css(136.0);
        let corner = if best.kind() == Kind::Artists { side / 2.0 } else { css(6.0) };
        let picture = match best {
            Best::Song(song) => covers.picture(song.cover.as_deref(), crate::covers::Stock::Song, corner),
            Best::Thing(_, thing) => {
                covers.online_picture(thing.online.as_ref(), thing.cover.as_deref(), thing.stock, corner)
            }
        };
        let play = (best.kind() != Kind::Artists).then(|| {
            div()
                .id(("relevant-play", at))
                .debug_selector(|| format!("relevant-play-{at}"))
                .absolute()
                .inset_0()
                .flex()
                .items_center()
                .justify_center()
                .text_color(t.on_media)
                .opacity(0.75)
                .group_hover(CARD, |s| s.opacity(1.0))
                .on_click(cx.listener(move |relevant, _, _, cx| {
                    cx.stop_propagation();
                    relevant.play(at, cx);
                }))
                .child(glyph("play_circle", 36.0, false))
                .child(Tip::new(("relevant-play-tip", at), words.t("common.play")))
        });
        // In a card without room the cover gives way to the words.
        let mut square = div().w_full().child(picture);
        square.style().aspect_ratio = Some(1.0);
        let cover =
            div().relative().min_w_0().size(side).mr(tw(4.0)).flex().items_center().child(square).children(play);
        let title = best.title(&words);
        let (first, second) = best.about(&words);
        let kind = words.t(&format!("common.{}_one", best.kind().noun()));
        let line = |said: SharedString, size: f32, line: f32| cut(text(said, size, line, 400.0, t.ink));
        let (canvas, ink) = (t.canvas, t.ink);
        let mark = div()
            .id("relevant-kind")
            .flex_none()
            .ml(tw(-1.0))
            .mt(tw(3.0))
            .px(tw(3.0))
            .py(tw(1.0))
            .rounded(css(16.0))
            .bg(t.accent)
            .text_color(t.on_accent)
            .group_hover(CARD, move |s| s.bg(canvas).text_color(ink))
            .child(crate::primitives::label(kind, 16.0, 24.0, 500.0));
        let said = div()
            .max_w(relative(0.5))
            .min_w_0()
            .child(line(title.clone(), 24.0, 32.0).child(Tip::of_cut_text(("relevant-title", at), title)))
            .child(line(first, 16.0, 24.0))
            .children(second.map(|second| line(second, 14.0, 20.0)))
            .child(div().flex().child(mark));
        let focus = focus(&("relevant", at).into(), window, cx);
        let ring = focus.visible.then(|| outline(2.0, Some(CORNER), 0.0, window, cx));
        let accent = t.accent;
        div()
            .id(("relevant", at))
            .debug_selector(|| format!("relevant-{at}"))
            .group(CARD)
            .relative()
            .flex()
            .items_center()
            .h(css(160.0))
            .min_w(css(320.0))
            .max_w(css(448.0))
            .mr(tw(4.0))
            .py(tw(3.0))
            .pl(tw(3.0))
            .pr(tw(4.0))
            .rounded(css(CORNER))
            .bg(t.surface_2)
            .cursor_pointer()
            .hover(move |s| s.bg(accent))
            .track_focus(&focus.handle)
            .on_click(cx.listener(move |relevant, _, _, cx| relevant.open(at, cx)))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |relevant, event: &MouseDownEvent, window, cx| {
                    cx.stop_propagation();
                    relevant.show_menu(at, event.position, window, cx);
                }),
            )
            .child(cover)
            .child(said)
            .children(ring)
    }
}

impl Render for Relevant {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let best = self.best.clone();
        let cards: Vec<_> = best.iter().enumerate().map(|(at, best)| self.card(at, best, window, cx)).collect();
        let (scroll, place) = (self.scroll.handle().clone(), self.place.clone());
        let line = (!cards.is_empty()).then(|| self.scroll.show("relevant-line", div().children(cards), tw(4.0), cx));
        // The wheel over the cards moves them as long as they go on, and then the page.
        div().children(line).on_scroll(move |_, _, cx| {
            let now = scroll.offset().x.clamp(-scroll.max_offset().x, px(0.0));
            if place.replace(now) != now {
                cx.stop_propagation();
            }
        })
    }
}
