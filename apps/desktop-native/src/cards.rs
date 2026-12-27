//! Cards of artists, albums, genres and playlists (`Artist.tsx`, `Album.tsx`, `Genre.tsx`,
//! `Playlist.tsx`): one set of them for every page that shows some, in a grid over the whole page or
//! in lines of a section.

use std::ops::Range;
use std::rc::Rc;

use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;

use crate::covers::MosaicSize;
use crate::css::{css, css_line, tw};
use crate::drag::{Chip, HeldPin};
use crate::layers::{Menus, Tip, shadow_float};
use crate::motion::{self, Curve, Timing, ms};
use crate::parts::Parts;
use crate::player::{Press, Source};
use crate::primitives::focus::{focus, outline};
use crate::primitives::link::{cut, link};
use crate::primitives::touch::{Over, Touch, Touched, closer, lifted, touch};
use crate::primitives::{Checkbox, SectionTitle, glyph, label, text, windowed};
use crate::selection::Kind;
use crate::shell::placed;
use crate::song_list::artist;
use crate::theme::Tokens;
use crate::things::{self, Thing};
use crate::words::Words;

pub mod menu;

/// How a page places its cards.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Placing {
    /// All of them, in columns over the page; only those in view are made.
    Grid,
    /// The first ones, in lines.
    Lines(usize),
    /// The first ones in one line, each in the middle of its equal share.
    Spread(usize),
}

pub struct Cards {
    parts: Parts,
    kind: Kind,
    things: Rc<Vec<Thing>>,
    placing: Placing,
    /// In a grid: how many come before those under a title of their own, and that title.
    apart: Option<(usize, SharedString)>,
    /// The cards rise in, one after another, when they are first drawn.
    rises: Option<motion::Rising>,
}

/// What is the same for every kind of card, made before its looks.
struct Blank {
    at: usize,
    card: Stateful<Div>,
    /// Its id, and the mouse on it.
    touched: (ElementId, Touch),
    is_chosen: bool,
    /// While some are being chosen.
    check: Option<Checkbox>,
    /// What is painted of its cover, which travels into the page it opens.
    cover: Painted,
    t: Tokens,
}

impl Cards {
    /// Where the cards stand: their own outermost box, and where GPUI keeps them while nothing they
    /// show changes (Home's shelves).
    pub fn outer_box() -> StyleRefinement {
        StyleRefinement::default().w_full()
    }

    pub fn new(parts: &Parts, kind: Kind, cx: &mut Context<Self>) -> Self {
        cx.observe(&parts.selection, |_, _, cx| cx.notify()).detach();
        Self { parts: parts.clone(), kind, things: Rc::default(), placing: Placing::Grid, apart: None, rises: None }
    }

    pub fn things(&self) -> &Rc<Vec<Thing>> {
        &self.things
    }

    pub fn show(&mut self, things: Vec<Thing>, cx: &mut Context<Self>) {
        self.things = Rc::new(things);
        cx.notify();
    }

    /// Of a grid: those after the first `count` stand below them, under this title.
    pub fn set_apart(&mut self, count: usize, title: SharedString) {
        self.apart = Some((count, title));
    }

    /// The cards rise in, one after another, when they are first drawn (the first Home of a session).
    pub fn rise(&mut self) {
        self.rises = Some(motion::Rising::default());
    }

    /// Shows no more than `most` of them, in lines.
    pub fn show_first(&mut self, most: usize, cx: &mut Context<Self>) {
        self.place(Placing::Lines(most), cx);
    }

    /// Shows no more than `most` of them, in one line as wide as the page.
    pub fn spread(&mut self, most: usize, cx: &mut Context<Self>) {
        self.place(Placing::Spread(most), cx);
    }

    fn place(&mut self, placing: Placing, cx: &mut Context<Self>) {
        if self.placing != placing {
            self.placing = placing;
            cx.notify();
        }
    }

    /// Chooses every card there is to see.
    pub fn select_all(&self, cx: &mut App) {
        let (kind, things) = (self.kind, self.things.clone());
        let most = match self.placing {
            Placing::Grid => usize::MAX,
            Placing::Lines(most) | Placing::Spread(most) => most,
        };
        let ids = things.iter().take(most).map(|thing| thing.id.as_ref());
        self.parts.selection.update(cx, |selection, cx| selection.all(kind, ids, cx));
    }

