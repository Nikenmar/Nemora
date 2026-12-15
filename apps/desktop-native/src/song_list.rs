//! The songs of a page (`SongsPage/Song.tsx` in a `VirtualizedList`): one list for every page that
//! shows songs, which says what plays from it, what its menu adds and what its rows are numbered by.

use std::cell::Cell;
use std::collections::HashMap;
use std::ops::Range;
use std::rc::Rc;

use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use nemora_app::sound::{SoundBoard, own_name};
use nemora_i18n::Options;

use crate::covers::Stock;
use crate::css::{css, tw};
use crate::drag::{Chip, Dragged};
use crate::fonts::SANS;
use crate::layers::{Menu, MenuItem, Menus, Tip, shadow_float};
use crate::navigation::Page;
use crate::parts::Parts;
use crate::player::{Bar, Press, Source};
use crate::primitives::focus::{focus, outline};
use crate::primitives::link::{cut, link};
use crate::primitives::windowed::{self, Spot, Windowed};
use crate::primitives::{Checkbox, glyph, tabular, text};
use crate::selection::Kind;
use crate::shell::Size;
use crate::song_menu;
use crate::songs::{SongItem, playable};
use crate::theme::Tokens;
use crate::words::Words;

/// `SONG_ROW_HEIGHT`: a row and the 2 px under it.
pub const ROW: f32 = 52.0;
/// What a line under a row adds to it.
const NOTE: f32 = 18.0;

type PlayPlace = Rc<dyn Fn(usize, &mut Window, &mut App)>;

/// What a double click on a row does.
#[derive(Clone)]
pub enum Plays {
    /// The list becomes the queue, made from this.
    List(Source),
    /// The song plays and the queue stays as it is.
    Song,
    /// What the page says, given the row's place.
    Place(PlayPlace),
}

/// The page's own items at the top of a row's menu, given the row's place and the songs the act is
/// for: all the chosen ones when the row is among them.
pub type Extra = Rc<dyn Fn(usize, &[String], &App) -> Vec<MenuItem>>;

/// Takes the row at the first place to the second one.
type Arrange = Rc<dyn Fn(usize, usize, &mut Window, &mut App)>;

/// The row of the list that is being dragged.
#[derive(Clone, Copy)]
struct Carried {
    at: usize,
    /// How far under the row's top the mouse holds it.
    grip: Pixels,
}

/// The row as it follows the mouse.
struct Ghost {
    list: WeakEntity<SongList>,
    at: usize,
    width: Pixels,
}

/// The row that stands at `place` while the one at `from` is held over `to`.
fn standing(place: usize, from: usize, to: usize) -> usize {
    match place {
        place if place == to => from,
        place if from <= place && place < to => place + 1,
        place if to < place && place <= from => place - 1,
        place => place,
    }
}

/// What the rows show of the player.
#[derive(Debug, Clone, PartialEq)]
struct Shown {
    current: Option<String>,
    is_playing: bool,
    is_liked: bool,
    sounds: SoundBoard,
    shows_index: bool,
    shows_track: bool,
}

impl Shown {
    fn of(bar: &Bar) -> Self {
        Self {
            current: bar.song.as_ref().map(|song| song.id.clone()),
            is_playing: bar.is_playing,
            is_liked: bar.is_liked,
            sounds: bar.sound.clone(),
            shows_index: bar.preferences.numbers_songs,
            shows_track: bar.preferences.numbers_by_track,
        }
    }
}

pub struct SongList {
    parts: Parts,
    songs: Rc<Vec<SongItem>>,
    plays: Plays,
    extra: Option<Extra>,
    /// The rows can be dragged to other places.
    arrange: Option<Arrange>,
    carried: Option<Carried>,
    /// What tells the rows apart where a song may be there twice; empty where it is not.
    keys: Vec<SharedString>,
    /// Which of the rows with the song that plays is the one playing, where that is known.
    current: Option<usize>,
    /// The rows know their place on an album.
    has_tracks: bool,
    /// Under each song, why it is here.
    reasons: Option<Rc<Vec<SharedString>>>,
    /// A line under every row, in their order.
    notes: Option<Rc<Vec<SharedString>>>,
    /// The songs stand as short cards in so many columns, not as rows.
    columns: Option<usize>,
    /// No more rows than this are drawn; the acts are for all of the songs.
    most: usize,
    shown: Shown,
    spot: Rc<Cell<Spot>>,
}

