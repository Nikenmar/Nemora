//! The days of the last year with how much was heard in each, a week in a column
//! (`ActivityCalendar.tsx`).

use std::cell::Cell;
use std::rc::Rc;

use gpui_kit::*;
use nemora_core::stats::Bucket;
use nemora_core::time::{civil_from_days, parse_day};
use nemora_i18n::intl::DateSet;

use super::{StatsPage, card, faded};
use crate::css::{ZOOM, css, tw};
use crate::layers::Tip;
use crate::primitives::text;
use crate::stats::Stats;
use crate::theme::Tokens;
use crate::words::Words;

const WEEK: usize = 7;
/// A day's side grows with the card between these two.
const LEAST: f32 = 9.0;
const MOST: f32 = 18.0;
const GAP: f32 = 3.0;
const CORNER: f32 = 3.0;
/// The room of the names of the weekdays, which only a card this wide has.
const NAMES: f32 = 30.0;
const NAMES_FROM: f32 = 420.0;
/// The line of the months above the days.
const MONTHS: f32 = 18.0;
/// The shades, of a day with a quarter of the most heard in one up to the day itself.
const SHADES: [f32; 4] = [0.25, 0.45, 0.7, 1.0];
/// How much larger the day under the mouse is.
const GROWN: f32 = 1.25;

/// What fits into the card.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Measure {
    has_names: bool,
    columns: usize,
    /// A day's side, in CSS pixels.
    side: f32,
}

impl Measure {
    /// For a box this wide in CSS pixels and this many weeks: once the days are as small as they get,
    /// the oldest weeks are left out.
    fn new(width: f32, weeks: usize) -> Self {
        let has_names = width - NAMES >= NAMES_FROM;
        // The view takes the room of the names off twice.
        let room = if has_names { width - 2.0 * NAMES } else { width };
        let fitting = ((room + GAP) / (LEAST + GAP)).floor().max(1.0) as usize;
        let columns = fitting.min(weeks).max(1);
        let side = ((room - GAP * (columns - 1) as f32) / columns as f32).floor().clamp(LEAST, MOST);
        Self { has_names, columns, side }
    }
}

/// The first day stands in the row of its weekday, Sunday the first.
fn blanks(days: &[Bucket]) -> usize {
    days.first().and_then(|day| parse_day(&day.label)).map_or(0, |day| (day + 4).rem_euclid(7) as usize)
}

/// How strong the colour of a day with this many listens is, where there were `most` at once.
fn shade(plays: i64, most: i64) -> f32 {
    let step = (plays as f64 / most as f64 * SHADES.len() as f64).ceil() as usize;
    SHADES[step.clamp(1, SHADES.len()) - 1]
}

impl StatsPage {
    pub(super) fn calendar(
        &self,
        stats: &Stats,
        width: Pixels,
        is_year: bool,
        t: &Tokens,
        words: &Words,
        cx: &mut Context<Self>,
    ) -> Div {
        let days = &stats.figures.calendar.days;
        let blanks = blanks(days);
        let weeks = (blanks + days.len()).div_ceil(WEEK);
        let measure = Measure::new(f32::from(width) / ZOOM - 32.0, weeks);
        // The cell of the grid the first day drawn stands in.
        let skipped = (weeks - measure.columns) * WEEK;
        let names = measure.has_names.then(|| {
            let names = (0..WEEK).map(|row| {
                // 1970-01-04 was a Sunday. Every other row, so that the names never touch.
                let name = (row % 2 == 1).then(|| words.on(3 + row as i64, DateSet::WeekdayShort));
                let name = name.map(|name| text(name, 10.0, 10.0, 400.0, faded(t.ink, 0.5)));
                div().h(css(measure.side + GAP)).flex().items_center().justify_end().children(name)
            });
            div().flex_none().w(css(NAMES - 8.0)).pt(css(MONTHS)).children(names)
        });
        let grid = div()
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .items_center()
            .child(months(days, blanks, skipped, measure, t, words))
            .child(self.days(days, blanks, skipped, measure, t, words, cx));
        let note = if is_year { words.t("statsPage.calendarRangeNote") } else { SharedString::default() };
        card(t).p(tw(4.0)).child(div().flex().gap(tw(2.0)).children(names).child(grid)).child(legend(note, t, words))
    }

