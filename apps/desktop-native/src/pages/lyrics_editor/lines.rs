//! `EditingLyricsLine.tsx`: the lines of the editor one under another, the one being timed or sung in
//! the middle, with the fields of those that are written by hand.

use std::collections::HashMap;

use gpui_kit::base::input::{InputEvent, InputState};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use nemora_app::json::number_to_string;
use nemora_i18n::{Options, Value};

use super::draft::{Draft, Line, Text, Word};
use crate::css::{css, tw};
use crate::data::LyricsTiming;
use crate::layers::shadow_float;
use crate::motion::Scrolling;
use crate::parts::Parts;
use crate::primitives::scrollbar::{self, scrollbar};
use crate::primitives::{Button, TextField, text};
use crate::shell::Size;
use crate::theme::Tokens;
use crate::words::Words;

/// The size of a line's words, in CSS pixels, and how much smaller they are while it is at rest.
const WORDS: f32 = 48.0;
const REST: f32 = 0.75;

/// The fields a line is written in.
struct Fields {
    text: Entity<InputState>,
    start: Entity<InputState>,
    end: Entity<InputState>,
    /// The line as it was.
    before: Line,
}

impl Fields {
    fn all(&self) -> [&Entity<InputState>; 3] {
        [&self.text, &self.start, &self.end]
    }

    /// The line as it is written now. A time that is no number stays as it was.
    fn line(&self, cx: &App) -> Line {
        let time = |field: &Entity<InputState>, before: Option<f64>| {
            let value = field.read(cx).value().trim().replace(',', ".");
            let written = value.parse::<f64>().ok().filter(|seconds| seconds.is_finite() && *seconds >= 0.0);
            // A field nobody touched shows 0 for a line without a time.
            if value == number(before) { before } else { written.or(before) }
        };
        Line {
            id: self.before.id,
            text: self.before.text.written(&self.text.read(cx).value()),
            start: time(&self.start, self.before.start),
            end: time(&self.end, self.before.end),
        }
    }
}

fn number(seconds: Option<f64>) -> String {
    number_to_string(seconds.unwrap_or(0.0))
}

pub struct Lines {
    parts: Parts,
    draft: Draft,
    /// The lines written by hand now, by their own numbers.
    fields: HashMap<u64, Fields>,
    /// The lines follow the song by the times written so far; otherwise they are timed.
    is_playing: bool,
    /// The line sung now, and the word of it, while they follow the song.
    sung: (Option<usize>, Option<usize>),
    /// How long the song is, in seconds.
    length: f64,
    /// The line in the middle.
    centered: Option<u64>,
    scroll: ScrollHandle,
    /// The way to the line in the middle.
    scrolling: Scrolling,
    /// The page's own focus, where its keys are heard.
    focus: FocusHandle,
}

impl Lines {
    pub fn new(parts: &Parts, focus: FocusHandle, cx: &mut Context<Self>) -> Self {
        // The page draws them only when they change, so they follow the theme and the words themselves.
        cx.observe_global::<Tokens>(|_, cx| cx.notify()).detach();
        cx.observe_global::<Words>(|_, cx| cx.notify()).detach();
        Self {
            parts: parts.clone(),
            draft: Draft::of(None),
            fields: HashMap::new(),
            is_playing: false,
            sung: (None, None),
            length: 0.0,
            centered: None,
            scroll: ScrollHandle::new(),
            scrolling: Scrolling::default(),
            focus,
        }
    }

    pub fn draft(&self) -> &Draft {
        &self.draft
    }

    pub fn set_draft(&mut self, draft: Draft, cx: &mut Context<Self>) {
        self.draft = draft;
        self.fields.clear();
        (self.sung, self.centered) = ((None, None), None);
        cx.notify();
    }

    pub fn set_length(&mut self, seconds: f64, cx: &mut Context<Self>) {
        self.length = seconds;
        cx.notify();
    }

    pub fn is_playing(&self) -> bool {
        self.is_playing
    }

    pub fn toggle_playing(&mut self, cx: &mut Context<Self>) {
        self.is_playing = !self.is_playing;
        (self.sung, self.centered) = ((None, None), None);
        self.center(cx);
        cx.notify();
    }

