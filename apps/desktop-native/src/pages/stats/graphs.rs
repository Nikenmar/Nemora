//! When it was heard: by months or days, by the hours of the day and by the days of the week
//! (`ActivityBarGraph.tsx`, `ListeningPatternCharts.tsx`).

use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use nemora_core::stats::{Bucket, Dashboard, Range};
use nemora_core::time::{civil_from_days, parse_day};
use nemora_i18n::Options;
use nemora_i18n::intl::DateSet;

use super::{CARDS, card, faded, section};
use crate::css::{ZOOM, css, tw};
use crate::layers::Tip;
use crate::motion::{Curve, Timing, glide, ms};
use crate::primitives::link::cut;
use crate::primitives::{icon, text};
use crate::shell::Size;
use crate::stats::Stats;
use crate::theme::Tokens;
use crate::words::Words;

/// The room one bar of the months takes, and how tall its track is.
const BAR_ROOM: f32 = 46.0;
const TRACK: f32 = 188.0;
/// How tall the bars of the hours and of the weekdays get, and the widest of them.
const PLOT: f32 = 176.0;
const WIDEST: f32 = 64.0;
/// The share of the room the hours have beside the weekdays.
const HOURS: f32 = 2.6 / 3.6;
/// About the width of a letter of a label and what is left beside it.
const LETTER: f32 = 7.0;
const BESIDE: f32 = 10.0;

const MONTHS: [&str; 12] = [
    "month.january",
    "month.february",
    "month.march",
    "month.april",
    "month.may",
    "month.june",
    "month.july",
    "month.august",
    "month.september",
    "month.october",
    "month.november",
    "month.december",
];

pub(super) fn activity(stats: &Stats, width: Pixels, size: Size, t: &Tokens, words: &Words) -> Div {
    let figures = &stats.figures;
    let hours = figures.hours.iter().enumerate().map(|(hour, plays)| (words.hour(hour as u8), *plays));
    // 1970-01-05 was a Monday.
    let weekdays = figures.weekdays.iter().zip(4..).map(|(plays, day)| (words.on(day, DateSet::WeekdayShort), *plays));
    let is_one = size.is_tight();
    let room = if is_one { width } else { (width - tw(CARDS)) * HOURS };
    let days_room = if is_one { width } else { width - tw(CARDS) - room };
    let hours = match figures.hours_since.as_deref().and_then(parse_day) {
        None => unrecorded(t, words),
        Some(since) => {
            let since = Options::new().text("date", words.on(since, DateSet::DateMedium));
            let hours =
                Pattern { name: "hours", title: "statsPage.hourlyActivity", bars: hours.collect(), least: 26.0 };
            hours.show(room, Some(words.with("statsPage.hourlyDataRecordedSince", &since)), t, words)
        }
    };
    let days = Pattern { name: "weekdays", title: "statsPage.weekdayActivity", bars: weekdays.collect(), least: 40.0 };
    let patterns = div()
        .mt(tw(CARDS))
        .flex()
        .gap(tw(CARDS))
        .when(is_one, |row| row.flex_col())
        .child(hours.flex_none().w(room))
        .child(days.show(days_room, None, t, words).flex_none().w(days_room));
    div()
        .child(section(&words.t("statsPage.listeningActivity"), t))
        .children(timeline(figures, width, t, words))
        .child(patterns)
}