    /// Opens the page of this one, or chooses it while some are being chosen.
    fn open(&self, at: usize, modifiers: Modifiers, cx: &mut App) {
        let (kind, things) = (self.kind, self.things.clone());
        let Some(thing) = things.get(at) else { return };
        let is_choosing = self.parts.selection.read(cx).is_on(kind);
        if !modifiers.shift && !modifiers.control && !is_choosing {
            return self.parts.open(kind.page(&thing.id), cx);
        }
        self.parts.selection.update(cx, |selection, cx| {
            if modifiers.shift {
                selection.up_to(kind, things.iter().map(|thing| thing.id.as_ref()), &thing.id, cx);
            } else {
                selection.toggle(kind, &thing.id, cx);
            }
        });
    }

    fn show_menu(&mut self, at: usize, place: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(thing) = self.things.get(at) else { return };
        let menu = menu::of(thing, self.kind, &self.parts, window, cx);
        Menus::show(menu, place, window, cx);
    }

    fn cards(&mut self, range: Range<usize>, window: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let things = self.things.clone();
        if range.start < things.len() {
            crate::bench::items_drawn(cx);
        }
        // Whatever is laid out by itself has its margins only inside a box.
        let mut boxed = |at| {
            let thing = things.get(at)?;
            let card = div().flex().child(self.card(at, thing, window, cx)).into_any_element();
            Some(match &self.rises {
                Some(rising) => rising.tile(thing.id.clone().into(), at, card, window, cx).into_any_element(),
                None => card,
            })
        };
        range.filter_map(&mut boxed).collect()
    }

