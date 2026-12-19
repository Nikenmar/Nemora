//! `UpdateCard.tsx`: a new version offered over the page's lower right corner, then how far its
//! download is. It leaves the rest of the window usable. Who looks for versions and fetches them
//! tells it what to show and hears [`Accepted`].

use std::rc::Rc;

use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use nemora_i18n::Options;

use super::shadow_float;
use crate::covers::{CoverCache, Stock};
use crate::css::{css, tw};
use crate::motion::{CLEAR, Curve, Timing, appear, glide, ms, shifted, sweep};
use crate::primitives::link::cut;
use crate::primitives::scrollbar::scrollbar;
use crate::primitives::{Button, Variant, tabular, text};
use crate::theme::Tokens;
use crate::words::Words;

/// How many lines of a version's notes are shown.
const LINES: usize = 6;
const MB: f64 = 1024.0 * 1024.0;

#[derive(Clone, Debug, PartialEq)]
pub struct NewVersion {
    pub version: String,
    /// The version that runs.
    pub current: String,
    /// What is new in it, plain or in Markdown.
    pub notes: String,
    pub released_at: Option<i64>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Stage {
    Offered,
    /// Bytes: those here and, when the server said so, all of them.
    Downloading {
        done: u64,
        total: Option<u64>,
    },
    Installing,
}

/// The user wants the offered version now.
pub struct Accepted;

pub struct UpdateCard {
    shown: Option<(NewVersion, Stage)>,
    covers: Rc<CoverCache>,
    notes: ScrollHandle,
}

impl EventEmitter<Accepted> for UpdateCard {}

impl UpdateCard {
    pub fn new(covers: Rc<CoverCache>) -> Self {
        Self { shown: None, covers, notes: ScrollHandle::new() }
    }

    pub fn stage(&self) -> Option<Stage> {
        self.shown.as_ref().map(|(_, stage)| *stage)
    }

    pub fn offer(&mut self, version: NewVersion, cx: &mut Context<Self>) {
        self.shown = Some((version, Stage::Offered));
        cx.notify();
    }

    /// How far it is; nothing once the card is gone.
    pub fn reach(&mut self, reached: Stage, cx: &mut Context<Self>) {
        if let Some((_, stage)) = &mut self.shown {
            *stage = reached;
            cx.notify();
        }
    }

    /// The user does not want it now, or it could not be fetched: the next start offers it again.
    pub fn dismiss(&mut self, cx: &mut Context<Self>) {
        self.shown = None;
        cx.notify();
    }

    fn accept(&mut self, cx: &mut Context<Self>) {
        self.reach(Stage::Downloading { done: 0, total: None }, cx);
        cx.emit(Accepted);
    }

    fn head(&self, version: &NewVersion, stage: Stage, window: &Window, cx: &App) -> Div {
        let (t, words) = (cx.global::<Tokens>(), cx.global::<Words>());
        let is_offered = stage == Stage::Offered;
        let state = words.t(if is_offered { "updateCard.available" } else { "updateCard.updating" });
        let mut about = words.with("updateCard.youHave", &Options::new().text("version", &version.current)).to_string();
        if let Some(at) = version.released_at {
            about += " · ";
            about += &words.with("updateCard.released", &Options::new().text("date", words.day_of_year(at)));
        }
        let mark = self.covers.stock(Stock::Logo, css(44.0), window);
        div()
            .flex()
            .items_center()
            .gap(tw(3.5))
            .px(tw(5.0))
            .pt(tw(5.0))
            .pb(tw(3.0))
            .child(
                div().flex_none().size(css(44.0)).children(mark.map(|mark| img(mark).size_full().rounded(css(11.0)))),
            )
            .child(
                div()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(tw(0.5))
                    .child(text(state, 12.0, 16.0, 500.0, t.echo))
                    .child(cut(text(format!("Nemora {}", version.version), 20.0, 25.0, 600.0, t.ink)))
                    .child(text(about, 12.0, 16.0, 400.0, t.ink_dim)),
            )
    }

    fn whats_new(&self, lines: &[String], cx: &App) -> Div {
        let (t, words) = (cx.global::<Tokens>(), cx.global::<Words>());
        let lines = lines.iter().map(|line| {
            let dot = div().flex_none().mt(css(7.2)).size(css(4.0)).rounded_full().bg(t.echo);
            let line = text(line.clone(), 12.0, 16.5, 400.0, t.ink).whitespace_normal().min_w_0();
            div().flex_none().flex().items_start().gap(tw(2.0)).child(dot).child(line)
        });
        let list = div()
            .id("update-notes")
            .max_h(tw(32.0))
            .overflow_y_scroll()
            .track_scroll(&self.notes)
            .flex()
            .flex_col()
            .gap(tw(1.0))
            .children(lines);
        div()
            .mx(tw(5.0))
            .mb(tw(1.0))
            .rounded(css(8.0))
            .bg(t.surface_2)
            .px(tw(3.5))
            .py(tw(3.0))
            .child(text(words.t("updateCard.whatsNew"), 12.0, 16.0, 500.0, t.ink_dim).mb(tw(1.5)))
            .child(div().relative().child(list).child(scrollbar("update-notes-scrollbar", &self.notes, cx)))
    }