impl SongList {
    pub fn new(parts: &Parts, plays: Plays, cx: &mut Context<Self>) -> Self {
        cx.observe(&parts.deck, |list, deck, cx| {
            let shown = Shown::of(deck.read(cx).bar());
            if list.shown != shown {
                list.shown = shown;
                cx.notify();
            }
        })
        .detach();
        cx.observe(&parts.selection, |_, _, cx| cx.notify()).detach();
        Self {
            parts: parts.clone(),
            songs: Rc::default(),
            plays,
            extra: None,
            arrange: None,
            carried: None,
            keys: Vec::new(),
            current: None,
            has_tracks: false,
            reasons: None,
            notes: None,
            columns: None,
            most: usize::MAX,
            shown: Shown::of(parts.deck.read(cx).bar()),
            spot: Rc::default(),
        }
    }

    pub fn extra(mut self, extra: impl Fn(usize, &[String], &App) -> Vec<MenuItem> + 'static) -> Self {
        self.extra = Some(Rc::new(extra));
        self
    }

    /// Numbers the rows by the album's tracks when the user prefers so.
    pub fn with_tracks(mut self) -> Self {
        self.has_tracks = true;
        self
    }

    /// Lets the user put the rows in another order, by the mouse or with Shift and an arrow.
    pub fn arranged_by(mut self, arrange: impl Fn(usize, usize, &mut Window, &mut App) + 'static) -> Self {
        self.arrange = Some(Rc::new(arrange));
        self
    }

    /// The songs stand as short cards in columns (`SongCard` with `compactDuration`).
    pub fn in_columns(mut self) -> Self {
        self.columns = Some(1);
        self
    }

    /// What the queue made from the list is said to be made from.
    pub fn play_from(&mut self, source: Source) {
        self.plays = Plays::List(source);
    }

    pub fn songs(&self) -> &Rc<Vec<SongItem>> {
        &self.songs
    }

    pub fn show(&mut self, songs: Vec<SongItem>, cx: &mut Context<Self>) {
        self.keys = if self.arrange.is_some() { keys(&songs) } else { Vec::new() };
        self.songs = Rc::new(songs);
        cx.notify();
    }

    /// Says which row plays, where the song that plays may be in the list twice.
    pub fn show_current(&mut self, current: Option<usize>, cx: &mut Context<Self>) {
        if self.current != current {
            self.current = current;
            cx.notify();
        }
    }

    /// Whether a row is being dragged.
    pub fn is_carrying(&self, cx: &App) -> bool {
        self.carried.is_some() && cx.has_active_drag()
    }

    /// The place of the dragged row and the one it would take if it were let go now.
    fn landing(&self, window: &Window, cx: &App) -> Option<(usize, usize)> {
        let carried = self.carried.filter(|_| cx.has_active_drag())?;
        let (spot, mouse) = (self.spot.get(), window.mouse_position());
        if mouse.x < spot.bounds.left() || mouse.x > spot.bounds.right() || spot.row <= px(0.0) {
            return Some((carried.at, carried.at));
        }
        let middle = mouse.y - carried.grip + spot.row / 2.0;
        let to = ((middle - spot.bounds.top()) / spot.row).max(0.0) as usize;
        Some((carried.at, to.min(self.songs.len().saturating_sub(1))))
    }

    fn drop_row(&mut self, dragged: &Dragged, window: &mut Window, cx: &mut Context<Self>) {
        let landing = self.carried.filter(|_| dragged.list == cx.entity_id()).map(|carried| {
            // The drag is over by now, and the place is still to be told.
            let (spot, mouse) = (self.spot.get(), window.mouse_position());
            let middle = mouse.y - carried.grip + spot.row / 2.0;
            ((middle - spot.bounds.top()) / spot.row).max(0.0) as usize
        });
        self.carried = None;
        if let Some(to) = landing {
            self.take(dragged.at, to.min(self.songs.len().saturating_sub(1)), window, cx);
        }
        cx.notify();
    }

    fn take(&self, from: usize, to: usize, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(arrange) = self.arrange.clone().filter(|_| from != to) {
            // The page that owns the list changes it.
            window.defer(cx, move |window, cx| arrange(from, to, window, cx));
        }
    }

    fn on_row_key(&self, at: usize, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let key = &event.keystroke;
        if !key.modifiers.shift || key.modifiers.number_of_modifiers() != 1 {
            return;
        }
        let to = match key.key.as_str() {
            "up" => at.checked_sub(1),
            "down" => Some(at + 1).filter(|to| *to < self.songs.len()),
            _ => return,
        };
        cx.stop_propagation();
        if let Some(to) = to {
            self.take(at, to, window, cx);
        }
    }

    /// Gives every row, in their order, the reason it is here.
    pub fn show_reasons(&mut self, reasons: Option<Vec<SharedString>>, cx: &mut Context<Self>) {
        self.reasons = reasons.map(Rc::new);
        cx.notify();
    }