    fn card(&self, at: usize, thing: &Thing, window: &mut Window, cx: &mut Context<Self>) -> Stateful<Div> {
        let kind = self.kind;
        let selection = self.parts.selection.read(cx);
        let is_chosen = selection.has(kind, &thing.id);
        let check = selection.is_on(kind).then(|| {
            let (parts, id) = (self.parts.clone(), thing.id.clone());
            Checkbox::new((names(kind).check, at), is_chosen).on_change(move |_, _, cx| {
                cx.stop_propagation();
                parts.selection.update(cx, |selection, cx| selection.toggle(kind, &id, cx));
            })
        });
        let id = ElementId::Name(format!("{}-{}", kind.noun(), thing.id).into());
        let touch = touch(&id, window, cx);
        let cover = window.use_keyed_state((id.clone(), "cover"), cx, |_, _| Painted::default()).read(cx).clone();
        let named = cover.clone();
        let card = div()
            .id(id.clone())
            .touched(&touch)
            .debug_selector(|| format!("{}-{at}", kind.noun()))
            .flex_none()
            .cursor_pointer()
            .on_click(cx.listener(move |cards, event: &ClickEvent, _, cx| {
                motion::name_cover(&named, cx);
                cards.open(at, event.modifiers(), cx);
            }))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |cards, event: &MouseDownEvent, window, cx| {
                    cx.stop_propagation();
                    cards.show_menu(at, event.position, window, cx);
                }),
            );
        // The pinned ones stand as the user puts them.
        let card = card.when(thing.is_pinned && self.placing == Placing::Grid && check.is_none(), |card| {
            let (parts, onto, name) = (self.parts.clone(), thing.id.clone(), thing.title.clone());
            let ring = cx.global::<Tokens>().accent;
            card.on_drag(HeldPin(thing.id.clone()), move |_, held, _, cx| {
                cx.new(|_| Chip { icon: "keep", words: name.clone(), held })
            })
            .drag_over::<HeldPin>(move |style, _, _, _| {
                let ring = BoxShadow::new(px(0.0), px(0.0), ring.into()).spread_radius(css(3.0));
                style.rounded(css(COVER)).shadow(vec![ring])
            })
            .on_drop(move |held: &HeldPin, _, cx| {
                parts.pins.update(cx, |pins, cx| pins.put_first(&held.0, &onto, cx));
            })
        });
        let touched = (id, *touch.read(cx));
        let blank = Blank { at, card, touched, is_chosen, check, cover, t: cx.global::<Tokens>().clone() };
        match kind {
            Kind::Artists => self.artist(blank, thing, window, cx),
            Kind::Genres => self.genre(blank, thing, window, cx),
            _ => self.sleeve(blank, thing, window, cx),
        }
    }

    /// The name, which opens the page as the card does.
    fn title(
        &self,
        at: usize,
        cover: &Painted,
        name: SharedString,
        words: Div,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let cards = cx.weak_entity();
        let words = cut(words).child(Tip::of_cut_text((names(self.kind).title_tip, at), name));
        let cover = cover.clone();
        link(
            (names(self.kind).title, at),
            words,
            move |window, cx| {
                cx.stop_propagation();
                motion::name_cover(&cover, cx);
                let modifiers = window.modifiers();
                let _ = cards.update(cx, |cards, cx| cards.open(at, modifiers, cx));
            },
            window,
            cx,
        )
        .max_w_full()
    }

    /// An album or a playlist: a square cover with its button, the name under it.
    fn sleeve(&self, blank: Blank, thing: &Thing, window: &mut Window, cx: &mut Context<Self>) -> Stateful<Div> {
        let Blank { at, card, touched: (id, touch), is_chosen, check, cover: painted, t } = blank;
        let side = self.side();
        let cover = if thing.mosaic.is_empty() {
            self.parts.covers.picture(thing.cover.as_deref(), thing.stock, px(0.0)).into_any_element()
        } else {
            self.parts.covers.mosaic(&thing.mosaic, MosaicSize::Small).into_any_element()
        };
        let corner = match check {
            Some(check) => div().absolute().bottom(tw(2.0)).right(tw(2.0)).child(check).into_any_element(),
            None => self.play_button(at, (id.clone(), "play").into(), touch, &t, window, cx).into_any_element(),
        };
        let cover = div()
            .relative()
            .size(side)
            .rounded(css(COVER))
            .bg(t.surface_2)
            .children(is_chosen.then(|| outline(2.0, Some(COVER), 0.0, window, cx)))
            .child(
                div()
                    .relative()
                    .size_full()
                    .rounded(css(COVER))
                    .overflow_hidden()
                    .child(closer(&id, touch, cover, window, cx))
                    .child(corner),
            )
            .children(thing.is_pinned.then(|| {
                badge("keep", &t).debug_selector(|| format!("playlist-pinned-{at}")).top(tw(1.5)).left(tw(1.5))
            }));
        let cover = motion::named_cover(&painted, touch.is_over, lifted(&id, touch, false, cover, window, cx));
        let title = text(thing.title.clone(), 13.5, 18.0, 500.0, t.ink);
        let title = self.title(at, &painted, thing.title.clone(), title, window, cx);
        let count = cx.global::<Words>().count("common.songWithCount", thing.song_count);
        let lines = div().flex().flex_col().gap(tw(0.5)).px(tw(0.5)).child(div().flex().child(title));
        let lines = if self.kind == Kind::Albums {
            lines.child(self.artists(at, thing, is_chosen, &t, window, cx)).child(cut(text(
                count,
                11.5,
                14.0,
                400.0,
                t.ink_faint,
            )))
        } else {
            lines.child(text(count, 12.0, 16.0, 400.0, t.ink_dim))
        };
        card.mb(tw(6.0)).mr(tw(5.0)).w(side).flex().flex_col().gap(tw(2.0)).child(cover).child(lines)
    }

    /// The artists of an album, each opening its page.
    fn artists(
        &self,
        at: usize,
        thing: &Thing,
        is_chosen: bool,
        t: &Tokens,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let ink = if is_chosen { t.ink } else { t.ink_dim };
        let line = div().flex().min_w_0().overflow_hidden().h(css_line(16.0));
        if thing.artists.is_empty() {
            return line.child(text(cx.global::<Words>().t("common.unknownArtist"), 12.0, 16.0, 400.0, ink));
        }
        let tokens = Tokens { ink_dim: ink, ..t.clone() };
        let mut pieces = Vec::new();
        for (number, name) in thing.artists.iter().enumerate() {
            if number > 0 {
                pieces.push(text(",\u{a0}", 12.0, 16.0, 400.0, t.ink_dim).flex_none().into_any_element());
            }
            let id = ("card-artist", at * 100 + number);
            pieces.push(artist(id, name, &tokens, &self.parts, window, cx).flex_none().into_any_element());
        }
        line.children(pieces)
    }

    /// Plays the whole of it; there while the mouse or the keyboard is on the card.
    fn play_button(
        &self,
        at: usize,
        key: ElementId,
        card: Touch,
        t: &Tokens,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Group {
        let id: ElementId = (names(self.kind).play, at).into();
        let focus = focus(&id, window, cx);
        let name = id.to_string();
        let shadow = BoxShadow::new(px(0.0), css(6.0), Rgba { a: 0.4, ..t.shade }.into()).blur_radius(css(18.0) / 2.0);
        let button = div()
            .id(id)
            .debug_selector(|| name)
            .absolute()
            .bottom(tw(2.0))
            .right(tw(2.0))
            .size(tw(10.0))
            .flex()
            .items_center()
            .justify_center()
            .rounded_full()
            .bg(t.accent)
            .text_color(t.on_accent)
            .shadow(vec![shadow])
            .track_focus(&focus.handle)
            .on_click(cx.listener(move |cards, _, _, cx| {
                cx.stop_propagation();
                if let Some(thing) = cards.things.get(at) {
                    play(cards.kind, vec![thing.id.to_string()], false, &cards.parts, cx);
                }
            }))
            .child(glyph("play_arrow", 24.0, true))
            .child(Tip::new((names(self.kind).play_tip, at), cx.global::<Words>().t("common.playAll")));
        Over::cover(card.is_over || focus.visible).draw(key, button, window, cx)
    }

    fn artist(&self, blank: Blank, thing: &Thing, window: &mut Window, cx: &mut Context<Self>) -> Stateful<Div> {
        let Blank { at, card, touched: (id, touch), is_chosen, check, cover: painted, t } = blank;
        let side = self.side();
        let covers = &self.parts.covers;
        let picture = covers.online_picture(thing.online.as_ref(), thing.cover.as_deref(), thing.stock, side / 2.0);
        let shadow = BoxShadow::new(px(0.0), css(8.0), Rgba { a: 0.3, ..t.shade }.into()).blur_radius(css(22.0) / 2.0);
        let heart = thing.is_liked.then(|| {
            badge("favorite", &t).debug_selector(|| format!("artist-liked-{at}")).bottom(tw(1.0)).right(tw(1.0))
        });
        let round = div()
            .relative()
            .size(side)
            .rounded_full()
            .bg(t.surface_2)
            .shadow(vec![shadow])
            .child(picture)
            .children(heart)
            .children(check.map(|check| div().absolute().bottom(tw(1.0)).left(tw(1.0)).child(check)));
        let round = motion::named_cover(&painted, touch.is_over, lifted(&id, touch, true, round, window, cx));
        let name = match thing.title.as_ref() {
            "" => cx.global::<Words>().t("common.unknownArtist"),
            _ => thing.title.clone(),
        };
        let title = self.title(at, &painted, name.clone(), text(name, 13.5, 18.0, 500.0, t.ink), window, cx);
        let hover = if is_chosen { t.accent_soft } else { Rgba { a: 0.6 * t.surface_2.a, ..t.surface_2 } };
        card.mr(tw(2.0))
            .mb(tw(4.0))
            .w(css(160.0))
            .flex()
            .flex_col()
            .items_center()
            .gap(tw(2.5))
            .p(tw(3.0))
            .rounded(css(PANEL))
            .when(is_chosen, |d| d.bg(t.accent_soft))
            .hover(move |s| s.bg(hover))
            .child(round)
            .child(div().w_full().flex().justify_center().child(title))
    }

    fn genre(&self, blank: Blank, thing: &Thing, window: &mut Window, cx: &mut Context<Self>) -> Stateful<Div> {
        let Blank { at, card, touched: (id, touch), is_chosen, check, cover: painted, t } = blank;
        let side = self.side();
        let cover = self.parts.covers.picture(thing.cover.as_deref(), thing.stock, css(COVER));
        let shadow = BoxShadow::new(px(0.0), css(10.0), Rgba { a: 0.4, ..t.shade }.into()).blur_radius(css(24.0) / 2.0);
        let glow = thing.glow.unwrap_or(t.surface_2);
        // `color-mix(in srgb, <glow> 55%, black)`.
        let dark = Rgba { r: glow.r * 0.55, g: glow.g * 0.55, b: glow.b * 0.55, a: 1.0 };
        let fill = css_linear_gradient(135.0, &css_color_stops(&[(glow.into(), None), (dark.into(), None)]));
        let title = label(thing.title.clone(), 17.0, 25.5, 600.0).text_color(t.on_media);
        let title = self.title(at, &painted, thing.title.clone(), title, window, cx);
        let count = cx.global::<Words>().count("common.songWithCount", thing.song_count);
        let picture = div().flex_none().size(side).rounded(css(COVER)).shadow(vec![shadow]).child(cover);
        let turn = if touch.is_over { -2.0 } else { 0.0 };
        let turn = motion::glide((id.clone(), "turned"), turn, Timing::new(ms(300), Curve::Out), window, cx);
        let picture = closer(&id, touch, picture, window, cx).turn(Radians(turn.to_radians()));
        let picture = motion::named_cover(&painted, touch.is_over, picture);
        let lines = div()
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .child(div().flex().child(title))
            .child(text(count, 12.0, 16.0, 400.0, Rgba { a: 0.7, ..t.on_media }).mt(tw(0.5)))
            .children(check.map(|check| div().mt(tw(2.0)).flex().child(check)));
        card.relative()
            .mb(tw(6.0))
            .mr(tw(6.0))
            .w(tw(72.0))
            .h(tw(32.0))
            .children(is_chosen.then(|| outline(2.0, Some(PANEL), 0.0, window, cx)))
            .child(
                div()
                    .size_full()
                    .flex()
                    .items_center()
                    .gap(tw(4.0))
                    .p(tw(4.0))
                    .rounded(css(PANEL))
                    .overflow_hidden()
                    .bg(fill)
                    .child(picture)
                    .child(lines),
            )
    }

    /// The side of the picture.
    fn side(&self) -> Pixels {
        match self.kind {
            Kind::Artists => css(160.0) - tw(3.0) * 2.0,
            Kind::Genres => css(88.0),
            Kind::Playlists => css(152.0),
            _ => css(184.0),
        }
    }

    /// What one card takes of the grid: the least width of a column (`MIN_ITEM_WIDTH`) and its own
    /// height with the room under it.
    fn cell(&self) -> Size<Pixels> {
        let name = css_line(18.0);
        let under_cover = self.side() + tw(2.0) + name + tw(0.5) + css_line(16.0) + tw(6.0);
        let (width, height) = match self.kind {
            Kind::Artists => (175.0, self.side() + tw(3.0) * 2.0 + tw(2.5) + name + tw(4.0)),
            Kind::Genres => (320.0, tw(32.0) + tw(6.0)),
            Kind::Playlists => (175.0, under_cover),
            _ => (220.0, under_cover + tw(0.5) + css_line(14.0)),
        };
        size(css(width), height)
    }
}

