//! `LyricLine.tsx`, `LyricsMetadata.tsx` and the players' `LyricsContainer.tsx`: the lines of the
//! playing song, the one sung now in the middle, in the players and on the page of the lyrics.

use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use nemora_i18n::{Options, Value};

use crate::css::{css, css_line, tw};
use crate::fonts::SANS;
use crate::layers::{Menu, MenuItem, Menus, Tip};
use crate::lyrics::{Credit, Found, Line, Lyrics, Text, Word, is_sung};
use crate::motion::{Curve, MEDIUM, Scrolling, Timing, glide};
use crate::parts::Parts;
use crate::primitives::balanced::{Balanced, balanced, width_of};
use crate::primitives::scrollbar::{self, scrollbar};
use crate::primitives::text;
use crate::prompts::moment_card;
use crate::shapes::Shape;
use crate::theme::Tokens;
use crate::words::Words;

/// The lines that are not sung now are drawn this much smaller, in the room of their full size.
const REST: f32 = 0.86;
/// How much of the ink they take.
const REST_INK: f32 = 0.25;
/// The bar under the line and the room above it, in CSS pixels.
const BAR: f32 = 4.0;
/// Between the words of a line whose words have times, in CSS pixels.
const WORD_GAP: f32 = 12.0;
/// What a translation translates.
const ABOVE: Type = Type { size: 20.0, line: 28.0 };
/// The head of the page of the lyrics, in CSS pixels.
pub const HEAD: f32 = 48.0;

/// A font size and a line height in CSS pixels.
#[derive(Clone, Copy)]
struct Type {
    size: f32,
    line: f32,
}

/// The lines as their page or one of the players sets them.
#[derive(Clone, Copy)]
struct Setting {
    line: Type,
    /// Under every line, in CSS pixels.
    after: f32,
    is_centered: bool,
}

impl Setting {
    fn of(shape: Shape, has_times: bool) -> Self {
        match shape {
            Shape::Normal if has_times => {
                Self { line: Type { size: 28.0, line: 33.6 }, after: 20.0, is_centered: true }
            }
            Shape::Normal => Self { line: Type { size: 24.0, line: 28.8 }, after: 20.0, is_centered: true },
            Shape::Mini => Self { line: Type { size: 20.0, line: 28.0 }, after: 8.0, is_centered: true },
            Shape::Full => Self { line: Type { size: 40.0, line: 46.0 }, after: 24.0, is_centered: false },
        }
    }
}

/// Where the song is against a line.
#[derive(Clone, Copy, PartialEq)]
enum Stage {
    /// It is sung at this place in the song.
    Sung(f64),
    /// Another line is sung.
    Rest,
    /// The lyrics have no times.
    Untimed,
}

impl Stage {
    fn sung_at(self) -> Option<f64> {
        match self {
            Self::Sung(position) => Some(position),
            _ => None,
        }
    }

    /// How much of a line sung now it is: its size and its ink go with it.
    fn lit(self) -> f32 {
        if self == Self::Rest { 0.0 } else { 1.0 }
    }
}

/// The room there is for the lyrics.
#[derive(Clone, Copy)]
struct Room {
    /// Of a line.
    width: Pixels,
    height: Pixels,
    above: Pixels,
    below: Pixels,
}

impl Room {
    fn of(shape: Shape, window: &Window) -> Self {
        let Size { width, height } = window.viewport_size();
        match shape {
            Shape::Normal => {
                // Between the title bar with the page's head and the player.
                let room = height - css(48.0 + HEAD + 76.0);
                let width = super::Size::of(window).page() - px(scrollbar::ROOM) - tw(16.0);
                Self { width, height: room, above: height * 0.1, below: height * 0.1 }
            }
            Shape::Mini => Self { width: width - tw(8.0), height, above: tw(12.0), below: tw(12.0) },
            Shape::Full => {
                let content = width.min(css(1344.0)) - tw(32.0) - css(384.0) - tw(16.0);
                Self { width: content * 0.88, height: height - tw(24.0), above: height * 0.18, below: height * 0.4 }
            }
        }
    }
}

/// A text broken into lines.
enum Block {
    Plain(Balanced),
    /// The words of every line, by their numbers.
    Words {
        rows: Vec<std::ops::Range<usize>>,
        width: Pixels,
    },
}