/// The months of the range, or the days of the last thirty: as many of the last as fit.
fn timeline(figures: &Dashboard, width: Pixels, t: &Tokens, words: &Words) -> Option<Div> {
    let bars = &figures.activity;
    if bars.is_empty() {
        return None;
    }
    let fitting = ((f32::from(width) / ZOOM - 32.0) / BAR_ROOM).floor().max(1.0) as usize;
    let bars = &bars[bars.len().saturating_sub(fitting)..];
    let most = bars.iter().map(|bar| bar.plays).max().unwrap_or(0).max(1) as f32;
    let name = |bar: &Bucket| -> SharedString {
        let Some((_, month, day)) = parse_day(&bar.label).map(civil_from_days) else { return SharedString::default() };
        if figures.range == Range::Last30Days { day.to_string().into() } else { words.t(MONTHS[month as usize - 1]) }
    };
    let columns = bars.iter().enumerate().map(|(at, bar)| {
        let tall = if bar.plays == 0 { 10.0 } else { TRACK * 0.9 * bar.plays as f32 / most };
        let heard = words.count("songInfoPage.listensCount", bar.plays as usize);
        let full = div()
            .relative()
            .w(css(10.0))
            .rounded(css(16.0))
            .bg(t.echo)
            .child(Tip::new(("stats-bar", at), heard).slow());
        let grows = Timing::new(ms(300), Curve::EaseInOut).after(ms(200));
        let id = SharedString::from(format!("stats-bar-{}", bar.label)).into();
        let full = Bar { id, tall, grows, bar: full };
        let track = div().flex().items_end().h(css(TRACK)).rounded(css(16.0)).bg(faded(t.line, 0.2)).child(full);
        let count = text(bar.plays.to_string(), 16.0, 24.0, 100.0, t.ink);
        let name = cut(text(name(bar), 12.0, 16.0, 400.0, t.ink)).max_w_full().px(tw(1.0));
        div()
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .items_center()
            .child(track)
            // Under the bar, not at the left of its room as in 3.0.5: a month's is wide here.
            .child(div().w_full().flex().flex_col().items_center().pt(tw(1.0)).child(count).child(name))
    });
    Some(card(t).h(tw(64.0)).flex().overflow_hidden().px(tw(4.0)).pt(tw(4.0)).pb(tw(2.0)).children(columns))
}

/// In place of the hours while none is known: what was brought from before them has only days.
fn unrecorded(t: &Tokens, words: &Words) -> Div {
    let about = text(words.t("statsPage.noHourlyData"), 14.0, 20.0, 400.0, faded(t.ink, 0.7));
    card(t)
        .min_h(css(256.0))
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .p(tw(6.0))
        .child(icon("schedule", 36.0, false, faded(t.ink, 0.6)).mb(tw(2.0)))
        .child(text(words.t("statsPage.hourlyActivity"), 16.0, 24.0, 500.0, t.ink))
        .child(about.mt(tw(1.0)).max_w(css(384.0)).whitespace_normal().text_center())
}

/// A bar that grows or shrinks to another height when what it tells of changes.
#[derive(IntoElement)]
struct Bar {
    id: ElementId,
    /// In CSS pixels.
    tall: f32,
    grows: Timing,
    bar: Div,
}

impl RenderOnce for Bar {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let tall = glide(self.id, self.tall, self.grows, window, cx);
        self.bar.h(css(tall))
    }
}

/// Listens by the parts of something that repeats.
struct Pattern {
    /// The group of its bars and their names among the ids.
    name: &'static str,
    title: &'static str,
    bars: Vec<(SharedString, i64)>,
    /// A bar is at least this wide where it has the room: more of it, and it grows with it.
    least: f32,
}

/// Every label, or every so manieth: one that is cut off helps nobody.
fn label_every(width: f32, count: usize, longest: usize) -> usize {
    let needed = longest as f32 * LETTER + BESIDE;
    let room = width / count as f32;
    [1, 2, 4].into_iter().find(|every| room * *every as f32 >= needed).unwrap_or(6)
}