/// A round sign in a corner of a picture.
fn badge(icon: &'static str, t: &Tokens) -> Div {
    div()
        .absolute()
        .size(tw(7.0))
        .flex()
        .items_center()
        .justify_center()
        .rounded_full()
        .bg(t.surface_3)
        .text_color(t.echo)
        .shadow(vec![shadow_float(t)])
        .child(glyph(icon, 15.0, true))
}

/// `rounded-cover` and `rounded-panel`.
const COVER: f32 = 8.0;
const PANEL: f32 = 12.0;

/// What the parts of a card are called, apart for each kind: a page may show several.
struct Names {
    check: &'static str,
    title: &'static str,
    title_tip: &'static str,
    play: &'static str,
    play_tip: &'static str,
}

fn names(kind: Kind) -> &'static Names {
    macro_rules! names {
        ($noun:literal) => {
            &Names {
                check: concat!($noun, "-check"),
                title: concat!($noun, "-title"),
                title_tip: concat!($noun, "-title-tip"),
                play: concat!($noun, "-play"),
                play_tip: concat!($noun, "-play-tip"),
            }
        };
    }
    match kind {
        Kind::Artists => names!("artist"),
        Kind::Genres => names!("genre"),
        Kind::Playlists => names!("playlist"),
        _ => names!("album"),
    }
}

