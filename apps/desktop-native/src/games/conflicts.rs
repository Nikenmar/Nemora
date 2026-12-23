//! The conflicts of the artists' names, one after another as the duels are: which spelling of a name
//! stays, or whether a name is of one artist or of several. A pick is written to the songs' files.

use std::cell::Cell;
use std::cmp::Reverse;
use std::rc::Rc;
use std::time::Duration;

use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;

use self::songs::Songs;
use super::{Key, Leave, header, hint, ring, window_buttons};
use crate::conflicts::{self, Conflict, Ignored, Kind};
use crate::css::{css, tw};
use crate::parts::Parts;
use crate::primitives::button::spinner;
use crate::primitives::scrollbar::{self, scrollbar as bar};
use crate::primitives::{Button, EmptyState, Size, Variant, glyph, tabular, text};
use crate::selection;
use crate::shelf::{self, Reader};
use crate::theme::Tokens;
use crate::things::{self, Thing};
use crate::words::Words;

mod songs;

/// How long what was picked is shown before the next conflict.
const OUTCOME: Duration = Duration::from_millis(700);
/// The room for the pictures of a card, and a picture among others there.
const PICTURE: f32 = 160.0;
const SMALL: f32 = 104.0;
/// The artists of one name whose pictures are shown.
const PICTURES: usize = 3;
/// A card among more than two.
const NARROW: f32 = 224.0;
/// `rounded-panel`.
const CORNER: f32 = 12.0;
const DIGITS: [&str; 9] = ["1", "2", "3", "4", "5", "6", "7", "8", "9"];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Phase {
    Asking,
    /// The next conflict is looked for.
    Reading,
    /// The pick of this side is being written.
    Writing(usize),
    Over(usize),
    /// There are no more.
    Done,
}

/// A conflict with what its cards show.
struct Deal {
    conflict: Conflict,
    /// The spellings, those of the most songs first; or the name, and after it the artists it is made of.
    artists: Vec<Thing>,
    /// How many conflicts came before this one, and how many there are with it.
    before: usize,
    left: usize,
}

/// The first conflict but for the ones left for later.
fn deal(reader: &Reader, ignored: Ignored, later: &[Conflict], settled: usize) -> Result<Option<Deal>, String> {
    let mut all = conflicts::all(reader, ignored)?;
    all.retain(|conflict| !later.contains(conflict));
    let left = all.len();
    let Some(conflict) = all.into_iter().next() else { return Ok(None) };
    let mut names = conflict.names.clone();
    if conflict.kind == Kind::Separate {
        names.insert(0, conflict.name.clone());
    }
    let known = things::by_ids(reader, selection::Kind::Artists, &names)?;
    let artist = |name: String| {
        let known = known.iter().find(|thing| thing.id == name).cloned();
        known.unwrap_or_else(|| Thing::unknown(selection::Kind::Artists, name))
    };
    let mut artists: Vec<Thing> = names.into_iter().map(artist).collect();
    if conflict.kind == Kind::Same {
        artists.sort_by_key(|artist| Reverse(artist.song_count));
    }
    Ok(Some(Deal { conflict, artists, before: settled + later.len(), left }))
}

pub struct Conflicts {
    parts: Parts,
    /// The conflict in the window; it stays in sight until the next one is found.
    deal: Option<Deal>,
    phase: Phase,
    /// How many were resolved or ignored since the window was opened.
    settled: usize,
    later: Vec<Conflict>,
    cards: Vec<FocusHandle>,
    /// Where the button with the number of songs of each name was drawn last.
    counts: Vec<Rc<Cell<Bounds<Pixels>>>>,
    /// The songs of the name whose button was pressed.
    songs: Option<Songs>,
    scroll: ScrollHandle,
    _next: Task<()>,
    _songs: Task<()>,
}

impl EventEmitter<Leave> for Conflicts {}

impl Conflicts {
    pub fn new(parts: Parts, cx: &mut Context<Self>) -> Self {
        let mut conflicts = Self {
            parts,
            deal: None,
            phase: Phase::Reading,
            settled: 0,
            later: Vec::new(),
            cards: Vec::new(),
            counts: Vec::new(),
            songs: None,
            scroll: ScrollHandle::new(),
            _next: Task::ready(()),
            _songs: Task::ready(()),
        };
        conflicts.next(cx);
        conflicts
    }