    /// Writes a line of its own under every row, in their order.
    pub fn show_notes(&mut self, notes: Vec<SharedString>, cx: &mut Context<Self>) {
        self.notes = Some(Rc::new(notes));
        cx.notify();
    }

    /// Draws so many columns and rows of cards.
    pub fn show_columns(&mut self, columns: usize, rows: usize, cx: &mut Context<Self>) {
        if self.columns != Some(columns) {
            self.columns = Some(columns);
            cx.notify();
        }
        self.show_first(columns * rows, cx);
    }

    /// Draws the first `most` songs only.
    pub fn show_first(&mut self, most: usize, cx: &mut Context<Self>) {
        if self.most != most {
            self.most = most;
            cx.notify();
        }
    }

    pub fn spot(&self) -> Spot {
        self.spot.get()
    }

    /// The songs that may be played: all but the blocked ones.
    pub fn playable(&self) -> Vec<String> {
        playable(&self.songs)
    }

    /// Plays the whole list from its first song, or mixed.
    pub fn play_all(&self, is_shuffled: bool, cx: &App) {
        let Plays::List(from) = &self.plays else { return };
        let press = Press::List { list: playable(&self.songs), is_shuffled, from: from.clone() };
        self.parts.deck.read(cx).press(press);
    }

    /// Does what the list does with the song of this place.
    pub fn play(&self, at: usize, window: &mut Window, cx: &mut App) {
        let Some(song) = self.songs.get(at) else { return };
        let id = song.id.to_string();
        let press = match &self.plays {
            Plays::List(from) => Press::Song { list: playable(&self.songs), song: id, from: from.clone() },
            Plays::Song => Press::Play(id),
            Plays::Place(play) => return play.clone()(at, window, cx),
        };
        self.parts.deck.read(cx).press(press);
    }

    /// Ctrl+A, and the page's own button for it.
    pub fn select_all(&self, cx: &mut App) {
        let songs = self.songs.clone();
        // Of a shelf only the cards that are seen are chosen.
        let most = if self.columns.is_some() { self.most } else { usize::MAX };
        self.parts.selection.update(cx, |selection, cx| {
            selection.all(Kind::Songs, songs.iter().take(most).map(|song| song.id.as_ref()), cx)
        });
    }

    fn click(&mut self, at: usize, event: &ClickEvent, window: &mut Window, cx: &mut Context<Self>) {
        if event.click_count() == 2 || event.is_keyboard() {
            return self.play(at, window, cx);
        }
        let (songs, modifiers) = (self.songs.clone(), event.modifiers());
        let Some(id) = songs.get(at).map(|song| song.id.clone()) else { return };
        self.parts.selection.update(cx, |selection, cx| {
            if modifiers.shift {
                selection.up_to(Kind::Songs, songs.iter().map(|song| song.id.as_ref()), &id, cx);
            } else if modifiers.control || selection.is_on(Kind::Songs) {
                selection.toggle(Kind::Songs, &id, cx);
            }
        });
    }

    fn show_menu(&mut self, at: usize, place: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(song) = self.songs.get(at) else { return };
        let selection = self.parts.selection.read(cx);
        let chosen = selection.with(Kind::Songs, &song.id);
        let list = cx.weak_entity();
        let about = song_menu::Row {
            is_chosen: selection.has(Kind::Songs, &song.id),
            extra: self.extra.as_ref().map(|extra| extra(at, &chosen, cx)).unwrap_or_default(),
            chosen,
            is_liked: self.is_liked(song),
            has_reason: self.reasons.as_ref().and_then(|reasons| reasons.get(at)).is_some_and(|why| !why.is_empty()),
            play: Rc::new(move |window, cx| {
                let _ = list.update(cx, |list, cx| list.play(at, window, cx));
            }),
        };
        let menu = song_menu::of_song(song, about, &self.parts, window, cx);
        Menus::show(menu, place, window, cx);
    }

    fn is_current(&self, song: &SongItem) -> bool {
        self.shown.current.as_deref() == Some(song.id.as_ref())
    }

    fn key(&self, at: usize) -> ElementId {
        ElementId::Name(self.keys.get(at).unwrap_or(&self.songs[at].id).clone())
    }

    fn is_liked(&self, song: &SongItem) -> bool {
        if self.is_current(song) { self.shown.is_liked } else { song.is_liked }
    }

    /// What the row is numbered by, if anything.
    fn number(&self, song: &SongItem, at: usize) -> Option<String> {
        if self.has_tracks && self.shown.shows_track {
            return Some(song.track.map_or_else(|| "--".to_owned(), |track| track.to_string()));
        }
        self.shown.shows_index.then(|| (at + 1).to_string())
    }

