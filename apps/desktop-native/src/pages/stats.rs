//! The statistics: what was heard, when and how much (`StatsPage.tsx`, `StatTile.tsx`).

use gpui_kit::*;
use nemora_core::stats::{Dashboard, Range};
use nemora_core::time::{civil_from_days, parse_day};
use nemora_i18n::Options;
use nemora_i18n::intl::DateSet;
use nemora_shell::clock::local_day;

use self::recap::{Closed, Recap};
use super::PageView;
use crate::css::{css, tw};
use crate::layers::{Menu, MenuItem, Tip};
use crate::motion::counting;
use crate::navigation::Page;
use crate::parts::Parts;
use crate::primitives::scrollbar::{ROOM, Scroller};
use crate::primitives::{Button, Dropdown, EmptyState, tabular, text, tracked};
use crate::prompts::import_stats;
use crate::shelf::{self, Changed};
use crate::shell::Size;
use crate::stats::{self, Insights, Stats};
use crate::theme::Tokens;
use crate::words::{Words, short_count};

mod calendar;
mod graphs;
mod insights;
mod recap;
mod tops;

/// The corners of a card (`rounded-md`) and of a tile (`rounded-lg`), and a tile's least height.
const CARD: f32 = 6.0;
const TILE: f32 = 8.0;
const TILE_HEIGHT: f32 = 130.0;
/// Between the sections, and between the cards of one.
const SECTIONS: f32 = 6.0;
const CARDS: f32 = 3.0;

pub struct StatsPage {
    parts: Parts,
    range: Range,
    stats: Option<Stats>,
    insights: Insights,
    is_map_hidden: bool,
    /// The day of the calendar the mouse is on.
    day: Option<usize>,
    /// They have changed since they were read.
    is_stale: bool,
    reading: Task<()>,
    telling: Task<()>,
    /// What the year was like, over the page.
    recap: Option<Entity<Recap>>,
    recalling: Task<()>,
    scroll: Scroller,
}

impl StatsPage {
    pub fn new(parts: &Parts, cx: &mut Context<Self>) -> Self {
        cx.subscribe(&parts.shelf, |page, _, Changed(batch), cx| {
            if stats::is_changed(batch) {
                page.is_stale = true;
                cx.notify();
            }
        })
        .detach();
        cx.observe(&parts.deck, |page, deck, cx| {
            let is_hidden = deck.read(cx).bar().preferences.hides_taste_map;
            if page.is_map_hidden != is_hidden {
                page.is_map_hidden = is_hidden;
                cx.notify();
            }
        })
        .detach();
        Self {
            is_map_hidden: parts.deck.read(cx).bar().preferences.hides_taste_map,
            range: Range::AllTime,
            stats: None,
            insights: Insights::default(),
            day: None,
            is_stale: true,
            reading: Task::ready(()),
            telling: Task::ready(()),
            recap: None,
            recalling: Task::ready(()),
            scroll: Scroller::default(),
            parts: parts.clone(),
        }
    }

    fn read(&mut self, cx: &mut Context<Self>) {
        self.is_stale = false;
        let shelf = self.parts.shelf.clone();
        let range = self.range;
        self.reading = shelf::ask(
            self,
            &shelf,
            cx,
            move |reader| stats::stats(reader, range),
            |page, stats, cx| {
                match stats {
                    Ok(stats) => page.stats = Some(stats),
                    Err(error) => log::warn!("the statistics: {error}"),
                }
                cx.notify();
            },
        );
        self.telling = shelf::ask(self, &shelf, cx, stats::insights, |page, insights, cx| {
            match insights {
                Ok(insights) => page.insights = insights,
                Err(error) => log::warn!("the insights: {error}"),
            }
            cx.notify();
        });
    }

    /// Shows what the chosen year was like, or the year that goes on.
    fn recall(&mut self, cx: &mut Context<Self>) {
        let year = match self.range {
            Range::Year(year) => year,
            _ => parse_day(&local_day()).map_or(0, |day| civil_from_days(day).0),
        };
        let shelf = self.parts.shelf.clone();
        self.recalling = shelf::ask(
            self,
            &shelf,
            cx,
            move |reader| stats::year(reader, year),
            move |page, slides, cx| {
                let slides = match slides {
                    Ok(slides) => slides,
                    Err(error) => return log::warn!("the recap: {error}"),
                };
                let recap = cx.new(|cx| Recap::new(year, slides, cx));
                cx.subscribe(&recap, |page, _, _: &Closed, cx| {
                    page.recap = None;
                    cx.notify();
                })
                .detach();
                page.recap = Some(recap);
                cx.notify();
            },
        );
    }

    fn choose(&mut self, range: Range, cx: &mut Context<Self>) {
        self.range = range;
        self.is_stale = true;
        cx.notify();
    }