    /// Writes the time `now` and goes on, or goes back.
    pub fn step(&mut self, now: f64, is_back: bool, cx: &mut Context<Self>) {
        if is_back {
            self.draft.step_back();
        } else {
            self.draft.step(now);
        }
        self.center(cx);
        cx.notify();
    }

    /// Shows the place in the song while the lines follow it.
    pub fn follow(&mut self, position: f64, cx: &mut Context<Self>) {
        if !self.is_playing {
            return;
        }
        let line = self.draft.sung(position);
        let word = line.and_then(|line| match &self.draft.lines()[line].text {
            Text::Words(words) => words.iter().rposition(|word| {
                let end = word.end.unwrap_or(f64::INFINITY);
                word.start.is_some_and(|start| crate::lyrics::is_sung(start, end, position))
            }),
            Text::Plain(_) => None,
        });
        if std::mem::replace(&mut self.sung, (line, word)) != (line, word) {
            self.center(cx);
            cx.notify();
        }
    }

    /// The line and the word that stand out.
    fn lit(&self) -> (Option<usize>, Option<usize>) {
        match self.is_playing {
            true => self.sung,
            false => (self.draft.active().map(|at| at.line), self.draft.active().and_then(|at| at.word)),
        }
    }

    /// Brings the line that stands out into the middle, once, smoothly as 3.0.5's `scrollIntoView`:
    /// the user may then look at the others.
    fn center(&mut self, cx: &App) {
        let Some(at) = self.lit().0 else { return self.centered = None };
        let id = self.draft.lines()[at].id;
        if self.centered.replace(id) == Some(id) {
            return;
        }
        if let Some(line) = self.scroll.bounds_for_item(at) {
            let offset = self.scroll.bounds().center().y - line.center().y;
            self.scrolling.to(&self.scroll, offset.min(px(0.0)), cx);
        }
    }

    fn edit(&mut self, id: u64, window: &mut Window, cx: &mut Context<Self>) {
        let Some(line) = self.draft.place(id).map(|at| self.draft.lines()[at].clone()) else { return };
        let words = cx.global::<Words>().clone();
        let mut field = |key: &str, value: String| {
            let placeholder = words.t(&format!("lyricsEditingPage.{key}"));
            let field = cx.new(|cx| InputState::new(window, cx).placeholder(placeholder).default_value(value));
            cx.subscribe_in(&field, window, move |lines: &mut Self, _, event: &InputEvent, window, cx| {
                if let InputEvent::PressEnter { .. } = event {
                    lines.finish(id, window, cx);
                }
            })
            .detach();
            field
        };
        let fields = Fields {
            text: field("lyricsText", line.text.joined().to_string()),
            start: field("startInSeconds", number(line.start)),
            end: field("endInSeconds", number(line.end)),
            before: line,
        };
        fields.text.update(cx, |text, cx| text.focus(window, cx));
        self.fields.insert(id, fields);
        cx.notify();
    }

    /// Takes what was written into the line.
    fn finish(&mut self, id: u64, window: &mut Window, cx: &mut Context<Self>) {
        let Some(fields) = self.fields.remove(&id) else { return };
        let LyricsTiming { moves_neighbours, .. } = self.parts.deck.read(cx).bar().lyrics_timing;
        self.draft.write(fields.line(cx), moves_neighbours);
        window.focus(&self.focus, cx);
        cx.notify();
    }

    fn reset(&mut self, id: u64, window: &mut Window, cx: &mut Context<Self>) {
        let Some(fields) = self.fields.get(&id) else { return };
        let Line { text, start, end, .. } = &fields.before;
        for (field, value) in fields.all().into_iter().zip([text.joined().to_string(), number(*start), number(*end)]) {
            field.update(cx, |field, cx| field.set_value(value, window, cx));
        }
    }

    /// Changes which lines there are.
    fn arrange(&mut self, window: &mut Window, cx: &mut Context<Self>, change: impl FnOnce(&mut Draft)) {
        change(&mut self.draft);
        window.focus(&self.focus, cx);
        cx.notify();
    }

