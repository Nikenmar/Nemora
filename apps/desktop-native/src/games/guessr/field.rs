//! Where a guess is written (`SongGuessr/SongGuessrGuessInput.tsx`): the songs it may mean hang from
//! it over everything else of the game.

use std::cell::Cell;
use std::ops::Range;
use std::rc::Rc;
use std::time::Duration;

use gpui_kit::base::input::{Input, InputEditorStyle, InputEvent, InputState, MoveDown, MoveUp};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use nemora_i18n::{Options, Value};

use crate::covers::Stock;
use crate::css::{css, tw};
use crate::guessr::{self, Track};
use crate::layers::{Tip, shadow_float};
use crate::parts::Parts;
use crate::primitives::focus::{focus, outline};
use crate::primitives::link::cut;
use crate::primitives::{glyph, icon, tabular, text, text_field, windowed};
use crate::shelf;
use crate::theme::Tokens;
use crate::words::Words;

/// How long nothing is written before it is looked for.
const PAUSE: Duration = Duration::from_millis(120);
const ROW: f32 = 52.0;
/// Around the songs, their edge included.
const FRAME: f32 = 6.0;
/// Between what is written and the songs.
const GAP: f32 = 8.0;
/// Between the songs and the edge of the window.
const MARGIN: f32 = 12.0;
/// With less room than this under it the songs stand over the field, where there is more.
const LEAST: f32 = 180.0;
/// More songs are read when one this near to the last is shown.
const AHEAD: usize = 8;

/// The song guessed.
pub struct Guessed(pub Track);

pub struct GuessField {
    parts: Parts,
    input: Entity<InputState>,
    /// What `found` was found by.
    asked: String,
    found: Vec<Track>,
    /// How many there are, read or not.
    count: usize,
    /// Nothing in the library is like what is written.
    is_vain: bool,
    /// The song picked from those found.
    chosen: Option<Track>,
    /// The song under the mouse or the keys.
    active: Option<usize>,
    is_searching: bool,
    is_reading_on: bool,
    /// Where the field was drawn last.
    place: Rc<Cell<Bounds<Pixels>>>,
    scroll: ScrollHandle,
    _search: Task<()>,
    _more: Task<()>,
}

impl EventEmitter<Guessed> for GuessField {}

impl GuessField {
    pub fn new(parts: Parts, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let placeholder = cx.global::<Words>().t("songGuessr.guessPlaceholder");
        let input = cx.new(|cx| InputState::new(window, cx).placeholder(placeholder));
        cx.subscribe_in(&input, window, |field, _, event, window, cx| match event {
            InputEvent::Change => field.changed(cx),
            InputEvent::PressEnter { .. } => field.enter(window, cx),
            InputEvent::Focus | InputEvent::Blur => cx.notify(),
        })
        .detach();
        Self {
            parts,
            input,
            asked: String::new(),
            found: Vec::new(),
            count: 0,
            is_vain: false,
            chosen: None,
            active: None,
            is_searching: false,
            is_reading_on: false,
            place: Rc::default(),
            scroll: ScrollHandle::new(),
            _search: Task::ready(()),
            _more: Task::ready(()),
        }
    }

    pub fn focus(&self, window: &mut Window, cx: &mut App) {
        self.input.update(cx, |input, cx| input.focus(window, cx));
    }

    pub fn is_focused(&self, window: &Window, cx: &App) -> bool {
        self.input.focus_handle(cx).is_focused(window)
    }

    /// The songs shown, and how many there are.
    pub fn found(&self) -> (&[Track], usize) {
        (&self.found, self.count)
    }

    /// The song picked, to be guessed or not.
    pub fn chosen(&self) -> Option<&Track> {
        self.chosen.as_ref()
    }

    /// Nothing is written any longer.
    pub fn clear(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.input.update(cx, |input, cx| input.set_value("", window, cx));
        self.chosen = None;
        self.forget(cx);
    }