    /// The title, what can be done with the statistics and the range they are of.
    fn header(&self, size: Size, t: &Tokens, words: &Words, cx: &mut Context<Self>) -> Div {
        // There is no room for the words of four buttons in a small window.
        let button = |id: &'static str, label: &str, icon: &'static str| {
            let (button, label) = (Button::new(id).icon(icon).label_size(14.0), words.t(label));
            if size.is_tight() { button.tooltip(label) } else { button.label(label) }
        };
        let map = (!self.is_map_hidden).then(|| {
            let map = button("stats-taste-map", "tasteMap.title", "bubble_chart");
            map.on_click(cx.listener(|page, _, _, cx| page.parts.open(Page::TasteMap, cx)))
        });
        let recap = button("stats-recap", "statsPage.recap.open", "auto_awesome");
        let recap = recap.on_click(cx.listener(|page, _, _, cx| page.recall(cx)));
        let export = button("stats-export", "statsPage.exportStats", "download");
        let export = export.on_click(cx.listener(|page, _, _, cx| stats::export(&page.parts, cx)));
        let import = button("stats-import", "statsPage.importStats", "upload");
        let import = import.on_click(cx.listener(|page, _, window, cx| import_stats::ask(&page.parts, window, cx)));
        let buttons = div().flex().items_center().gap(tw(2.0)).children(map).child(recap).child(export).child(import);
        let title = tracked(text(words.t("statsPage.title"), 30.0, 34.0, 600.0, t.ink), -0.01);
        // What stands beside the title has its letters as close as the title's are, whatever their size.
        let spaced = |controls: Div, size: f32| tracked(controls, -0.3 / size);
        div()
            .flex()
            .items_center()
            .justify_between()
            .pr(tw(4.0))
            .child(title)
            .child(div().flex().items_center().child(spaced(buttons, 14.0)).child(spaced(self.ranges(words, cx), 13.0)))
    }

    fn ranges(&self, words: &Words, cx: &mut Context<Self>) -> Div {
        let mut years = self.stats.as_ref().map(|stats| stats.figures.available_years.clone()).unwrap_or_default();
        // The chosen year stays to be seen when nothing is left of it.
        if let Range::Year(year) = self.range
            && !years.contains(&year)
        {
            years.push(year);
        }
        years.sort_unstable_by(|a, b| b.cmp(a));
        let ranges = [Range::AllTime, Range::Last12Months, Range::Last30Days].into_iter();
        let ranges: Vec<(Range, SharedString)> =
            ranges.chain(years.into_iter().map(Range::Year)).map(|range| (range, name(range, words))).collect();
        let (chosen, page) = (self.range, cx.weak_entity());
        let menu = move || {
            Menu::new().items(ranges.iter().cloned().map(|(range, name)| {
                let page = page.clone();
                MenuItem::new(name, move |_, cx| {
                    let _ = page.update(cx, |page, cx| page.choose(range, cx));
                })
                .checked(range == chosen)
            }))
        };
        div().ml(tw(6.0)).child(Dropdown::new("stats-range", "tune", name(self.range, words)).menu(menu))
    }

    fn content(&self, stats: &Stats, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let (t, words) = (cx.global::<Tokens>().clone(), cx.global::<Words>().clone());
        let size = Size::of(window);
        // What the page, the box that scrolls and its bar leave.
        let width = size.page() - css(26.0) - tw(4.0) - tw(1.0) - tw(4.0) - px(ROOM);
        let columns = if size.is_small() {
            2
        } else if size.is_narrow() {
            3
        } else {
            5
        };
        let is_year = matches!(stats.figures.range, Range::Year(_));
        div()
            .flex()
            .flex_col()
            .pl(tw(1.0))
            .pt(tw(1.0))
            .pr(tw(4.0))
            .pb(tw(8.0))
            .children(self.told(width, &t, &words))
            .child(tiles(columns, totals(&stats.figures, &t, &words)).mb(tw(CARDS)))
            .child(self.calendar(stats, width, is_year, &t, &words, cx).mb(tw(SECTIONS)))
            .child(graphs::activity(stats, width, size, &t, &words).mb(tw(SECTIONS)))
            .child(
                div()
                    .mb(tw(SECTIONS))
                    .child(section(&unfiltered("statsPage.listeningCalendar", is_year, &words), &t))
                    .child(tiles(3, streaks(&stats.figures, &t, &words))),
            )
            .child(self.tops(stats, size, &t, &words, window, cx))
            .children(self.game(stats, size, &t, &words, window, cx))
            .children(self.duels(stats, size, is_year, &t, &words, window, cx))
    }
}

impl PageView for StatsPage {}