/// Plays the songs of these, as the queue of the one or of none when there are several.
pub fn play(kind: Kind, ids: Vec<String>, is_shuffled: bool, parts: &Parts, cx: &mut App) {
    let from = match ids.as_slice() {
        [one] => kind.source(one),
        _ => Source::SONGS,
    };
    things::with_songs(kind, ids, parts, cx, move |list, parts, cx| {
        parts.deck.read(cx).press(Press::List { list, is_shuffled, from });
    });
}

impl Render for Cards {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        match self.placing {
            Placing::Grid => {
                let (cards, cell) = (cx.entity(), self.cell());
                let grid = |id: &'static str, of: Range<usize>| {
                    let cards = cards.clone();
                    windowed::grid(id, of.len(), cell, move |range, window, cx| {
                        let range = of.start + range.start..of.start + range.end;
                        cards.update(cx, |cards, cx| cards.cards(range, window, cx))
                    })
                };
                let count = self.things.len();
                let page = placed(div(), &Self::outer_box());
                // With nothing above them there is nothing to be apart from.
                match self.apart.clone().filter(|(first, _)| (1..count).contains(first)) {
                    Some((first, title)) => page
                        .child(grid("cards", 0..first))
                        .child(
                            div().debug_selector(|| "cards-apart".into()).pt(tw(2.0)).child(SectionTitle::new(title)),
                        )
                        .child(grid("cards-below", first..count)),
                    None => page.child(grid("cards", 0..count)),
                }
            }
            Placing::Lines(most) => {
                let count = self.things.len().min(most);
                placed(div(), &Self::outer_box()).flex().flex_wrap().children(self.cards(0..count, window, cx))
            }
            Placing::Spread(most) => {
                let count = self.things.len().min(most);
                let mut cards = self.cards(0..count, window, cx).into_iter();
                let share = |_| div().flex_1().min_w_0().flex().justify_center().children(cards.next());
                placed(div(), &Self::outer_box()).flex().children((0..most).map(share))
            }
        }
    }
}