    /// Takes the songs found away. `false` when there are none.
    pub fn forget(&mut self, cx: &mut Context<Self>) -> bool {
        let was_shown = self.is_open();
        self.asked.clear();
        self.found.clear();
        (self.count, self.active, self.is_vain) = (0, None, false);
        (self.is_searching, self.is_reading_on) = (false, false);
        (self._search, self._more) = (Task::ready(()), Task::ready(()));
        cx.notify();
        was_shown
    }

    fn is_open(&self) -> bool {
        self.chosen.is_none() && (self.is_vain || !self.found.is_empty())
    }

    fn changed(&mut self, cx: &mut Context<Self>) {
        let written = self.input.read(cx).value();
        // Enter may reach the field once more as a character, which changes nothing in it.
        if self.chosen.as_ref().is_some_and(|track| track.song.label() == *written) {
            return;
        }
        let words = written.trim().to_owned();
        self.chosen = None;
        cx.notify();
        if words.is_empty() {
            self.forget(cx);
            return;
        }
        self._search = cx.spawn(async move |field, cx| {
            cx.background_executor().timer(PAUSE).await;
            let _ = field.update(cx, |field, cx| field.search(words, cx));
        });
    }

    fn search(&mut self, words: String, cx: &mut Context<Self>) {
        self.is_searching = true;
        cx.notify();
        let (shelf, asked) = (self.parts.shelf.clone(), words.clone());
        let work = move |reader: &shelf::Reader| guessr::find(reader, &asked, 0);
        self._search = shelf::ask(self, &shelf, cx, work, move |field, found, cx| {
            let (found, count) = found.unwrap_or_else(|error| {
                log::warn!("a search for a guess: {error}");
                Default::default()
            });
            field.forget(cx);
            (field.is_vain, field.active) = (found.is_empty(), (!found.is_empty()).then_some(0));
            (field.asked, field.found, field.count) = (words, found, count);
            field.scroll.set_offset(Point::default());
        });
    }

    /// Reads the songs after those found so far.
    fn read_on(&mut self, cx: &mut Context<Self>) {
        let from = self.found.len();
        if self.is_reading_on || from >= self.count {
            return;
        }
        self.is_reading_on = true;
        cx.notify();
        let (shelf, asked) = (self.parts.shelf.clone(), self.asked.clone());
        let work = move |reader: &shelf::Reader| guessr::find(reader, &asked, from);
        self._more = shelf::ask(self, &shelf, cx, work, |field, found, cx| {
            field.is_reading_on = false;
            cx.notify();
            match found {
                Ok((found, _)) if !found.is_empty() => field.found.extend(found),
                // The library has become smaller meanwhile, or cannot be read.
                _ => field.count = field.found.len(),
            }
        });
    }

    fn choose(&mut self, at: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(track) = self.found.get(at).cloned() else { return };
        self.input.update(cx, |input, cx| {
            input.set_value(track.song.label(), window, cx);
            input.focus(window, cx);
        });
        self.forget(cx);
        self.chosen = Some(track);
    }

    /// Guesses the song picked.
    pub fn submit(&mut self, cx: &mut Context<Self>) {
        if let Some(track) = self.chosen.clone() {
            cx.emit(Guessed(track));
        }
    }

    fn enter(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match self.active {
            Some(at) => self.choose(at, window, cx),
            None => self.submit(cx),
        }
    }

    /// To the next song or the one before, round the end. `false` when there are none.
    fn step(&mut self, is_down: bool, cx: &mut Context<Self>) -> bool {
        let count = self.found.len();
        if count == 0 {
            return false;
        }
        let at = match (self.active, is_down) {
            (None, true) => 0,
            (Some(at), true) => (at + 1) % count,
            (None | Some(0), false) => count - 1,
            (Some(at), false) => at - 1,
        };
        self.active = Some(at);
        let (top, height, from) = (css(ROW) * at, self.scroll.bounds().size.height, -self.scroll.offset().y);
        let to = if top < from { top } else { from.max(top + css(ROW) - height) };
        self.scroll.set_offset(point(px(0.0), -to));
        if at + AHEAD >= count {
            self.read_on(cx);
        }
        cx.notify();
        true
    }