impl Render for StatsPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.is_stale {
            self.read(cx);
        }
        let (t, words) = (cx.global::<Tokens>().clone(), cx.global::<Words>().clone());
        let content = match &self.stats {
            None => None,
            Some(stats) if stats.has_data() => {
                let content = self.content(stats, window, cx);
                Some(self.scroll.show("stats-scroll", content, cx).into_any_element())
            }
            Some(_) => {
                let empty = EmptyState::new("monitoring", words.t("statsPage.empty"));
                Some(div().size_full().flex().items_center().justify_center().child(empty).into_any_element())
            }
        };
        div()
            .relative()
            .flex()
            .flex_col()
            .size_full()
            .pl(css(26.0))
            .pr(tw(4.0))
            .pt(tw(5.0))
            .child(self.header(Size::of(window), &t, &words, cx))
            .child(div().flex_1().min_h_0().mt(tw(4.0)).children(content))
            .children(self.recap.clone())
    }
}

fn name(range: Range, words: &Words) -> SharedString {
    match range {
        Range::AllTime => words.t("statsPage.timeRange_allTime"),
        Range::Last12Months => words.t("statsPage.timeRange_last12Months"),
        Range::Last30Days => words.t("statsPage.timeRange_last30Days"),
        Range::Year(year) => year.to_string().into(),
    }
}

/// The name of a part that is of all time, which says so beside those of a year.
fn unfiltered(key: &str, is_year: bool, words: &Words) -> SharedString {
    let name = words.t(key);
    if is_year { words.with("statsPage.notFilteredByYearLabel", &Options::new().text("label", name)) } else { name }
}

/// The head of a section.
fn section(title: &SharedString, t: &Tokens) -> Div {
    text(title.clone(), 15.0, 20.0, 600.0, t.ink).mb(tw(3.0))
}

fn card(t: &Tokens) -> Div {
    div().rounded(css(CARD)).bg(Rgba { a: 0.7 * t.surface_2.a, ..t.surface_2 })
}

/// The colour of the words at this share of its strength.
fn faded(ink: Rgba, share: f32) -> Rgba {
    Rgba { a: ink.a * share, ..ink }
}

fn tiles(columns: u16, tiles: Vec<Div>) -> Div {
    div().grid().grid_cols(columns).gap(tw(CARDS)).children(tiles)
}

/// A figure with its name. `more` is said instead of the two under the mouse.
fn tile(value: impl Into<SharedString>, name: SharedString, more: Option<SharedString>, t: &Tokens) -> Div {
    let value = value.into();
    let more = more.unwrap_or_else(|| format!("{value} {name}").into());
    let id = ElementId::Name(format!("tile: {name}").into());
    let words = text(name.to_lowercase(), 18.0, 28.0, 400.0, faded(t.ink, 0.75));
    let ink = t.ink;
    div()
        .relative()
        .min_w_0()
        .min_h(css(TILE_HEIGHT))
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .rounded(css(TILE))
        .border(px(2.0))
        .border_color(t.surface_2)
        .py(tw(4.0))
        .child(counting(id.clone(), value, move |value| {
            tabular(text(value, 15.0, 20.0, 600.0, ink)).into_any_element()
        }))
        .child(words.max_w_full().px(tw(2.0)).text_center().whitespace_normal())
        .child(Tip::new(id, more).slow())
}

fn totals(figures: &Dashboard, t: &Tokens, words: &Words) -> Vec<Div> {
    let totals = &figures.totals;
    let seconds = totals.listening_ms / 1000;
    let hours = (seconds as f64 / 3600.0).round() as usize;
    let heard = if hours >= 1 {
        words.count("time.hourWithCount", hours)
    } else {
        words.count("time.minuteWithCount", (seconds as f64 / 60.0).round() as usize)
    };
    [
        ("statsPage.totalListens", short_count(totals.plays)),
        ("statsPage.fullListens", short_count(totals.full)),
        ("statsPage.skips", short_count(totals.skips)),
        ("statsPage.approxListeningTime", format!("~{heard}")),
        ("statsPage.songsPlayed", short_count(totals.distinct_songs)),
    ]
    .map(|(name, value)| tile(value, words.t(name), None, t))
    .into()
}

fn streaks(figures: &Dashboard, t: &Tokens, words: &Words) -> Vec<Div> {
    let calendar = &figures.calendar;
    let days = |days: i64| words.count("time.dayWithCount", days as usize);
    let most = calendar.most_active_day.as_ref().and_then(|day| {
        let date = words.on(parse_day(&day.label)?, DateSet::DateMedium);
        let more = format!("{date} - {}", words.count("songInfoPage.listensCount", day.plays as usize));
        Some((date, more.into()))
    });
    let (most, more) = most.map_or(("-".into(), None), |(date, more)| (date, Some(more)));
    vec![
        tile(days(calendar.current_streak), words.t("statsPage.currentStreak"), None, t),
        tile(days(calendar.longest_streak), words.t("statsPage.longestStreak"), None, t),
        tile(most, words.t("statsPage.mostActiveDay"), more, t),
    ]
}