impl Block {
    fn new(text: &Text, size: f32, width: Pixels, window: &Window) -> Self {
        let font = Font { family: SANS.into(), weight: FontWeight::SEMIBOLD, ..window.text_style().font() };
        let words = match text {
            Text::Plain(text) => return Self::Plain(balanced(text, css(size), &font, width, window)),
            Text::Words(words) => words,
        };
        let widths = words.iter().map(|word| width_of(&word.text, css(size), &font, window));
        let (rows, width) = rows_of(widths, css(WORD_GAP), width);
        Self::Words { rows, width }
    }

    fn rows(&self) -> usize {
        match self {
            Self::Plain(text) => text.lines.len(),
            Self::Words { rows, .. } => rows.len(),
        }
    }

    fn width(&self) -> Pixels {
        match self {
            Self::Plain(Balanced { width, .. }) | Self::Words { width, .. } => *width,
        }
    }

    fn height(&self, line: f32) -> Pixels {
        css_line(line) * self.rows() as f32
    }
}

/// CSS `flex-wrap` with a gap: which of these widths stand on every row, and the widest row.
fn rows_of(widths: impl Iterator<Item = Pixels>, gap: Pixels, room: Pixels) -> (Vec<std::ops::Range<usize>>, Pixels) {
    let mut rows: Vec<std::ops::Range<usize>> = Vec::new();
    let (mut filled, mut widest) = (px(0.0), px(0.0));
    for (at, width) in widths.enumerate() {
        match rows.last_mut() {
            Some(row) if filled + gap + width <= room => {
                row.end = at + 1;
                filled += gap + width;
            }
            _ => {
                rows.push(at..at + 1);
                filled = width;
            }
        }
        widest = widest.max(filled);
    }
    (rows, widest)
}

/// A line in its place.
struct Laid {
    text: Block,
    above: Option<Block>,
    /// Without the bar.
    height: Pixels,
    /// Which line it is, whatever it is translated into.
    sung: SharedString,
}

pub struct LyricsView {
    parts: Parts,
    /// The player it is in, or the application for the page.
    shape: Shape,
    /// The line sung now is kept in the middle.
    is_following: bool,
    scroll: ScrollHandle,
    lines: Vec<Laid>,
    /// The lyrics and the width the lines are laid out for.
    laid_for: Option<(usize, Pixels)>,
    /// The line in the middle, and the height it is in the middle of.
    centered: Option<(usize, Pixels)>,
    /// The way to the line in the middle.
    scrolling: Scrolling,
}

impl LyricsView {
    pub fn new(parts: Parts, shape: Shape, cx: &mut Context<Self>) -> Self {
        cx.observe(&parts.lyrics, |_, _, cx| cx.notify()).detach();
        Self {
            parts,
            shape,
            is_following: true,
            scroll: ScrollHandle::new(),
            lines: Vec::new(),
            laid_for: None,
            centered: None,
            scrolling: Scrolling::default(),
        }
    }

    pub fn is_following(&self) -> bool {
        self.is_following
    }

    pub fn toggle_following(&mut self, cx: &mut Context<Self>) {
        self.is_following = !self.is_following;
        self.centered = None;
        cx.notify();
    }

    fn lay_out(&mut self, lines: &[Line], edition: usize, size: Type, width: Pixels, window: &Window) {
        if self.laid_for == Some((edition, width)) {
            return;
        }
        let is_same = lines.len() == self.lines.len() && lines.iter().zip(&self.lines).all(|(a, b)| a.sung == b.sung);
        let laid = |line: &Line| {
            let text = Block::new(&line.text, size.size, width, window);
            let above = line.above.as_ref().map(|above| Block::new(above, ABOVE.size, width, window));
            let height = text.height(size.line) + above.as_ref().map_or(px(0.0), |above| above.height(ABOVE.line));
            Laid { text, above, height, sung: line.sung.clone() }
        };
        self.lines = lines.iter().map(laid).collect();
        self.laid_for = Some((edition, width));
        self.centered = None;
        if !is_same {
            self.scroll.set_offset(Point::default());
        }
    }

    /// Brings the line sung now into the middle, once, smoothly as `scrollIntoView` does in 3.0.5:
    /// the user may then look at the others.
    fn center(&mut self, now: Option<usize>, room: Room, after: Pixels, cx: &App) {
        let Some(now) = now.filter(|now| self.is_following && self.centered != Some((*now, room.height))) else {
            return;
        };
        self.centered = Some((now, room.height));
        let before: Pixels = self.lines[..now].iter().map(|line| line.height + after).sum();
        let middle = room.above + tw(8.0) + before + self.lines[now].height / 2.0;
        self.scrolling.to(&self.scroll, (room.height / 2.0 - middle).round().min(px(0.0)), cx);
    }