    fn rows(&mut self, range: Range<usize>, window: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let t = cx.global::<Tokens>().clone();
        // The list may have become shorter since the layout.
        let range = range.filter(|at| *at < self.songs.len());
        let Some((from, to)) = self.landing(window, cx) else {
            return range.map(|at| self.noted(at, &t, window, cx).into_any_element()).collect();
        };
        range
            .map(|place| match standing(place, from, to) {
                // Its place is kept free for it.
                at if at == from => div().h(css(ROW)).into_any_element(),
                at => self.row(at, &t, window, cx).into_any_element(),
            })
            .collect()
    }

    /// The row with the line under it, if there is one.
    fn noted(&self, at: usize, t: &Tokens, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let row = div().child(self.row(at, t, window, cx));
        let Some(notes) = &self.notes else { return row };
        let note = text(notes.get(at).cloned().unwrap_or_default(), 11.5, 14.0, 400.0, t.ink_dim);
        row.h(css(ROW + NOTE)).child(div().mt(css(-4.0)).pl(css(59.2)).child(cut(note)))
    }

    /// `Song.tsx`.
    fn row(&self, at: usize, t: &Tokens, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let songs = self.songs.clone();
        let song = &songs[at];
        let size = Size::of(window);
        let words = cx.global::<Words>().clone();
        let selection = self.parts.selection.read(cx);
        let (is_choosing, is_chosen) = (selection.is_on(Kind::Songs), selection.has(Kind::Songs, &song.id));
        let is_current = self.is_current(song) && self.current.is_none_or(|current| current == at);

        let mark = if is_choosing {
            let (parts, id) = (self.parts.clone(), song.id.clone());
            let check = Checkbox::new(("song-check", at), is_chosen).on_change(move |_, _, cx| {
                cx.stop_propagation();
                parts.selection.update(cx, |selection, cx| selection.toggle(Kind::Songs, &id, cx));
            });
            Some(div().flex_none().w(tw(6.0)).flex().items_center().justify_center().child(check))
        } else if song.is_blocked {
            let sign = glyph("block", 18.0, false).text_color(t.ink_dim);
            let said =
                words.with("notifications.songBlacklisted", &Options::new().text("title", song.title.to_string()));
            Some(
                div()
                    .flex_none()
                    .w(tw(6.0))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(sign)
                    .child(Tip::new(("song-blocked", at), said)),
            )
        } else {
            self.number(song, at).map(|number| {
                let number = tabular(text(number, 12.0, 16.0, 400.0, t.ink_dim));
                div().flex_none().w(tw(7.0)).flex().justify_end().child(number)
            })
        };

        let focus = focus(&self.key(at), window, cx);
        let ring = focus.visible.then(|| outline(-2.0, Some(8.0), 0.0, window, cx));
        let (fill, hover) = if is_chosen { (Some(t.accent_soft), t.accent_soft) } else { (None, t.surface_2) };
        let row = div()
            .id(self.key(at))
            .debug_selector(|| format!("song-{at}"))
            .group(ROW_GROUP)
            .relative()
            .h(css(50.0))
            .mr(tw(3.0))
            .rounded(css(8.0))
            .flex()
            .items_center()
            .px(css(10.0))
            .gap(css(14.0))
            .when_some(fill, |d, fill| d.bg(fill))
            .when(!is_chosen && song.is_blocked, |d| d.opacity(0.4))
            .hover(move |s| s.bg(hover))
            .track_focus(&focus.handle)
            .on_click(cx.listener(move |list, event, window, cx| list.click(at, event, window, cx)))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |list, event: &MouseDownEvent, window, cx| {
                    cx.stop_propagation();
                    list.show_menu(at, event.position, window, cx);
                }),
            )
            .children(mark)
            .child(self.cover(at, song, is_current, t, cx))
            .child(self.words(at, song, is_current, size, t, &words, window, cx))
            .children(ring);
        let row = if self.arrange.is_some() { self.draggable(at, row, cx) } else { self.carried_away(at, row, cx) };
        div().h(css(ROW)).child(row)
    }

    /// `SongCard.tsx` with its length: the cover, the words, the heart and how long it plays.
    fn card(&self, at: usize, t: &Tokens, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let songs = self.songs.clone();
        let song = &songs[at];
        let words = cx.global::<Words>().clone();
        let selection = self.parts.selection.read(cx);
        let (is_choosing, is_chosen) = (selection.is_on(Kind::Songs), selection.has(Kind::Songs, &song.id));
        let is_current = self.is_current(song);
        let cover = self.parts.covers.picture(song.cover.as_deref(), Stock::Song, css(COVER));
        let button = if is_choosing {
            let (parts, id) = (self.parts.clone(), song.id.clone());
            let check = Checkbox::new(("song-check", at), is_chosen).on_change(move |_, _, cx| {
                cx.stop_propagation();
                parts.selection.update(cx, |selection, cx| selection.toggle(Kind::Songs, &id, cx));
            });
            div().absolute().bottom(tw(2.0)).right(tw(2.0)).child(check).into_any_element()
        } else {
            self.card_button(at, is_current && self.shown.is_playing, t, cx).into_any_element()
        };
        let cover = div()
            .relative()
            .flex_none()
            .size(tw(12.0))
            .rounded(css(COVER))
            .bg(t.surface_2)
            .child(cover)
            .when(song.is_blocked, |d| {
                d.child(div().absolute().inset_0().rounded(css(COVER)).bg(Rgba { a: 0.5, ..t.shade }))
            })
            .child(button)
            .when(is_chosen, |d| d.child(outline(2.0, Some(COVER), 0.0, window, cx)));
        let tag = song.version_tag().or_else(|| self.shown.sounds.own_of(&song.id).map(own_name));
        let (open, page) = (self.parts.clone(), Page::Song { id: song.id.to_string() });
        let title = link(
            ("song-title", at),
            cut(text(song.title.clone(), 13.5, 18.0, 500.0, if is_current { t.echo } else { t.ink })),
            move |_, cx| {
                cx.stop_propagation();
                open.open(page.clone(), cx);
            },
            window,
            cx,
        );
        let title = title.child(Tip::of_cut_text(("song-title-tip", at), song.title.clone()));
        let tag = tag.map(|tag| text(format!("- {tag}"), 12.5, 18.0, 400.0, t.ink_dim).flex_none());
        let info = div()
            .flex_1()
            .min_w_0()
            .px(tw(0.5))
            .child(div().flex().min_w_0().gap(css(4.0)).child(title).children(tag))
            .child(self.second_line(at, song, t, &words, window, cx).mt(tw(0.5)));
        let length = tabular(text(song.duration.clone(), 12.0, 16.0, 400.0, t.ink_dim)).flex_none();
        let focus = focus(&self.key(at), window, cx);
        let ring = focus.visible.then(|| outline(-2.0, Some(COVER), 0.0, window, cx));
        let hover = t.glass_hover;
        div()
            .id(self.key(at))
            .debug_selector(|| format!("song-{at}"))
            .group(ROW_GROUP)
            .relative()
            .flex_1()
            .min_w_0()
            .flex()
            .items_center()
            .gap(tw(3.0))
            .py(tw(1.5))
            .pr(tw(2.0))
            .rounded(css(COVER))
            .cursor_pointer()
            .hover(move |s| s.bg(hover))
            .track_focus(&focus.handle)
            .on_click(cx.listener(move |list, event, window, cx| list.click(at, event, window, cx)))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |list, event: &MouseDownEvent, window, cx| {
                    cx.stop_propagation();
                    list.show_menu(at, event.position, window, cx);
                }),
            )
            .when(song.is_blocked, |d| {
                let title = Options::new().text("title", song.title.to_string());
                d.child(Tip::new(("song-blocked", at), words.with("notifications.songBlacklisted", &title)))
            })
            .child(cover)
            .child(info)
            .child(self.heart(at, song, t, &words, cx))
            .child(length)
            .children(ring)
            .into_any_element()
    }

    /// The button over the cover of a card, there while the mouse is on the card or the song plays.
    fn card_button(&self, at: usize, is_playing: bool, t: &Tokens, cx: &mut Context<Self>) -> Stateful<Div> {
        let shadow = BoxShadow::new(px(0.0), css(6.0), Rgba { a: 0.4, ..t.shade }.into()).blur_radius(css(18.0) / 2.0);
        div()
            .id(("song-play", at))
            .debug_selector(|| format!("song-play-{at}"))
            .absolute()
            .bottom(tw(1.0))
            .right(tw(1.0))
            .size(tw(10.0))
            .flex()
            .items_center()
            .justify_center()
            .rounded_full()
            .bg(t.accent)
            .text_color(t.on_accent)
            .shadow(vec![shadow])
            .when(!is_playing, |d| d.opacity(0.0).group_hover(ROW_GROUP, |s| s.opacity(1.0)))
            .on_click(cx.listener(move |list, _, window, cx| {
                cx.stop_propagation();
                list.play(at, window, cx);
            }))
            .child(glyph(if is_playing { "pause" } else { "play_arrow" }, 24.0, true))
    }

    /// The cards, so many in a line.
    fn cards(&self, columns: usize, t: &Tokens, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let count = self.songs.len().min(self.most);
        let mut lines = div().w_full().flex().flex_col().gap(tw(1.0));
        for first in (0..count).step_by(columns) {
            let mut line = div().w_full().flex().gap(tw(7.0));
            for at in first..first + columns {
                // A place without a song keeps the others as narrow as they are above.
                let card = (at < count).then(|| self.card(at, t, window, cx));
                line = line.child(card.unwrap_or_else(|| div().flex_1().into_any_element()));
            }
            lines = lines.child(line);
        }
        lines
    }

    fn draggable(&self, at: usize, row: Stateful<Div>, cx: &mut Context<Self>) -> Stateful<Div> {
        let list = cx.weak_entity();
        let dragged = self.dragged(at, cx);
        let row = row.on_key_down(cx.listener(move |list, event, window, cx| list.on_row_key(at, event, window, cx)));
        row.on_drag(dragged, move |_, held, _, cx| {
            let mut width = px(0.0);
            let _ = list.update(cx, |list, cx| {
                list.carried = Some(Carried { at, grip: held.y });
                width = list.spot.get().bounds.size.width;
                cx.notify();
            });
            let list = list.clone();
            cx.new(|_| Ghost { list, at, width })
        })
    }

    /// What is dragged with this row: every chosen song when it is one of them.
    fn dragged(&self, at: usize, cx: &Context<Self>) -> Dragged {
        let song = &self.songs[at];
        let songs = self.parts.selection.read(cx).with(Kind::Songs, &song.id);
        let files = if self.arrange.is_some() {
            Vec::new()
        } else if songs.len() == 1 {
            song.path.iter().cloned().collect()
        } else {
            let is_taken = |song: &&SongItem| songs.iter().any(|id| *id == *song.id);
            self.songs.iter().filter(is_taken).filter_map(|song| song.path.clone()).collect()
        };
        Dragged { list: cx.entity_id(), at, songs, files, cover: song.cover.clone() }
    }

    /// Lets the row be dragged to a playlist or out of the window.
    fn carried_away(&self, at: usize, row: Stateful<Div>, cx: &mut Context<Self>) -> Stateful<Div> {
        let title = self.songs[at].title.clone();
        row.on_drag(self.dragged(at, cx), move |dragged, held, _, cx| {
            let words = match dragged.songs.len() {
                1 => title.clone(),
                count => cx.global::<Words>().count("common.songWithCount", count),
            };
            cx.new(|_| Chip { words, held })
        })
    }

    /// The cover with its play button, there while the mouse is on the row or the song plays.
    fn cover(&self, at: usize, song: &SongItem, is_current: bool, t: &Tokens, cx: &mut Context<Self>) -> Div {
        let is_playing = is_current && self.shown.is_playing;
        let cover = self.parts.covers.picture(song.cover.as_deref(), Stock::Song, px(0.0));
        let play = div()
            .id(("song-play", at))
            .debug_selector(|| format!("song-play-{at}"))
            .absolute()
            .inset_0()
            .flex()
            .items_center()
            .justify_center()
            .cursor_pointer()
            .bg(Rgba { a: 0.45, ..t.shade })
            .text_color(t.on_media)
            .when(!is_playing, |d| d.opacity(0.0).group_hover(ROW_GROUP, |s| s.opacity(1.0)))
            .on_click(cx.listener(move |list, _, window, cx| {
                cx.stop_propagation();
                list.play(at, window, cx);
            }))
            .child(glyph(if is_playing { "pause" } else { "play_arrow" }, 22.0, true));
        div()
            .relative()
            .flex_none()
            .size(css(38.0))
            .rounded(css(6.0))
            .bg(t.surface_2)
            .overflow_hidden()
            .child(cover)
            .child(play)
    }

    #[allow(clippy::too_many_arguments)]
    fn words(
        &self,
        at: usize,
        song: &SongItem,
        is_current: bool,
        size: Size,
        t: &Tokens,
        words: &Words,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let small = |content: SharedString, ink: Rgba| text(content, 12.0, 16.0, 400.0, ink);
        let tag = song.version_tag().or_else(|| self.shown.sounds.own_of(&song.id).map(own_name));
        let title = div()
            .flex()
            .min_w_0()
            .items_center()
            .gap(css(6.0))
            .children(is_current.then(|| bars(t)))
            .child(
                cut(text(song.title.clone(), 13.5, 18.0, 500.0, if is_current { t.echo } else { t.ink }))
                    .child(Tip::of_cut_text(("song-title", at), song.title.clone())),
            )
            .children(tag.map(|tag| text(format!("- {tag}"), 12.75, 18.0, 400.0, t.ink_dim).flex_none().ml(css(-2.0))));
        let info = share(1.7)
            .flex()
            .flex_col()
            .justify_center()
            .gap(tw(0.5))
            .child(title)
            .child(self.second_line(at, song, t, words, window, cx));
        let album = song.album.clone().map_or_else(
            || small(words.t("common.unknownAlbum"), t.ink_dim).into_any_element(),
            |album| {
                let parts = self.parts.clone();
                let open = album.to_string();
                let ink = t.ink;
                let name = cut(label_of(album.clone()))
                    .text_color(t.ink_dim)
                    .hover(move |s| s.text_color(ink))
                    .child(Tip::of_cut_text(("song-album-tip", at), album));
                link(
                    ("song-album", at),
                    name,
                    move |_, cx| {
                        cx.stop_propagation();
                        parts.open(Page::Album { id: open.clone() }, cx);
                    },
                    window,
                    cx,
                )
                .into_any_element()
            },
        );
        let number = |content: SharedString, width: f32, ink: Rgba| {
            div().flex_none().w(css(width)).flex().justify_end().child(tabular(small(content, ink)))
        };
        div()
            .flex_1()
            .min_w_0()
            .flex()
            .items_center()
            .gap(tw(4.0))
            .child(info)
            .when(!size.is_narrow(), |d| {
                d.child(share(1.0).flex().child(album)).child(number(song.year.clone(), 44.0, t.ink_faint))
            })
            .when(!size.is_small(), |d| d.child(self.heart(at, song, t, words, cx)))
            .child(number(song.duration.clone(), 48.0, t.ink_dim))
    }

    /// Who plays it, every name a link, and why it is here.
    fn second_line(
        &self,
        at: usize,
        song: &SongItem,
        t: &Tokens,
        words: &Words,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let small = |content: SharedString, ink: Rgba| text(content, 12.0, 16.0, 400.0, ink);
        let mut line = div().flex().min_w_0().overflow_hidden().h(css(16.0));
        if song.artists.is_empty() {
            line = line.child(small(words.t("common.unknownArtist"), t.ink_dim));
        }
        for (number, name) in song.artists.iter().enumerate() {
            if number > 0 {
                line = line.child(small(", ".into(), t.ink_dim).flex_none());
            }
            line = line.child(artist(("song-artist", at * 100 + number), name, t, &self.parts, window, cx));
        }
        if let Some(reason) = self.reasons.as_ref().and_then(|reasons| reasons.get(at)).filter(|why| !why.is_empty()) {
            let (parts, id, title) = (self.parts.clone(), song.id.to_string(), song.title.to_string());
            let why = link(
                ("song-reason", at),
                cut(small(reason.clone(), t.ink_faint)),
                move |window, cx| {
                    cx.stop_propagation();
                    crate::prompts::why_song::open(id.clone(), title.clone(), &parts, window, cx);
                },
                window,
                cx,
            );
            line = line.child(small("\u{a0}·\u{a0}".into(), t.ink_faint).flex_none()).child(why);
        }
        line
    }

    fn heart(&self, at: usize, song: &SongItem, t: &Tokens, words: &Words, cx: &mut Context<Self>) -> Stateful<Div> {
        let is_liked = self.is_liked(song);
        let hover = Rgba { a: t.line.a * 0.6, ..t.line };
        let tip = words.t(if is_liked { "song.likedThisSong" } else { "song.dislikedThisSong" });
        div()
            .id(("song-heart", at))
            .debug_selector(|| format!("song-heart-{at}"))
            .flex_none()
            .size(tw(7.0))
            .flex()
            .items_center()
            .justify_center()
            .rounded_full()
            .cursor_pointer()
            .text_color(if is_liked { t.echo } else { t.ink_dim })
            .hover(move |s| s.bg(hover))
            .when(!is_liked, |d| d.opacity(0.0).group_hover(ROW_GROUP, |s| s.opacity(1.0)))
            .on_click(cx.listener(move |list, _, _, cx| {
                cx.stop_propagation();
                let Some(song) = list.songs.get(at) else { return };
                if let Some(live) = list.parts.live(cx) {
                    live.like(vec![song.id.to_string()], Some(!list.is_liked(song)));
                }
            }))
            .child(glyph("favorite", 17.0, is_liked))
            .child(Tip::new(("song-heart-tip", at), tip))
    }
}