    fn pressed(&mut self, id: u64, event: &ClickEvent, window: &mut Window, cx: &mut Context<Self>) {
        if event.click_count() != 2 || self.fields.contains_key(&id) {
            return;
        }
        window.focus(&self.focus, cx);
        let start = self.draft.place(id).and_then(|at| self.draft.lines()[at].start);
        if self.is_playing {
            return self.parts.deck.update(cx, |deck, cx| deck.seek(start.unwrap_or(0.0), cx));
        }
        // It is where the mouse is, so it stays there.
        self.draft.choose(id);
        self.centered = Some(id);
        cx.notify();
    }

    /// The words of a line nobody writes in.
    fn words(&self, line: &Line, is_lit: bool, lit_word: Option<usize>, room: Pixels, t: &Tokens) -> Div {
        let scale = if is_lit { 1.0 } else { REST };
        // At rest they are drawn smaller in the room of their full size.
        let around = css(WORDS * (1.0 - scale) / 2.0);
        let ink = if is_lit { t.echo } else { t.ink };
        let shown = match &line.text {
            Text::Plain(words) => text(words.clone(), WORDS * scale, WORDS * scale, 500.0, ink)
                .whitespace_normal()
                .text_center()
                .max_w(room * scale),
            Text::Words(words) => {
                let word = |(at, word): (usize, &Word)| {
                    div()
                        .mr(tw(3.0) * scale)
                        .flex()
                        .flex_col()
                        .when(lit_word != Some(at), |d| d.opacity(0.5).hover(|s| s.opacity(1.0)))
                        .child(text(number(word.start), 12.0 * scale, 16.0 * scale, 500.0, ink))
                        .child(text(word.text.clone(), WORDS * scale, WORDS * scale, 500.0, ink))
                };
                let words = words.iter().enumerate().map(word);
                div().max_w(room * scale).flex().flex_wrap().items_center().justify_center().children(words)
            }
        };
        shown.my(around).when(!is_lit, |d| d.opacity(0.5))
    }

    /// The fields a line is written in, and its times' between the words of "From … to …".
    fn written(&self, id: u64, fields: &Fields, cx: &App) -> Div {
        let (t, words) = (cx.global::<Tokens>(), cx.global::<Words>());
        let name = |name: &'static str| ElementId::from((name, id as usize));
        // The translation says where the fields stand.
        let [start, end] = ['\u{1}', '\u{2}'];
        let places = Options::new().text("start", start.to_string()).text("end", end.to_string());
        let says = words.with("lyricsEditingPage.fromTo", &places);
        let mut times = Vec::new();
        for piece in says.split_inclusive([start, end]) {
            let field = match piece.chars().last() {
                Some(last) if last == start => Some(("line-start", &fields.start)),
                Some(last) if last == end => Some(("line-end", &fields.end)),
                _ => None,
            };
            let said = piece.trim_end_matches([start, end]);
            times.push(text(said.trim().to_owned(), 16.0, 24.0, 400.0, t.ink));
            times.extend(
                field.map(|(id, field)| {
                    div().w(relative(0.2)).mx(tw(2.0)).child(TextField::new(name(id), field).inset())
                }),
            );
        }
        div()
            .w_full()
            .flex()
            .flex_col()
            .items_center()
            .child(div().w(relative(0.9)).my(tw(2.0)).child(TextField::new(name("line-text"), &fields.text).inset()))
            .child(div().w_full().my(tw(1.0)).flex().items_center().justify_center().children(times))
    }

    fn times(&self, line: &Line, cx: &App) -> SharedString {
        // What has begun and does not end lasts to the end of the song.
        let end = line.end.or(line.start.map(|_| self.length)).filter(|end| *end > 0.0);
        let time = |seconds: Option<f64>| match seconds {
            Some(seconds) if seconds > 0.0 => Value::Number((seconds * 100.0).round() / 100.0),
            _ => Value::Text("0.00".to_owned()),
        };
        let times = Options::new().with("start", time(line.start)).with("end", time(end));
        cx.global::<Words>().with("lyricsEditingPage.fromTo", &times)
    }