    fn line(
        &self,
        at: usize,
        line: &Line,
        stage: Stage,
        room: Room,
        window: &mut Window,
        cx: &mut App,
    ) -> Stateful<Div> {
        let lit = glide(("lyric-lit", at), stage.lit(), Timing::new(MEDIUM, Curve::Spring), window, cx);
        // On its way from one size to the other it is a picture of itself in full size.
        let is_moving = lit != stage.lit();
        let t = cx.global::<Tokens>();
        let laid = &self.lines[at];
        let has_times = stage != Stage::Untimed;
        let setting = Setting::of(self.shape, has_times);
        let sung_at = stage.sung_at();
        let is_now = sung_at.is_some();
        let sized = REST + (1.0 - REST) * lit;
        let scale = if is_moving { 1.0 } else { sized };
        let ink = if self.shape == Shape::Normal { t.ink } else { t.on_media };
        let ink = move |a: f32| Rgba { a, ..ink };
        let has_rows = laid.text.rows() > 1 || laid.above.as_ref().is_some_and(|above| above.rows() > 1);
        let widest = laid.above.as_ref().map_or(px(0.0), Block::width).max(laid.text.width());
        let width = if has_rows { room.width } else { widest };
        let bar = sung_at.map(|position| {
            let part = line.progress(position);
            div()
                .mt(css(BAR))
                .w((width / 2.0).clamp(tw(8.0), tw(16.0)))
                .h(css(BAR))
                .rounded(css(6.0))
                .bg(Rgba { a: 0.25, ..t.echo })
                .child(div().h_full().w(relative(part)).rounded(css(6.0)).bg(Rgba { a: 0.4, ..t.echo }))
        });
        let above = laid.above.as_ref().zip(line.above.as_ref()).map(|(block, text)| {
            let block = self.block(("above", text), block, ABOVE, stage, scale, t);
            block.when(is_now, |d| d.text_color(Rgba { a: 0.5, ..t.ink }))
        });
        let words = cx.global::<Words>();
        let time = |seconds: f64| Value::Number((seconds * 100.0).round() / 100.0);
        // The last line has no end of its own.
        let length = self.parts.deck.read(cx).bar().song.as_ref().map_or(0.0, |song| song.duration_ms as f64 / 1000.0);
        let end = if line.end.is_finite() { line.end } else { length };
        let times = Options::new().with("start", time(line.start)).with("end", time(end));
        let tip = has_times.then(|| words.with("lyricsEditingPage.fromTo", &times));
        // A line whose words have times goes by its words.
        let is_whole = has_times && matches!(line.text, Text::Plain(_));
        let (deck, start, sung) = (self.parts.deck.clone(), line.start, line.sung.clone());
        let (shape, parts) = (self.shape, self.parts.clone());
        div()
            .id(("lyric", at))
            .debug_selector(|| format!("lyric-{at}"))
            .flex_none()
            .w(width * scale)
            .h(laid.height + if is_now { css(BAR * 2.0) } else { px(0.0) })
            .mb(css(setting.after))
            .when(at == 0, |d| d.mt(tw(8.0)))
            .flex()
            .flex_col()
            .justify_center()
            .when(setting.is_centered, |d| d.items_center())
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(ink((REST_INK + (1.0 - REST_INK) * lit).clamp(0.0, 1.0)))
            .when(stage == Stage::Rest, |d| d.hover(move |s| s.text_color(ink(0.6))))
            .when(has_times, |d| d.cursor_pointer())
            .when(is_whole, |d| d.on_click(move |_, _, cx| deck.update(cx, |deck, cx| deck.seek(start, cx))))
            .on_mouse_down(MouseButton::Right, move |event, window, cx| {
                cx.stop_propagation();
                let (line, text) = (sung.clone(), sung.to_string());
                let copy = move |_: &mut Window, cx: &mut App| {
                    cx.write_to_clipboard(ClipboardItem::new_string(text.clone()));
                };
                let words = cx.global::<Words>().clone();
                let menu = Menu::new().item(MenuItem::new(words.t("common.copy"), copy).icon("content_copy"));
                // The mini player has no room for a dialog.
                let menu = match shape {
                    Shape::Mini => menu,
                    _ => {
                        let parts = parts.clone();
                        let start = has_times.then_some(start);
                        let share = move |window: &mut Window, cx: &mut App| {
                            moment_card::open(line.clone(), start, &parts, window, cx);
                        };
                        menu.item(MenuItem::new(words.t("moment.share"), share).icon("ios_share"))
                    }
                };
                Menus::show(menu, event.position, window, cx);
            })
            .map(|d| {
                let text = self.block(("text", &line.text), &laid.text, setting.line, stage, scale, t);
                if !is_moving {
                    return d.children(above).child(text).children(bar);
                }
                let whole = div().flex().flex_col().when(setting.is_centered, |d| d.items_center());
                let whole = group(whole.children(above).child(text).children(bar)).scale(sized);
                d.child(if setting.is_centered { whole } else { whole.origin(0.0, 0.5) })
            })
            .children(tip.map(|tip| Tip::new(("lyric-tip", at), tip).slow()))
    }