    /// The conflict that waits for an answer.
    pub fn asked(&self) -> Option<&Conflict> {
        self.asking().map(|deal| &deal.conflict)
    }

    fn asking(&self) -> Option<&Deal> {
        self.deal.as_ref().filter(|_| self.phase == Phase::Asking)
    }

    fn next(&mut self, cx: &mut Context<Self>) {
        let (shelf, later, settled) = (self.parts.shelf.clone(), self.later.clone(), self.settled);
        let ignored = Ignored::of_late(&self.parts, cx);
        self._next = shelf::ask(
            self,
            &shelf,
            cx,
            move |reader| deal(reader, ignored, &later, settled),
            |conflicts, dealt, cx| {
                match dealt {
                    Ok(Some(deal)) => conflicts.lay_out(deal, cx),
                    Ok(None) => conflicts.phase = Phase::Done,
                    Err(error) => {
                        log::warn!("the artists' conflicts: {error}");
                        cx.emit(Leave::Close);
                    }
                }
                cx.notify();
            },
        );
    }

    fn lay_out(&mut self, deal: Deal, cx: &mut Context<Self>) {
        let sides = sides(&deal);
        self.cards = (0..sides).map(|_| cx.focus_handle().tab_stop(true)).collect();
        self.counts = deal.artists.iter().map(|_| Rc::default()).collect();
        self.scroll = ScrollHandle::new();
        (self.deal, self.phase) = (Some(deal), Phase::Asking);
    }

    /// Shows the songs of this name by its button.
    fn show_songs(&mut self, at: usize, cx: &mut Context<Self>) {
        let Some(name) = self.asking().map(|deal| deal.artists[at].title.clone()) else { return };
        let (shelf, asked) = (self.parts.shelf.clone(), name.to_string());
        self._songs = shelf::ask(
            self,
            &shelf,
            cx,
            move |reader| songs::of(reader, asked),
            move |conflicts, read, cx| match read {
                Ok(songs) => {
                    conflicts.songs = Some(Songs::new(at, name, songs));
                    cx.notify();
                }
                Err(error) => log::warn!("the songs of a name in conflict: {error}"),
            },
        );
    }

    fn hide_songs(&mut self, cx: &mut Context<Self>) {
        (self.songs, self._songs) = (None, Task::ready(()));
        cx.notify();
    }

    /// While songs are shown the mouse beside them picks nothing: it goes to the songs of another
    /// name by the button of that, or closes them.
    fn press_beside(&mut self, mouse: Point<Pixels>, cx: &mut Context<Self>) {
        let open = self.songs.as_ref().map(|songs| songs.at);
        let (counts, deal) = (self.counts.iter(), self.asking());
        let has_songs = |at: usize| deal.is_some_and(|deal| deal.artists[at].song_count > 0);
        match counts.map(|button| button.get()).position(|button| button.contains(&mouse)) {
            Some(at) if Some(at) != open && has_songs(at) => self.show_songs(at, cx),
            _ => self.hide_songs(cx),
        }
    }

    /// The songs of a name, over the window of the game.
    pub fn over(&self, window: &Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let songs = self.songs.as_ref()?;
        let button = self.counts.get(songs.at)?.get();
        let songs = songs.draw(button, &self.parts, window, cx);
        let press = |conflicts: &mut Self, event: &MouseDownEvent, _: &mut Window, cx: &mut Context<Self>| {
            conflicts.press_beside(event.position, cx);
        };
        let beside = div().id("conflict-songs-beside").absolute().inset_0().occlude();
        let beside = beside.on_mouse_down(MouseButton::Left, cx.listener(press));
        Some(beside.on_mouse_down(MouseButton::Right, cx.listener(press)).child(songs).into_any_element())
    }