    fn buttons(&self, id: u64, is_lit: bool, is_written: bool, cx: &mut Context<Self>) -> Div {
        let words = cx.global::<Words>().clone();
        let name = |name: &'static str| ElementId::from((name, id as usize));
        let button = |id: &'static str, icon: &'static str, key: &str| {
            Button::new(name(id)).icon(icon).label(words.t(key)).label_size(12.0)
        };
        let mut buttons = Vec::new();
        if is_written {
            let reset = cx.listener(move |lines, _, window, cx| lines.reset(id, window, cx));
            buttons.push(button("line-reset", "restart_alt", "settingsPage.reset").on_click(reset));
            let delete = cx.listener(move |lines, _, window, cx| {
                lines.fields.remove(&id);
                lines.arrange(window, cx, |draft| draft.remove(id));
            });
            buttons.push(button("line-delete", "delete", "lyricsEditingPage.deleteLine").on_click(delete));
            let mut add = |name, icon, key, is_below| {
                let add = cx.listener(move |lines, _, window, cx| {
                    lines.arrange(window, cx, |draft| draft.add(id, is_below));
                });
                buttons.push(button(name, icon, key).on_click(add));
            };
            add("line-above", "step_out", "lyricsEditingPage.addLineAbove", false);
            add("line-below", "step_into", "lyricsEditingPage.addLineBelow", true);
        }
        if is_lit {
            let add = cx.listener(move |lines, _, window, cx| {
                lines.arrange(window, cx, |draft| draft.add_instrumental(id));
            });
            let key = "lyricsEditingPage.addInstrumentalLineBelow";
            buttons.push(button("line-instrumental", "music_note", key).on_click(add));
        }
        buttons.push(if is_written {
            let finish = cx.listener(move |lines, _, window, cx| lines.finish(id, window, cx));
            button("line-done", "done", "lyricsEditingPage.finishEditing").on_click(finish)
        } else {
            let edit = cx.listener(move |lines, _, window, cx| lines.edit(id, window, cx));
            button("line-edit", "edit", "lyricsEditingPage.editLine").on_click(edit)
        });
        let buttons = buttons.into_iter().map(|button| div().my(tw(2.0)).opacity(0.75).child(button));
        div().flex().flex_wrap().items_center().justify_center().gap_x(tw(4.0)).children(buttons)
    }

    fn line(&self, at: usize, room: Pixels, cx: &mut Context<Self>) -> Stateful<Div> {
        let t = cx.global::<Tokens>().clone();
        let line = &self.draft.lines()[at];
        let id = line.id;
        let (lit, lit_word) = self.lit();
        let is_lit = lit == Some(at);
        let fields = self.fields.get(&id);
        let small = |words: SharedString| text(words, 12.0, 16.0, 400.0, t.ink);
        let body = match fields {
            Some(fields) => self.written(id, fields, cx),
            None => div()
                .max_w_full()
                .flex()
                .flex_col()
                .items_center()
                .child(self.words(line, is_lit, lit_word.filter(|_| is_lit), room, &t))
                .child(small(self.times(line, cx)).opacity(0.75)),
        };
        div()
            .id(("line", id as usize))
            .debug_selector(|| format!("line-{id}"))
            .flex_none()
            .max_w_full()
            .mb(tw(2.0))
            .py(tw(4.0))
            .flex()
            .flex_col()
            .items_center()
            .rounded(css(12.0))
            .when(fields.is_some(), |d| d.w_full().bg(Rgba { a: 0.5, ..t.surface_2 }).shadow(vec![shadow_float(&t)]))
            .when(fields.is_none(), |d| d.cursor_pointer())
            .on_click(cx.listener(move |lines, event, window, cx| lines.pressed(id, event, window, cx)))
            .child(small(format!("{at:02}").into()).opacity(0.5))
            .child(body)
            .child(self.buttons(id, is_lit, fields.is_some(), cx))
    }
}

impl Render for Lines {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // `py-10 pr-6` beside the page's own `pl-[26px] pr-4`.
        let room = Size::of(window).page() - css(26.0) - tw(4.0) - tw(6.0) - px(scrollbar::ROOM);
        self.scrolling.step(&self.scroll, window, cx);
        let lines: Vec<_> = (0..self.draft.lines().len()).map(|at| self.line(at, room, cx)).collect();
        let list = div()
            .id("edited-lines")
            .size_full()
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .on_scroll(cx.listener(|lines, _, _, _| lines.scrolling.stop()))
            .flex()
            .flex_col()
            .items_center()
            .py(tw(10.0))
            .pr(tw(6.0) + px(scrollbar::ROOM))
            .children(lines);
        div().relative().size_full().child(list).child(scrollbar("edited-lines-scrollbar", &self.scroll, cx))
    }
}