impl Pattern {
    fn show(self, width: Pixels, footer: Option<SharedString>, t: &Tokens, words: &Words) -> Div {
        let Self { name, title, bars, least } = self;
        // The first of those with the most.
        let peak = bars.iter().rev().max_by_key(|(_, plays)| *plays).cloned().unwrap_or_default();
        let most = peak.1.max(1) as f32;
        let inside = f32::from(width) / ZOOM - 32.0;
        let widest = (inside / bars.len() as f32 * 0.55).max(least).min(WIDEST);
        let longest = bars.iter().map(|(label, _)| label.chars().count()).max().unwrap_or(0);
        let every = label_every(inside, bars.len(), longest);
        let labels = bars.iter().enumerate().map(|(at, (label, _))| {
            let label = (at % every == 0).then(|| text(label.clone(), 12.0, 16.0, 400.0, faded(t.ink, 0.7)));
            div().flex_1().min_w_0().flex().justify_center().children(label)
        });
        let labels = div().mt(tw(2.0)).h(css(16.0)).flex().gap(tw(1.0)).children(labels);
        let columns = bars.iter().enumerate().map(|(at, (label, plays))| {
            let share = *plays as f32 / most;
            // An hour with something heard never looks like an empty one.
            let (tall, strong) = if *plays == 0 { (3.0, 0.25) } else { (PLOT * share.max(0.04), 0.5 + share * 0.5) };
            let group = SharedString::from(format!("{name}-{at}"));
            let echo = t.echo;
            let bar = div()
                .w_full()
                .rounded(css(8.0))
                .bg(faded(echo, strong))
                .group_hover(group.clone(), move |bar| bar.bg(echo));
            let grows = Timing::new(ms(300), Curve::EaseInOut);
            let bar = Bar { id: SharedString::from(format!("{group}-bar")).into(), tall, grows, bar };
            let track = div()
                .size_full()
                .max_w(css(widest))
                .flex()
                .items_end()
                .overflow_hidden()
                .rounded(css(8.0))
                .bg(faded(t.line, 0.2))
                .child(bar);
            let more = format!("{label} — {}", words.count("songInfoPage.listensCount", *plays as usize));
            let count = div()
                .absolute()
                .left_0()
                .right_0()
                .bottom(css(PLOT + 4.0))
                .flex()
                .justify_center()
                .invisible()
                .group_hover(group.clone(), |count| count.visible())
                .child(
                    text(plays.to_string(), 12.0, 16.0, 400.0, t.on_accent)
                        .rounded(css(6.0))
                        .bg(t.accent)
                        .px(tw(2.0))
                        .py(tw(1.0)),
                );
            div()
                .id(ElementId::Name(group.clone()))
                .group(group.clone())
                .relative()
                .flex_1()
                .min_w_0()
                .h_full()
                .flex()
                .justify_center()
                .child(track)
                .child(count)
                .child(Tip::new(ElementId::Name(group), more).slow())
        });
        let columns = div().flex().gap(tw(1.0)).h(css(PLOT)).children(columns);
        let title = text(words.t(title), 16.0, 24.0, 500.0, t.ink);
        let peak = (peak.1 > 0).then(|| {
            let options = Options::new().text("label", peak.0).count(peak.1 as f64);
            // The two lines of words stand on one baseline.
            cut(text(words.with("statsPage.chartPeak", &options), 12.0, 16.0, 400.0, faded(t.ink, 0.6))).mt(css(5.5))
        });
        let footer =
            footer.map(|footer| text(footer, 12.0, 16.0, 400.0, faded(t.ink, 0.5)).whitespace_normal().mt(tw(2.0)));
        card(t)
            .flex()
            .flex_col()
            .px(tw(4.0))
            .pt(tw(4.0))
            .pb(tw(3.0))
            .child(div().mb(tw(3.0)).flex().justify_between().gap(tw(3.0)).child(title).children(peak))
            .child(columns)
            .child(labels)
            .children(footer)
    }
}

#[cfg(test)]
mod tests {
    use super::label_every;

    #[test]
    fn labels_thin_out_instead_of_shrinking() {
        // "12 AM" needs 45 px: every hour of a wide card, every other one, every fourth.
        assert_eq!(label_every(1100.0, 24, 5), 1);
        assert_eq!(label_every(960.0, 24, 5), 2);
        assert_eq!(label_every(400.0, 24, 5), 4);
        assert_eq!(label_every(200.0, 24, 5), 6);
    }
}