    /// Takes the spelling on this card, or what it says of the name: the first that it is of one artist.
    fn pick(&mut self, side: usize, cx: &mut Context<Self>) {
        // Nothing is written over a profile that is only read.
        if self.parts.live(cx).is_none() {
            return;
        }
        // Songs asked for just now come too late.
        self._songs = Task::ready(());
        let Some(deal) = self.asking() else { return };
        let to = match (deal.conflict.kind, side) {
            (Kind::Separate, 0) => {
                conflicts::ignore(&deal.conflict, &self.parts, cx);
                return self.settle(side, cx);
            }
            (Kind::Separate, _) => None,
            (Kind::Same, _) => Some(deal.artists[side].id.to_string()),
        };
        let this = cx.weak_entity();
        conflicts::resolve(&deal.conflict, to, &self.parts, cx, move |is_done, _, cx| {
            let _ = this.update(cx, |this, cx| {
                if is_done {
                    return this.settle(side, cx);
                }
                this.phase = Phase::Asking;
                cx.notify();
            });
        });
        self.phase = Phase::Writing(side);
        cx.notify();
    }

    fn settle(&mut self, side: usize, cx: &mut Context<Self>) {
        self.settled += 1;
        self.phase = Phase::Over(side);
        self._next = cx.spawn(async move |conflicts, cx| {
            cx.background_executor().timer(OUTCOME).await;
            let _ = conflicts.update(cx, Self::next);
        });
        cx.notify();
    }

    /// The spellings are of artists of their own.
    fn differ(&mut self, cx: &mut Context<Self>) {
        if self.parts.live(cx).is_none() {
            return;
        }
        let Some(deal) = self.asking().filter(|deal| deal.conflict.kind == Kind::Same) else { return };
        conflicts::ignore(&deal.conflict, &self.parts, cx);
        self.settled += 1;
        self.go_on(cx);
    }

    fn leave_for_later(&mut self, cx: &mut Context<Self>) {
        let Some(conflict) = self.asked().cloned() else { return };
        self.later.push(conflict);
        self.go_on(cx);
    }

    fn go_on(&mut self, cx: &mut Context<Self>) {
        (self.phase, self._songs) = (Phase::Reading, Task::ready(()));
        self.next(cx);
        cx.notify();
    }

    /// Does what a key asks for. `false` leaves it to the control that has the keyboard.
    pub fn on_key(&mut self, key: &str, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let is_on_card = self.cards.iter().any(|card| card.is_focused(window));
        let is_on_control = !is_on_card && window.focused(cx).is_some_and(|focus| focus.tab_stop);
        if let Some(songs) = &self.songs {
            // The keys are of the songs, and pick nothing under them.
            match key {
                "tab" => return false,
                "enter" | "space" if is_on_control => return false,
                "escape" => self.hide_songs(cx),
                _ if songs.scroll(key) => cx.notify(),
                _ => {}
            }
            return true;
        }
        if is_on_control {
            return false;
        }
        let Some(deal) = self.asking() else { return false };
        let (sides, kind) = (sides(deal), deal.conflict.kind);
        let side = match key {
            "left" if sides == 2 => Some(0),
            "right" if sides == 2 => Some(1),
            _ => DIGITS.iter().take(sides).position(|digit| *digit == key),
        };
        match (side, key) {
            (Some(side), _) => self.pick(side, cx),
            (None, "down") if kind == Kind::Same => self.differ(cx),
            (None, "space") if !is_on_card => self.leave_for_later(cx),
            _ => return false,
        }
        true
    }

    fn head(&self, t: &Tokens, words: &Words, cx: &mut Context<Self>) -> Div {
        let close = Button::new("game-close").icon("close").tooltip(words.t("eloDuels.close"));
        let close = close.on_click(cx.listener(|_, _, _, cx| cx.emit(Leave::Close)));
        header("call_merge", words.t("artistConflicts.title"), None, window_buttons([close]), t)
    }