/// The corners of a card.
const COVER: f32 = 6.0;

const ROW_GROUP: &str = "song-row";

/// A column of the row that takes this part of the free width (`minmax(0, <part>fr)`).
fn share(part: f32) -> Div {
    let mut column = div().flex_1().min_w_0();
    column.style().flex_grow = Some(part);
    column
}

fn label_of(words: SharedString) -> Div {
    crate::primitives::label(words, 12.0, 16.0, 400.0)
}

/// `SongArtist.tsx`: a name that opens its page.
pub fn artist(
    id: impl Into<ElementId>,
    name: &SharedString,
    t: &Tokens,
    parts: &Parts,
    window: &mut Window,
    cx: &mut App,
) -> Stateful<Div> {
    artist_of(id, name, text(name.clone(), 12.0, 16.0, 400.0, t.ink_dim), parts, window, cx)
}

/// [`artist`], the name drawn as `words`.
pub fn artist_of(
    id: impl Into<ElementId>,
    name: &SharedString,
    words: Div,
    parts: &Parts,
    window: &mut Window,
    cx: &mut App,
) -> Stateful<Div> {
    let page = Page::Artist { id: name.to_string() };
    let (open, parts) = ((page.clone(), parts.clone()), parts.clone());
    let words = cut(words);
    link(
        id,
        words,
        move |_, cx| {
            cx.stop_propagation();
            open.1.open(open.0.clone(), cx);
        },
        window,
        cx,
    )
    .on_mouse_down(MouseButton::Right, move |event, window, cx| {
        cx.stop_propagation();
        let (page, parts) = (page.clone(), parts.clone());
        let about = MenuItem::new(cx.global::<Words>().t("common.info"), move |_, cx| parts.open(page.clone(), cx));
        Menus::show(Menu::new().item(about.icon("info")), event.position, window, cx);
    })
}