    /// A text of a line.
    fn block(
        &self,
        (name, text): (&'static str, &Text),
        block: &Block,
        size: Type,
        stage: Stage,
        scale: f32,
        t: &Tokens,
    ) -> Stateful<Div> {
        let sung_at = stage.sung_at();
        let is_now = sung_at.is_some();
        let is_centered = self.shape != Shape::Full;
        let row = || div().flex_none().h(css_line(size.line * scale)).flex().whitespace_nowrap();
        let rows: Vec<Div> = match (block, text) {
            (Block::Plain(text), _) => text.lines.iter().map(|line| row().child(line.clone())).collect(),
            (Block::Words { rows, .. }, Text::Words(words)) => {
                let word = |at: usize| {
                    let word = &words[at];
                    let (deck, start) = (self.parts.deck.clone(), word.start);
                    let ink = |a: f32| Rgba { a, ..t.ink };
                    div()
                        .id(("word", (start * 1000.0) as usize))
                        .text_color(ink(ink_of(word, sung_at)))
                        .when(!is_now, |d| d.hover(move |s| s.text_color(ink(0.75))))
                        .on_click(move |_, _, cx| deck.update(cx, |deck, cx| deck.seek(start, cx)))
                        .child(word.text.clone())
                };
                let gap = css(if is_now { WORD_GAP } else { 8.0 }) * scale;
                rows.iter().map(|words| row().gap(gap).children(words.clone().map(word))).collect()
            }
            (Block::Words { .. }, Text::Plain(_)) => Vec::new(),
        };
        div()
            .id(name)
            .flex_none()
            .flex()
            .flex_col()
            .when(is_centered, |d| d.items_center())
            .text_size(css(size.size * scale))
            .line_height(css_line(size.line * scale))
            .children(rows)
    }

    /// Where the lyrics come from.
    fn credit(&self, credit: &Credit, cx: &App) -> Option<Div> {
        let (t, words) = (cx.global::<Tokens>(), cx.global::<Words>());
        let (is_mini, is_centered) = (self.shape == Shape::Mini, self.shape != Shape::Full);
        let (size, line) = if is_mini { (12.0, 16.0) } else { (14.0, 20.0) };
        let small = |words: SharedString| text(words, size, line, 400.0, t.ink_dim).whitespace_normal();
        let source = credit.source.clone().map(|source| {
            let says = words.t("lyricsPage.lyricsProvidedBy");
            let (before, after) = says.split_once("<Hyperlink/>").unwrap_or((says.as_ref(), ""));
            // A space at the end of a box is kept by GPUI only as one that does not break.
            let part =
                |words: &str, weight: f32, ink: Rgba| text(words.replace(' ', "\u{a0}"), 16.0, 24.0, weight, ink);
            div()
                .flex()
                .child(part(before, 400.0, t.ink_dim))
                .child(part(&source, 500.0, t.echo))
                .child(part(after, 400.0, t.ink_dim))
        });
        let lines = [
            source,
            credit.copyright.clone().map(|owner| small(format!("\u{a9} {owner}").into())),
            credit.is_translated.then(|| small(words.t("lyricsPage.lyricsTranslatedBy"))),
        ];
        let lines: Vec<Div> = lines.into_iter().flatten().collect();
        (!lines.is_empty()).then(|| {
            div()
                .flex_none()
                .max_w_full()
                .mt(if is_mini { tw(2.0) } else { tw(12.0) })
                .flex()
                .flex_col()
                .gap(tw(2.0))
                .when(is_centered, |d| d.items_center().text_center())
                .children(lines)
        })
    }

    /// What the mini player says when there is nothing to show. The full screen closes up instead.
    fn says(&self, key: &str, opacity: f32, cx: &App) -> Div {
        let (t, words) = (cx.global::<Tokens>(), cx.global::<Words>());
        div()
            .size_full()
            .px(tw(4.0))
            .flex()
            .items_center()
            .justify_center()
            .text_center()
            .child(text(words.t(key), 16.0, 24.0, 400.0, t.on_media).whitespace_normal().opacity(opacity))
    }
}

/// How much of the ink a word takes.
fn ink_of(word: &Word, sung_at: Option<f64>) -> f32 {
    match sung_at {
        Some(position) if is_sung(word.start, word.end, position) => 0.9,
        Some(_) => 0.5,
        None => 0.2,
    }
}

impl Render for LyricsView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let is_mini = self.shape == Shape::Mini;
        let lyrics: Entity<Lyrics> = self.parts.lyrics.clone();
        let (found, edition, now) = {
            let lyrics = lyrics.read(cx);
            (lyrics.found().clone(), lyrics.edition(), lyrics.line())
        };
        let is_page = self.shape == Shape::Normal;
        let (lines, credit, has_times) = match &found {
            Found::Synced { lines, credit } => (lines, credit, true),
            Found::Unsynced { lines, credit } if is_page => (lines, credit, false),
            Found::Unsynced { .. } if is_mini => return self.says("lyricsPage.noSyncedLyrics", 0.75, cx),
            Found::Nothing if is_mini => return self.says("lyricsPage.noLyrics", 1.0, cx),
            _ => return div(),
        };
        let room = Room::of(self.shape, window);
        let setting = Setting::of(self.shape, has_times);
        let after = css(setting.after);
        self.lay_out(lines, edition, setting.line, room.width, window);
        self.center(now, room, after, cx);
        self.scrolling.step(&self.scroll, window, cx);
        let position = lyrics.read(cx).position(cx);
        let stage = |number: usize| match has_times {
            false => Stage::Untimed,
            true if now == Some(number) => Stage::Sung(position),
            true => Stage::Rest,
        };