    /// Which conflict this is, and of how many.
    fn progress(&self, deal: &Deal, t: &Tokens) -> Div {
        let (at, all) = (deal.before + 1, deal.before + deal.left);
        let is_gone = matches!(self.phase, Phase::Over(_) | Phase::Reading);
        let share = (deal.before + usize::from(is_gone)) as f32 / all as f32;
        let line = div().h(tw(1.5)).w(css(200.0)).rounded_full().overflow_hidden().bg(t.surface_2);
        let line = line.child(div().h_full().w(relative(share)).rounded_full().bg(t.accent));
        let said = tabular(text(format!("{at} / {all}"), 11.5, 14.0, 400.0, t.ink_faint));
        div().mb(tw(5.0)).flex().items_center().justify_center().gap(tw(2.0)).child(line).child(said)
    }

    /// The cards to pick from: two face to face, or as many as there are spellings.
    fn choice(&self, deal: &Deal, t: &Tokens, words: &Words, window: &Window, cx: &mut Context<Self>) -> Div {
        let sides = match deal.conflict.kind {
            Kind::Same => {
                deal.artists.iter().map(|artist| Side { artists: std::slice::from_ref(artist), says: None }).collect()
            }
            Kind::Separate => {
                let (whole, parts) = deal.artists.split_at(1);
                vec![
                    Side { artists: whole, says: Some(words.t("artistConflicts.oneArtist")) },
                    Side { artists: parts, says: Some(words.count("common.artistWithCount", parts.len())) },
                ]
            }
        };
        let is_pair = sides.len() == 2;
        let mut first = 0;
        let cards = sides.iter().enumerate().map(|(at, side)| {
            let card = self.card(at, side, first, is_pair, t, window, cx);
            first += side.artists.len();
            card.into_any_element()
        });
        let mut cards: Vec<_> = cards.collect();
        if !is_pair {
            return div().flex().flex_wrap().justify_center().gap(tw(2.0)).children(cards);
        }
        let sign = if deal.conflict.kind == Kind::Same { "call_merge" } else { "call_split" };
        let sign = div()
            .flex_none()
            .self_center()
            .flex()
            .items_center()
            .justify_center()
            .size(tw(11.0))
            .rounded_full()
            .border(css(1.0))
            .border_color(t.line)
            .bg(t.surface_2)
            .text_color(t.ink_dim)
            .child(glyph(sign, 20.0, false));
        cards.insert(1, sign.into_any_element());
        div().flex().gap(tw(4.0)).children(cards)
    }

    /// The first of the artists on the card is number `first` of all.
    #[allow(clippy::too_many_arguments)]
    fn card(
        &self,
        at: usize,
        side: &Side,
        first: usize,
        is_pair: bool,
        t: &Tokens,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let picked = match self.phase {
            Phase::Writing(side) | Phase::Over(side) => Some(side),
            _ => None,
        };
        let is_asking = self.phase == Phase::Asking;
        let is_picked = picked == Some(at);
        let is_focused = is_asking && self.cards[at].is_focused(window) && window.last_input_was_keyboard();
        let key = match (is_pair, at) {
            (true, 0) => Some(Key::Icon("keyboard_arrow_left")),
            (true, _) => Some(Key::Icon("keyboard_arrow_right")),
            _ => DIGITS.get(at).map(|digit| Key::Named(digit)),
        };
        let under = match self.phase {
            Phase::Writing(_) if is_picked => vec![spinner("conflict-writing", t.ink_dim).into_any_element()],
            Phase::Over(_) if is_picked => {
                vec![div().text_color(t.success).child(glyph("check_circle", 22.0, true)).into_any_element()]
            }
            _ => {
                let says = side.says.clone().map(|says| {
                    let says = tabular(text(says, 11.5, 14.0, 500.0, t.ink_dim));
                    says.flex_none().rounded_full().bg(t.surface_2).px(tw(2.5)).py(tw(1.0)).into_any_element()
                });
                let pick = cx.global::<Words>().t("eloDuels.keyPick");
                let key = key.map(|key| hint(key, pick, t).into_any_element());
                key.into_iter().chain(says).collect()
            }
        };
        let names: Vec<_> = side
            .artists
            .iter()
            .enumerate()
            .map(|(at, artist)| {
                // The whole name is shown: a sign at its end may be all the difference.
                let name = text(artist.title.clone(), 15.0, 20.0, 600.0, t.ink);
                let name = name.w_full().whitespace_normal().text_center();
                div().w_full().flex().flex_col().items_center().gap(tw(1.5)).child(name).child(self.count(
                    first + at,
                    artist,
                    t,
                    cx,
                ))
            })
            .collect();
        let id = SharedString::from(format!("conflict-{at}"));
        let hover = t.glass_hover;
        div()
            .id(id.clone())
            .debug_selector(move || id.to_string())
            .relative()
            .map(|d| if is_pair { d.flex_1().min_w_0() } else { d.flex_none().w(css(NARROW)) })
            .flex()
            .flex_col()
            .items_center()
            .rounded(css(CORNER))
            .p(tw(4.0))
            .when(is_asking, |d| {
                d.track_focus(&self.cards[at])
                    .cursor_pointer()
                    .hover(move |s| s.bg(hover))
                    .on_click(cx.listener(move |conflicts, _, _, cx| conflicts.pick(at, cx)))
            })
            .when(is_picked, |d| d.bg(t.accent_soft))
            .when(picked.is_some() && !is_picked, |d| d.opacity(0.45))
            .child(self.pictures(side.artists, t))
            .child(div().mt(tw(4.0)).w_full().flex_1().flex().flex_col().justify_center().gap(tw(3.0)).children(names))
            .child(div().mt(tw(3.0)).h(tw(7.0)).flex().items_center().gap(tw(2.0)).children(under))
            .when(is_focused || is_picked, |d| d.child(ring(CORNER, t)))
    }

