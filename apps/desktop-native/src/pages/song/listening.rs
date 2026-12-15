//! How a song was listened to: its months (`ListeningActivityBarGraph.tsx`) and its numbers
//! (`SongStat.tsx`).

use std::collections::HashMap;

use gpui_kit::*;
use nemora_core::time::civil_from_days;

use super::Song;
use crate::css::{css, tw};
use crate::layers::Tip;
use crate::primitives::{glyph, tabular, text};
use crate::theme::Tokens;
use crate::words::Words;

/// The narrowest a month may be, in CSS pixels.
const MONTH: f32 = 70.0;

/// The widest the graph is.
const WIDEST: f32 = 960.0;

/// The width of the numbers beside it, two in a line.
pub const NUMBERS: f32 = 512.0;

const MONTHS: [&str; 12] = [
    "january",
    "february",
    "march",
    "april",
    "may",
    "june",
    "july",
    "august",
    "september",
    "october",
    "november",
    "december",
];

/// The months since year 0.
fn month_of(day: i64) -> i64 {
    let (year, month, _) = civil_from_days(day);
    year * 12 + month - 1
}

/// The plays of the last months, that of `today` last, each with its place in the year. 3.0.5 added
/// the plays of the same month in earlier years to them.
fn months(days: &[(i64, i64)], today: i64, count: usize) -> Vec<(usize, i64)> {
    let mut plays: HashMap<i64, i64> = HashMap::new();
    for (day, played) in days {
        *plays.entry(month_of(*day)).or_default() += played;
    }
    let last = month_of(today);
    let months = (0..count as i64).rev().map(|back| last - back);
    months.map(|month| (month.rem_euclid(12) as usize, plays.get(&month).copied().unwrap_or(0))).collect()
}

/// The last months, as many as there is room for in this width.
pub fn activity(days: &[(i64, i64)], today: i64, room: f32, cx: &App) -> Div {
    let (t, words) = (cx.global::<Tokens>(), cx.global::<Words>());
    let width = room.min(WIDEST);
    let count = ((width / MONTH) as usize).clamp(1, 12);
    let months = months(days, today, count);
    let most = months.iter().map(|(_, plays)| *plays).max().unwrap_or(0).max(1);
    let bars = months.into_iter().enumerate().map(|(at, (month, plays))| {
        let bar = div().w(css(10.0)).rounded_full().bg(t.echo);
        // Nine tenths of the room for the month with the most plays.
        let bar = if plays == 0 { bar.h(css(10.0)) } else { bar.h(relative(plays as f32 / most as f32 * 0.9)) };
        let track = div().flex_1().min_h_0().flex().items_end().rounded_full().bg(Rgba { a: 0.2, ..t.line });
        let name = words.t(&format!("month.{}", MONTHS[month]));
        div()
            .relative()
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .items_center()
            .child(track.child(bar))
            .child(text(plays.to_string(), 16.0, 24.0, 100.0, t.ink).pt(tw(1.0)))
            .child(text(name, 16.0, 24.0, 400.0, t.ink).w_full().px(tw(2.0)).text_center().truncate())
            .child(Tip::new(("song-month", at), words.count("songInfoPage.listensCount", plays as usize)))
    });
    let title = words.count("songInfoPage.listeningActivityInLastMonths", count);
    div()
        .flex_none()
        .w(css(width))
        .min_h(css(288.0))
        .flex()
        .flex_col()
        .rounded(css(6.0))
        .bg(Rgba { a: 0.7, ..t.surface_2 })
        .py(tw(2.0))
        .child(text(title, 16.0, 24.0, 100.0, t.ink).px(tw(2.0)).pb(tw(1.0)).text_center())
        .child(div().flex_1().min_h_0().flex().children(bars))
}

/// What is counted of the song: two in a line beside the months, over them as many as fit.
pub(super) fn numbers(song: &Song, today: i64, is_over: bool, cx: &App) -> Div {
    let words = cx.global::<Words>();
    let since =
        |days: i64| song.days.iter().filter(|(day, _)| today - day <= days).map(|(_, plays)| plays).sum::<i64>();
    let number = |key: &str, count: i64| {
        let count = text(short(count), 36.0, 36.0, 600.0, cx.global::<Tokens>().ink);
        stat(words.t(&format!("songInfoPage.{key}")), tabular(count), cx)
    };
    let loved = if song.item.is_liked { "songInfoPage.lovedSong" } else { "songInfoPage.unlovedSong" };
    let numbers = [
        number("allTimeListens", since(i64::MAX)),
        number("listensThisMonth", since(30)),
        number("listensThisYear", since(365)),
        stat(words.t(loved), glyph("favorite", 36.0, song.item.is_liked), cx),
        number("totalSongSkips", song.totals.skips),
        number("fullSongListens", song.totals.full),
    ];
    let place = div().flex_none().flex().flex_wrap().gap(tw(4.0));
    if is_over {
        return place.w_full().mt(tw(4.0)).justify_center().children(numbers);
    }
    // Each stands at the start of its half.
    place.w(css(NUMBERS)).children(numbers.map(|number| div().flex_none().w(css(248.0)).child(number)))
}

fn stat(title: SharedString, value: impl IntoElement, cx: &App) -> Div {
    let t = cx.global::<Tokens>();
    div()
        .w(css(240.0))
        .min_h(css(96.0))
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap(tw(1.0))
        .px(tw(3.0))
        .py(tw(2.0))
        .rounded(css(8.0))
        .bg(Rgba { a: 0.7, ..t.surface_2 })
        .text_color(t.ink)
        .child(value)
        .child(text(title, 13.5, 18.0, 500.0, t.ink_dim).max_w_full().whitespace_normal().text_center())
}

/// A count in few signs (`valueRounder.ts`): "1.25 K".
fn short(count: i64) -> String {
    for (unit, sign) in [(1e12, "T"), (1e9, "B"), (1e6, "M"), (1e3, "K")] {
        if count as f64 >= unit {
            return format!("{}\u{202f}{sign}", (count as f64 / unit * 100.0).round() / 100.0);
        }
    }
    count.to_string()
}

#[cfg(test)]
mod tests {
    use nemora_core::time::days_from_civil;

    use super::{months, short};

    #[test]
    fn a_month_holds_its_own_plays_only() {
        let days = [
            (days_from_civil(2025, 12, 31), 7),
            (days_from_civil(2026, 11, 30), 2),
            (days_from_civil(2026, 12, 1), 3),
            (days_from_civil(2026, 12, 16), 4),
        ];
        let today = days_from_civil(2026, 12, 16);
        assert_eq!(months(&days, today, 3), [(9, 0), (10, 2), (11, 7)]);
        assert_eq!(months(&days, days_from_civil(2026, 1, 5), 2), [(11, 7), (0, 0)]);
    }

    #[test]
    fn large_counts_are_shortened() {
        assert_eq!(short(999), "999");
        assert_eq!(short(1234), "1.23\u{202f}K");
        assert_eq!(short(2_000_000), "2\u{202f}M");
    }
}