    #[allow(clippy::too_many_arguments)]
    fn days(
        &self,
        days: &[Bucket],
        blanks: usize,
        skipped: usize,
        measure: Measure,
        t: &Tokens,
        words: &Words,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let (side, pitch) = (css(measure.side), css(measure.side) + css(GAP));
        let place = move |cell: usize| point(pitch * (cell / WEEK) as f32, pitch * (cell % WEEK) as f32);
        let most = days.iter().map(|day| day.plays).max().unwrap_or(0).max(1);
        let (none, echo) = (faded(t.line, 0.3), t.echo);
        let color = move |plays: i64| if plays <= 0 { none } else { faded(echo, shade(plays, most)) };
        // Their places in the grid with their colours, but for the one under the mouse.
        let drawn: Vec<(usize, Rgba)> = days
            .iter()
            .enumerate()
            .filter(|(at, _)| self.day != Some(*at) && at + blanks >= skipped)
            .map(|(at, day)| (at + blanks - skipped, color(day.plays)))
            .collect();
        let bounds = Rc::new(Cell::new(Bounds::default()));
        let kept = bounds.clone();
        let paint = canvas(
            move |bounds, _, _| kept.set(bounds),
            move |bounds, _, window, _| {
                for (cell, color) in drawn {
                    let day = Bounds::new(bounds.origin + place(cell), size(side, side));
                    window.paint_quad(fill(day, color).corner_radii(css(CORNER)));
                }
            },
        );
        let under_mouse = self.day.filter(|at| at + blanks >= skipped).and_then(|at| {
            let day = days.get(at)?;
            let heard = words.count("songInfoPage.listensCount", day.plays as usize);
            let more = format!("{} - {heard}", words.on(parse_day(&day.label)?, DateSet::DateMedium));
            let (corner, room) = (place(at + blanks - skipped), side * ((GROWN - 1.0) / 2.0));
            let grown = div().absolute().inset(-room).rounded(css(CORNER * GROWN)).bg(color(day.plays));
            let cell = div().absolute().left(corner.x).top(corner.y).size(side);
            Some(cell.child(grown).child(Tip::new(("stats-day", at), more).slow()))
        });
        let count = days.len();
        let at = move |mouse: Point<Pixels>| {
            let inside = mouse - bounds.get().origin;
            let (column, row) = ((inside.x / pitch).floor(), (inside.y / pitch).floor());
            let is_gap = inside.x - pitch * column > side || inside.y - pitch * row > side;
            let cell = (column >= 0.0 && row >= 0.0 && row < WEEK as f32 && !is_gap)
                .then(|| column as usize * WEEK + row as usize + skipped)?;
            cell.checked_sub(blanks).filter(|at| *at < count)
        };
        div()
            .id("stats-calendar")
            .debug_selector(|| "stats-calendar".into())
            .relative()
            .w(pitch * measure.columns as f32 - css(GAP))
            .h(pitch * WEEK as f32 - css(GAP))
            .on_mouse_move(
                cx.listener(move |page, event: &MouseMoveEvent, _, cx| page.point_at(at(event.position), cx)),
            )
            .on_hover(cx.listener(|page, is_over, _, cx| {
                if !is_over {
                    page.point_at(None, cx);
                }
            }))
            .child(paint.absolute().size_full())
            .children(under_mouse)
    }

    fn point_at(&mut self, day: Option<usize>, cx: &mut Context<Self>) {
        if self.day != day {
            self.day = day;
            cx.notify();
        }
    }
}

/// The name of a month stands over the week its first day is in.
fn months(days: &[Bucket], blanks: usize, skipped: usize, measure: Measure, t: &Tokens, words: &Words) -> Div {
    let pitch = css(measure.side) + css(GAP);
    let first_days = days.iter().enumerate().filter_map(|(at, day)| {
        let day = parse_day(&day.label)?;
        let cell = (at + blanks).checked_sub(skipped).filter(|_| civil_from_days(day).2 == 1)?;
        let name = text(words.on(day, DateSet::MonthShort), 10.0, 10.0, 400.0, faded(t.ink, 0.6));
        Some(name.absolute().left(pitch * (cell / WEEK) as f32).top_0())
    });
    div().relative().h(css(MONTHS)).w(pitch * measure.columns as f32 - css(GAP)).children(first_days)
}

fn legend(note: SharedString, t: &Tokens, words: &Words) -> Div {
    let dim = faded(t.ink, 0.6);
    let square = |color: Rgba| div().flex_none().size(css(10.0)).rounded(css(CORNER)).bg(faded(color, 0.6));
    let say = |words: SharedString| text(words, 10.0, 15.0, 400.0, dim);
    let shades = SHADES.map(|shade| square(faded(t.echo, shade)));
    let shades = div()
        .flex()
        .flex_none()
        .items_center()
        .gap(tw(1.0))
        .child(say(words.t("statsPage.calendarLess")))
        .child(square(faded(t.line, 0.3)))
        .children(shades)
        .child(say(words.t("statsPage.calendarMore")));
    div().mt(tw(3.0)).flex().items_center().justify_between().gap(tw(3.0)).child(say(note)).child(shades)
}

#[cfg(test)]
mod tests {
    use super::{Measure, blanks, shade};
    use nemora_core::stats::Bucket;

    #[test]
    fn a_week_goes_before_a_day_gets_too_small() {
        // A 1600 px window shows a whole year, its days as large as they get.
        assert_eq!(Measure::new(1364.8, 54), Measure { has_names: true, columns: 54, side: 18.0 });
        // The days get smaller, then the oldest weeks go.
        assert_eq!(Measure::new(800.0, 54), Measure { has_names: true, columns: 54, side: 10.0 });
        assert_eq!(Measure::new(600.0, 54), Measure { has_names: true, columns: 45, side: 9.0 });
        // No room for the names of the weekdays.
        assert_eq!(Measure::new(440.0, 54), Measure { has_names: false, columns: 36, side: 9.0 });
        assert_eq!(Measure::new(0.0, 54).columns, 1);
    }

    #[test]
    fn a_day_is_shaded_by_its_share_of_the_most() {
        let shades = [1, 25, 26, 50, 51, 75, 76, 100].map(|plays| shade(plays, 100));
        assert_eq!(shades, [0.25, 0.25, 0.45, 0.45, 0.7, 0.7, 1.0, 1.0]);
    }

    #[test]
    fn the_first_day_stands_in_the_row_of_its_weekday() {
        let day = |label: &str| [Bucket { label: label.to_owned(), plays: 0 }];
        assert_eq!(blanks(&day("2026-12-13")), 0);
        assert_eq!(blanks(&day("2026-12-17")), 4);
        assert_eq!(blanks(&[]), 0);
    }
}