    /// How many songs are under this name: a button that shows them, unless there are none.
    fn count(&self, at: usize, artist: &Thing, t: &Tokens, cx: &mut Context<Self>) -> AnyElement {
        let count = cx.global::<Words>().count("common.songWithCount", artist.song_count);
        if artist.song_count == 0 {
            let none = tabular(text(count, 12.0, 16.0, 400.0, t.ink_faint));
            return div().h(tw(7.0)).flex().items_center().child(none).into_any_element();
        }
        let button = Button::new(("conflict-songs", at))
            .label(count)
            .icon("queue_music")
            .size(Size::Small)
            .variant(Variant::Choice)
            .active(self.songs.as_ref().is_some_and(|songs| songs.at == at))
            .disabled(self.phase != Phase::Asking)
            .on_click(cx.listener(move |conflicts, _, _, cx| {
                // The card under it is not picked.
                cx.stop_propagation();
                conflicts.show_songs(at, cx);
            }));
        let place = self.counts[at].clone();
        let place = canvas(move |bounds, _, _| place.set(bounds), |_, _, _, _| ()).absolute().inset_0();
        div().relative().child(button).child(place).into_any_element()
    }

    /// The artist's picture, or those of the first of several, one over another.
    fn pictures(&self, artists: &[Thing], t: &Tokens) -> Div {
        let size = if artists.len() == 1 { PICTURE } else { SMALL };
        let picture = |(at, artist): (usize, &Thing)| {
            let covers = &self.parts.covers;
            // It is round with the box it fills.
            let round = css(1000.0);
            let picture = covers.online_picture(artist.online.as_ref(), artist.cover.as_deref(), artist.stock, round);
            let place = div().flex_none().size(css(size)).rounded_full().bg(t.surface_1);
            let place = place.when(artists.len() > 1, |place| place.p(css(3.0)));
            place.when(at > 0, |place| place.ml(css(-28.0))).child(picture.size_full())
        };
        let pictures = artists.iter().take(PICTURES).enumerate().map(picture);
        div().flex_none().flex().items_center().justify_center().h(css(PICTURE)).children(pictures)
    }