    /// The songs found, for the window of the game to draw over the rest of it.
    pub fn list(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let field = self.place.get();
        if !self.is_open() || field.is_empty() {
            return None;
        }
        let t = cx.global::<Tokens>().clone();
        let (around, spare) = (css(FRAME) * 2.0, css(GAP + MARGIN));
        let below = window.viewport_size().height - field.bottom() - spare;
        let above = field.top() - spare;
        let is_below = below >= css(LEAST) || below >= above;
        let room = if is_below { below } else { above }.max(css(ROW));
        let whole = if self.is_vain { css(ROW) } else { css(ROW) * self.found.len() + around };
        let height = whole.min(room);
        let top = if is_below { field.bottom() + css(GAP) } else { field.top() - css(GAP) - height };
        let content = if self.is_vain {
            let words = cx.global::<Words>().t("songGuessr.noCandidates");
            let words = text(words, 12.0, 16.0, 400.0, t.ink_dim).whitespace_normal();
            div().flex().items_center().size_full().px(tw(3.0)).child(words).into_any_element()
        } else {
            let field = cx.entity();
            let rows = windowed::rows("guess-rows", self.found.len(), css(ROW), move |range, _, cx| {
                field.update(cx, |field, cx| field.rows(range, cx))
            });
            div()
                .id("guess-list")
                .size_full()
                .overflow_y_scroll()
                .track_scroll(&self.scroll)
                .child(rows)
                .into_any_element()
        };
        Some(
            div()
                .debug_selector(|| "guess-found".into())
                .absolute()
                .left(field.left())
                .top(top)
                .w(field.size.width)
                .h(height)
                .occlude()
                .overflow_hidden()
                .rounded(css(10.0))
                .border(css(1.0))
                .border_color(t.glass_border)
                .bg(t.glass)
                .backdrop_blur(css(26.0))
                .backdrop_saturate(1.7)
                .py(css(FRAME - 1.0))
                .text_color(t.ink)
                .shadow(vec![shadow_float(&t)])
                .child(content)
                .into_any_element(),
        )
    }

    fn rows(&self, range: Range<usize>, cx: &mut Context<Self>) -> Vec<AnyElement> {
        if range.end + AHEAD >= self.found.len() && self.found.len() < self.count && !self.is_reading_on {
            let field = cx.entity();
            cx.defer(move |cx| field.update(cx, |field, cx| field.read_on(cx)));
        }
        let t = cx.global::<Tokens>().clone();
        let (from, songs) = (range.start, self.found.get(range).unwrap_or_default());
        songs.iter().enumerate().map(|(at, track)| self.row(from + at, track, &t, cx)).collect()
    }

    fn row(&self, at: usize, track: &Track, t: &Tokens, cx: &mut Context<Self>) -> AnyElement {
        let cover = self.parts.covers.picture(track.cover.as_deref(), Stock::Song, css(6.0));
        let title = cut(text(track.song.title.clone(), 13.5, 18.0, 400.0, t.ink));
        let artists = track.artists().map(|artists| cut(text(artists, 12.0, 16.0, 400.0, t.ink_dim)));
        let row = div()
            .id(at)
            .debug_selector(|| format!("guess-{at}"))
            .size_full()
            .flex()
            .items_center()
            .gap(tw(3.0))
            .px(tw(2.5))
            .rounded(css(8.0))
            .cursor_pointer()
            .when(self.active == Some(at), |row| row.bg(t.glass_hover))
            .on_mouse_move(cx.listener(move |field, _, _, cx| {
                if field.active.replace(at) != Some(at) {
                    cx.notify();
                }
            }))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |field, _, window, cx| {
                    window.prevent_default();
                    cx.stop_propagation();
                    field.choose(at, window, cx);
                }),
            )
            .child(div().flex_none().size(tw(9.0)).child(cover))
            .child(div().min_w_0().flex().flex_col().child(title).children(artists));
        div().w_full().h(css(ROW)).px(css(5.0)).child(row).into_any_element()
    }
}