/// `EqualizerBars`, where the animation stands when nothing moves.
fn bars(t: &Tokens) -> Div {
    div().flex_none().w(tw(3.5)).h(tw(3.0)).mr(tw(0.5)).flex().items_end().justify_between().children(
        [0.91, 0.45, 0.42, 0.93].map(|height| div().w(css(2.0)).h(tw(3.0 * height)).rounded_full().bg(t.echo)),
    )
}

/// The ids of the songs, told apart where one is there again.
fn keys(songs: &[SongItem]) -> Vec<SharedString> {
    let mut seen: HashMap<&str, usize> = HashMap::new();
    let mut keys = Vec::with_capacity(songs.len());
    for SongItem { id, .. } in songs {
        let count = seen.entry(id.as_ref()).or_default();
        *count += 1;
        keys.push(if *count == 1 { id.clone() } else { format!("{id}#{count}").into() });
    }
    keys
}

impl Render for Ghost {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = cx.global::<Tokens>().clone();
        let row = self.list.update(cx, |list, cx| {
            (self.at < list.songs.len()).then(|| list.row(self.at, &t, window, cx).into_any_element())
        });
        div()
            .w(self.width - tw(3.0))
            .h(css(50.0))
            // It is drawn outside of the shell that gives the others their font.
            .font_family(SANS)
            .text_color(t.ink)
            .rounded(css(8.0))
            .bg(t.surface_2)
            .shadow(vec![shadow_float(&t)])
            .child(div().w(self.width).children(row.ok().flatten()))
    }
}