        // Only the lines in sight are drawn; the others leave their room.
        let (top, mut at) = (-self.scroll.offset().y, room.above + tw(8.0));
        let (mut before, mut drawn, mut behind) = (px(0.0), Vec::new(), px(0.0));
        for (number, line) in lines.iter().enumerate() {
            let height = self.lines[number].height + after;
            if number > 0 && at + height < top - room.height {
                before += height;
            } else if at > top + room.height * 2.0 {
                behind += height;
            } else {
                drawn.push(self.line(number, line, stage(number), room, window, cx));
            }
            at += height;
        }
        let gap = |height: Pixels| div().flex_none().h(height);
        let list = div()
            .id("lyrics")
            .size_full()
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .on_scroll(cx.listener(|view, _, _, _| view.scrolling.stop()))
            .flex()
            .flex_col()
            .pt(room.above)
            .pb(room.below)
            .when(is_mini, |d| d.px(tw(4.0)).items_center())
            .when(is_page, |d| d.pl(tw(8.0)).pr(tw(8.0) + px(scrollbar::ROOM)).items_center())
            .child(gap(before))
            .children(drawn)
            .child(gap(behind))
            .children(self.credit(credit, cx));
        let view = div().relative().size_full();
        match self.shape {
            Shape::Normal => view.child(list).child(scrollbar("lyrics-scrollbar", &self.scroll, cx)),
            Shape::Mini => view.child(list),
            Shape::Full => view.child(edge_fade(0.14, 0.2, div().size_full().child(list))),
        }
    }
}

#[cfg(test)]
mod tests {
    use gpui_kit::px;

    use super::rows_of;

    #[test]
    fn words_go_to_the_next_row_when_there_is_no_room() {
        let widths = [4.0, 4.0, 4.0, 20.0, 1.0].map(px);
        let (rows, widest) = rows_of(widths.into_iter(), px(1.0), px(10.0));
        assert_eq!(rows, [0..2, 2..3, 3..4, 4..5]);
        assert_eq!(widest, px(20.0));
    }
}