impl Render for GuessField {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (t, words) = (cx.global::<Tokens>().clone(), cx.global::<Words>().clone());
        let is_lit = self.chosen.is_some() || self.is_focused(window, cx);
        let is_empty = self.input.read(cx).value().is_empty();
        self.input.update(cx, |input, _| {
            let muted_foreground = t.ink_faint.into();
            input.set_editor_style(InputEditorStyle { muted_foreground, ..text_field::colors(&t) });
        });
        let sign = match self.chosen {
            Some(_) => icon("task_alt", 20.0, true, t.echo),
            None => icon("search", 20.0, false, t.ink_faint),
        };
        let count = (self.is_open() && !self.is_vain).then(|| {
            let number = |count: usize| Value::Number(count as f64);
            let counts = Options::new().with("shown", number(self.found.len())).with("total", number(self.count));
            let said = words.with("songGuessr.searchCount", &counts);
            tabular(text(said, 12.0, 16.0, 400.0, t.ink_faint)).flex_none()
        });
        let is_busy = self.is_searching || self.is_reading_on;
        let kept = self.place.clone();
        // The songs are placed by where the field was drawn last: once more when it has moved.
        let place = canvas(
            move |bounds, window, _| {
                if kept.replace(bounds) != bounds {
                    window.on_next_frame(|window, _| window.refresh());
                }
            },
            |_, _, _, _| (),
        );
        let clear = (!is_empty).then(|| self.clear_button(&t, &words, window, cx));
        div()
            .id("guess")
            .debug_selector(|| "guess".into())
            .relative()
            .flex_none()
            .flex()
            .items_center()
            .gap(tw(2.0))
            .h(tw(11.0))
            .rounded_full()
            .border(css(1.0))
            .border_color(if is_lit { t.echo } else { t.line })
            .bg(t.surface_2)
            .pl(css(14.0))
            .pr(tw(1.5))
            .cursor(CursorStyle::IBeam)
            .capture_action(cx.listener(|field, _: &MoveDown, _, cx| {
                if field.step(true, cx) {
                    cx.stop_propagation();
                }
            }))
            .capture_action(cx.listener(|field, _: &MoveUp, _, cx| {
                if field.step(false, cx) {
                    cx.stop_propagation();
                }
            }))
            .on_click(cx.listener(|field, _, window, cx| {
                if !field.is_focused(window, cx) {
                    field.focus(window, cx);
                }
            }))
            .child(place.absolute().inset(css(-1.0)))
            .child(sign)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_size(css(13.5))
                    .line_height(px(16.0))
                    .text_color(t.ink)
                    .child(Input::new(&self.input)),
            )
            .children(count)
            .when(is_busy, |d| d.child(icon("progress_activity", 16.0, false, t.ink_faint)))
            .children(clear)
    }
}

impl GuessField {
    fn clear_button(&self, t: &Tokens, words: &Words, window: &mut Window, cx: &mut Context<Self>) -> Stateful<Div> {
        let focus = focus(&"guess-clear".into(), window, cx);
        let (fill, ink) = (Hsla::from(t.line).opacity(0.7), t.ink);
        div()
            .id("guess-clear")
            .debug_selector(|| "guess-clear".into())
            .relative()
            .flex_none()
            .size(tw(8.0))
            .flex()
            .items_center()
            .justify_center()
            .rounded_full()
            .cursor_pointer()
            .text_color(t.ink_dim)
            .hover(move |s| s.bg(fill).text_color(ink))
            .track_focus(&focus.handle)
            .on_click(cx.listener(|field, _, window, cx| {
                cx.stop_propagation();
                field.clear(window, cx);
                field.focus(window, cx);
            }))
            .child(glyph("close", 16.0, false))
            .child(Tip::new("guess-clear", words.t("songGuessr.clearGuess")).focused(focus.visible))
            .children(focus.visible.then(|| outline(2.0, None, 0.0, window, cx)))
    }
}