    fn answers(&self, cx: &mut Context<Self>) -> Div {
        let words = cx.global::<Words>().clone();
        let later = Button::new("update-later")
            .label(words.t("updateCard.later"))
            .variant(Variant::Ghost)
            .on_click(cx.listener(|card, _, _, cx| card.dismiss(cx)));
        let now = Button::new("update-now")
            .label(words.t("updateCard.updateNow"))
            .icon("download")
            .variant(Variant::Primary)
            .on_click(cx.listener(|card, _, _, cx| card.accept(cx)));
        div()
            .flex()
            .items_center()
            .justify_end()
            .gap(tw(2.0))
            .px(tw(5.0))
            .pt(tw(3.0))
            .pb(tw(5.0))
            .child(later)
            .child(now)
    }
}

impl Render for UpdateCard {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some((version, stage)) = self.shown.clone() else { return Empty.into_any_element() };
        let t = cx.global::<Tokens>().clone();
        let lines = lines(&version.notes);
        let below = match stage {
            Stage::Offered => self.answers(cx),
            _ => progress(stage, window, cx),
        };
        let card = div()
            .id("update-card")
            .debug_selector(|| "update-card".into())
            .occlude()
            .absolute()
            .bottom(css(104.0))
            .right(tw(5.0))
            .w(css(368.0))
            .overflow_hidden()
            .rounded(css(14.0))
            .border(css(1.0))
            .border_color(t.glass_border)
            .bg(t.surface_1)
            .shadow(vec![shadow_float(&t)])
            .child(self.head(&version, stage, window, cx))
            .when(stage == Stage::Offered && !lines.is_empty(), |card| card.child(self.whats_new(&lines, cx)))
            .child(below);
        let from = shifted(CLEAR, px(0.0), tw(3.0));
        appear("update-card-in", from, Timing::new(ms(400), Curve::Out), card).into_any_element()
    }
}

/// How far the download is, and the installer, which has no measure.
fn progress(stage: Stage, window: &mut Window, cx: &mut App) -> Div {
    let (t, words) = (cx.global::<Tokens>().clone(), cx.global::<Words>());
    let mb = |bytes: u64| format!("{:.1}", bytes as f64 / MB);
    let says = match stage {
        Stage::Downloading { done, total: Some(total) } => {
            words.with("updateCard.downloading", &Options::new().text("done", mb(done)).text("total", mb(total)))
        }
        Stage::Downloading { done, total: None } => {
            words.with("updateCard.downloadingSize", &Options::new().text("done", mb(done)))
        }
        Stage::Offered | Stage::Installing => words.t("updateCard.installing"),
    };
    let bar = div().h_full().rounded_full().bg(t.echo);
    let bar = match stage {
        Stage::Downloading { done, total: Some(total) } if total > 0 => {
            let done = (done as f64 / total as f64).min(1.0) as f32;
            bar.w(relative(glide("update-done", done, Timing::new(ms(200), Curve::Colour), window, cx)))
        }
        _ => {
            // `updateSweep`: from before the left end to past the right one.
            let over = sweep("update-sweep", ms(1200), Curve::EaseInOut, window, cx);
            let left = over.map_or(0.0, |over| (4.0 * over - 1.0) / 3.0);
            bar.absolute().w(relative(1.0 / 3.0)).left(relative(left))
        }
    };
    div()
        .flex()
        .flex_col()
        .gap(tw(2.0))
        .px(tw(5.0))
        .pt(tw(2.0))
        .pb(tw(5.0))
        .child(div().relative().h(tw(1.5)).w_full().overflow_hidden().rounded_full().bg(t.surface_2).child(bar))
        .child(tabular(text(says, 12.0, 16.0, 400.0, t.ink_dim)).whitespace_normal())
}

/// A version's notes as a few short lines: without Markdown's marks, its headings and empty lines.
fn lines(notes: &str) -> Vec<String> {
    let is_mark = |c: char| matches!(c, '-' | '*' | '•');
    notes
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
        .map(|line| match line.strip_prefix(is_mark) {
            Some(rest) if rest.starts_with(char::is_whitespace) => rest.trim_start(),
            _ => line,
        })
        .map(|line| unmarked(&unmarked(line, "**"), "`"))
        .take(LINES)
        .collect()
}

/// The text without the pairs of `mark` around some of its words.
fn unmarked(text: &str, mark: &str) -> String {
    let (mut out, mut rest) = (String::new(), text);
    while let Some((before, after)) = rest.split_once(mark) {
        out += before;
        match after.split_once(mark) {
            Some((inner, after)) if !inner.is_empty() => {
                out += inner;
                rest = after;
            }
            _ => {
                out += mark;
                rest = after;
            }
        }
    }
    out + rest
}

#[cfg(test)]
mod tests {
    use super::lines;

    #[test]
    fn the_notes_are_lines_without_their_marks() {
        let notes = "## New\r\n\r\n- **Folders** you can `pin`\n* 2 * 3 is **six\n• one\n-no mark\nplain";
        assert_eq!(lines(notes), ["Folders you can pin", "2 * 3 is **six", "one", "-no mark", "plain"]);
        assert_eq!(lines(&"- a\n".repeat(9)).len(), 6);
    }
}