    /// The ways on without a pick, with the keys of all of them.
    fn ways_on(&self, kind: Kind, t: &Tokens, words: &Words, cx: &mut Context<Self>) -> Div {
        let is_asking = self.phase == Phase::Asking;
        let differ = (kind == Kind::Same).then(|| {
            Button::new("conflict-differ")
                .label(words.t("artistConflicts.different"))
                .icon("call_split")
                .tooltip(words.t("artistConflicts.differentHint"))
                .variant(Variant::Outline)
                .disabled(!is_asking)
                .on_click(cx.listener(|conflicts, _, _, cx| conflicts.differ(cx)))
        });
        let later = Button::new("conflict-later")
            .label(words.t("artistConflicts.later"))
            .icon("schedule")
            .tooltip(words.t("artistConflicts.laterHint"))
            .variant(Variant::Outline)
            .disabled(!is_asking)
            .on_click(cx.listener(|conflicts, _, _, cx| conflicts.leave_for_later(cx)));
        let keys = [
            (kind == Kind::Same).then_some((Key::Icon("keyboard_arrow_down"), "artistConflicts.different")),
            Some((Key::Named("Space"), "artistConflicts.later")),
            Some((Key::Named("Esc"), "eloDuels.close")),
        ];
        let keys = keys.into_iter().flatten().map(|(key, does)| hint(key, words.t(does), t));
        let warning = text(words.t("artistConflicts.warning"), 12.0, 16.0, 400.0, t.ink_faint);
        div()
            .mt(tw(5.0))
            .flex()
            .flex_col()
            .items_center()
            .gap(tw(4.0))
            .child(div().flex().flex_wrap().justify_center().gap(tw(2.0)).children(differ).child(later))
            .child(div().flex().flex_wrap().items_center().justify_center().gap(tw(4.0)).children(keys))
            .child(warning.whitespace_normal().text_center())
    }

    /// What there is to say when there are no more.
    fn done(&self, words: &Words, cx: &mut Context<Self>) -> Div {
        let said = match (self.later.is_empty(), self.settled) {
            (false, _) => "artistConflicts.left",
            (true, 0) => "artistConflicts.none",
            (true, _) => "artistConflicts.done",
        };
        let close = Button::new("conflicts-close").label(words.t("eloDuels.close")).variant(Variant::Primary);
        let close = close.on_click(cx.listener(|_, _, _, cx| cx.emit(Leave::Close)));
        let empty = EmptyState::new("check_circle", words.t(said)).action(close);
        div().debug_selector(|| "conflicts-done".into()).child(empty)
    }

    fn body(&self, t: &Tokens, words: &Words, window: &Window, cx: &mut Context<Self>) -> Div {
        // Nothing yet of the first one: it is read at once.
        let Some(deal) = &self.deal else { return div().h(css(PICTURE)) };
        let title = match deal.conflict.kind {
            Kind::Same => "artistConflicts.sameTitle",
            Kind::Separate => "artistConflicts.separateTitle",
        };
        div()
            .flex()
            .flex_col()
            .child(text(words.t(title), 20.0, 26.0, 600.0, t.ink).mb(tw(2.0)).text_center())
            .child(self.progress(deal, t))
            .child(self.choice(deal, t, words, window, cx))
            .child(self.ways_on(deal.conflict.kind, t, words, cx))
    }
}

/// How many cards there are to pick from.
fn sides(deal: &Deal) -> usize {
    match deal.conflict.kind {
        Kind::Same => deal.artists.len(),
        Kind::Separate => 2,
    }
}

/// What a card shows.
struct Side<'a> {
    artists: &'a [Thing],
    /// What picking it says of the name.
    says: Option<SharedString>,
}

impl Render for Conflicts {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (t, words) = (cx.global::<Tokens>().clone(), cx.global::<Words>().clone());
        let dialog = div().flex().flex_col().min_h_0().child(self.head(&t, &words, cx));
        if self.phase == Phase::Done {
            return dialog.child(self.done(&words, cx));
        }
        // The scrollbar takes its width of what does not fit.
        let is_long = self.scroll.max_offset().y >= scrollbar::LEAST;
        let body = div()
            .id("game-content")
            .min_h_0()
            .pl(tw(8.0))
            .pr(tw(8.0) + if is_long { css(scrollbar::WIDTH) } else { px(0.0) })
            .pb(tw(7.0))
            .pt(tw(6.0))
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .child(self.body(&t, &words, window, cx));
        let body = div().relative().flex().flex_col().min_h_0().child(body).child(bar("game-scroll", &self.scroll, cx));
        dialog.child(body)
    }
}