impl Render for SongList {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if let Some(columns) = self.columns {
            let t = cx.global::<Tokens>().clone();
            return self.cards(columns, &t, window, cx);
        }
        if !cx.has_active_drag() {
            self.carried = None;
        }
        let (list, row) = (cx.entity(), if self.notes.is_some() { ROW + NOTE } else { ROW });
        let rows: Windowed =
            windowed::rows("songs", self.songs.len().min(self.most), css(row), move |range, window, cx| {
                list.update(cx, |list, cx| list.rows(range, window, cx))
            });
        div()
            .w_full()
            .when(self.arrange.is_some(), |d| {
                d.on_drop(cx.listener(|list, dragged: &Dragged, window, cx| list.drop_row(dragged, window, cx)))
            })
            .child(rows.keep(&self.spot))
    }
}

#[cfg(test)]
mod tests {
    use super::standing;

    #[test]
    fn rows_make_room_for_the_one_dragged() {
        let order = |from, to| (0..5).map(|place| standing(place, from, to)).collect::<Vec<_>>();
        assert_eq!(order(1, 3), [0, 2, 3, 1, 4]);
        assert_eq!(order(3, 1), [0, 3, 1, 2, 4]);
        assert_eq!(order(0, 4), [1, 2, 3, 4, 0]);
        assert_eq!(order(2, 2), [0, 1, 2, 3, 4]);
    }
}
