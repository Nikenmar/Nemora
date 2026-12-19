//! What a year was like, a slide at a time (`Recap/Recap.tsx`, `Recap/RecapSlideView.tsx`).

use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use nemora_core::recap::{Slide, SongCount};
use nemora_core::time::{days_from_civil, parse_day};
use nemora_i18n::intl::DateSet;
use nemora_i18n::{Options, Value};

use super::faded;
use crate::css::{css, tw};
use crate::layers::Tip;
use crate::primitives::focus::{focus, outline};
use crate::primitives::link::cut;
use crate::primitives::{glyph, icon, text, tracked};
use crate::shell::Size;
use crate::theme::Tokens;
use crate::words::Words;

/// The corner of the page it covers.
const CORNER: f32 = 16.0;
/// The widest the words of a slide get, and the list of songs.
const WORDS: f32 = 896.0;
const LIST: f32 = 768.0;

pub struct Recap {
    year: i64,
    slides: Vec<Slide>,
    at: usize,
    focus: FocusHandle,
    /// It has not had the keyboard yet.
    is_new: bool,
}

/// It is to go.
pub struct Closed;

impl EventEmitter<Closed> for Recap {}

impl Recap {
    pub fn new(year: i64, slides: Vec<Slide>, cx: &mut Context<Self>) -> Self {
        Self { year, slides, at: 0, focus: cx.focus_handle(), is_new: true }
    }

    fn is_last(&self) -> bool {
        self.at + 1 >= self.slides.len()
    }

    fn turn(&mut self, is_back: bool, cx: &mut Context<Self>) {
        let last = self.slides.len().saturating_sub(1);
        self.at = if is_back { self.at.saturating_sub(1) } else { (self.at + 1).min(last) };
        cx.notify();
    }

    fn on_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        match event.keystroke.key.as_str() {
            _ if event.keystroke.modifiers.modified() => return,
            "left" => self.turn(true, cx),
            "right" => self.turn(false, cx),
            "escape" => cx.emit(Closed),
            _ => return,
        }
        window.prevent_default();
        cx.stop_propagation();
    }

    fn header(&self, t: &Tokens, words: &Words, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let close = round("recap-close", "close", 40.0, None, words.t("statsPage.recap.close"), t, window, cx);
        let close = close.on_click(cx.listener(|_, _, _, cx| {
            cx.stop_propagation();
            cx.emit(Closed);
        }));
        div()
            .flex_none()
            .flex()
            .items_center()
            .justify_between()
            .px(tw(5.0))
            .pt(tw(8.0))
            .pb(tw(3.0))
            .child(text(self.year.to_string(), 14.0, 20.0, 500.0, faded(t.ink, 0.6)))
            .child(close)
    }

    fn footer(&self, t: &Tokens, words: &Words, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let mut arrow = |id: &'static str, name: &'static str, is_back: bool, is_there: bool| {
            let fill = Some(faded(t.canvas, 0.45));
            let tip = words.t(if is_back { "statsPage.recap.previous" } else { "statsPage.recap.next" });
            let room = div().flex_none().size(css(44.0));
            if !is_there {
                return room;
            }
            let arrow = round(id, name, 44.0, fill, tip, t, window, cx);
            room.child(arrow.on_click(cx.listener(move |recap, _, window, cx| {
                cx.stop_propagation();
                recap.turn(is_back, cx);
                // The button goes with the last slide on its side, and would take the keyboard along.
                if recap.at == 0 || recap.is_last() {
                    window.focus(&recap.focus, cx);
                }
            })))
        };
        let back = arrow("recap-back", "arrow_back", true, self.at > 0);
        let next = arrow("recap-next", "arrow_forward", false, !self.is_last());
        let place = Options::new().with("current", Value::Number((self.at + 1) as f64));
        let place = place.with("total", Value::Number(self.slides.len() as f64));
        let place = words.with("statsPage.recap.slideProgress", &place);
        div()
            .flex_none()
            .flex()
            .items_center()
            .justify_between()
            .px(tw(5.0))
            .pt(tw(3.0))
            .pb(tw(5.0))
            .child(back)
            .child(text(place, 12.0, 16.0, 400.0, faded(t.ink, 0.5)))
            .child(next)
    }
}

impl Render for Recap {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if std::mem::take(&mut self.is_new) {
            let focus = self.focus.clone();
            window.defer(cx, move |window, cx| window.focus(&focus, cx));
        }
        let (t, words) = (cx.global::<Tokens>().clone(), cx.global::<Words>().clone());
        let parts = (0..self.slides.len()).map(|at| {
            let fill = if at <= self.at { t.echo } else { faded(t.ink, 0.15) };
            div().flex_1().h(tw(1.0)).rounded_full().bg(fill)
        });
        let parts =
            div().absolute().top_0().left_0().right_0().px(tw(5.0)).pt(tw(4.0)).flex().gap(css(6.0)).children(parts);
        let slide = match self.slides.get(self.at) {
            Some(slide) => shown(slide, Size::of(window).is_small(), &t, &words),
            None => text(words.t("statsPage.recap.empty"), 16.0, 24.0, 400.0, t.ink),
        };
        let number = self.at + 1;
        let slide = div()
            .id(("recap-slide", self.at))
            .debug_selector(move || format!("recap: {number}"))
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .items_center()
            .px(tw(8.0))
            .py(tw(10.0))
            .overflow_y_scroll()
            // In the middle while there is room for it, from the top when there is not.
            .child(slide.flex_none().my_auto());
        div()
            .id("recap")
            .debug_selector(|| "recap".into())
            .absolute()
            .inset_0()
            .occlude()
            .track_focus(&self.focus)
            .capture_key_down(cx.listener(Self::on_key))
            .flex()
            .flex_col()
            .rounded_tl(css(CORNER))
            .bg(t.surface_2)
            .when(!self.is_last(), |recap| recap.on_click(cx.listener(|recap, _, _, cx| recap.turn(false, cx))))
            .child(parts)
            .child(self.header(&t, &words, window, cx))
            .child(slide)
            .child(self.footer(&t, &words, window, cx))
    }
}

/// A round button of one icon.
#[allow(clippy::too_many_arguments)]
fn round(
    id: &'static str,
    name: &'static str,
    side: f32,
    fill: Option<Rgba>,
    tip: SharedString,
    t: &Tokens,
    window: &mut Window,
    cx: &mut App,
) -> Stateful<Div> {
    let focus = focus(&id.into(), window, cx);
    let ring = focus.visible.then(|| outline(2.0, None, 0.0, window, cx));
    let under_mouse = faded(t.canvas, 0.5);
    div()
        .id(id)
        .debug_selector(|| id.into())
        .size(css(side))
        .flex()
        .items_center()
        .justify_center()
        .rounded_full()
        .text_color(t.ink)
        .cursor_pointer()
        .when_some(fill, |button, fill| button.bg(fill))
        .hover(move |button| button.bg(under_mouse))
        .track_focus(&focus.handle)
        .child(glyph(name, 16.0, false))
        .child(Tip::new(id, tip).focused(focus.visible))
        .children(ring)
}

/// Words in the middle, over as many lines as they take.
fn line(words: impl Into<SharedString>, size: f32, tall: f32, weight: f32, ink: Rgba) -> Div {
    text(words, size, tall, weight, ink).max_w_full().whitespace_normal().text_center()
}

/// A slide about one thing: what it is, its name, and what is told of it.
fn about(icon_name: &'static str, eyebrow: SharedString, name: impl Into<SharedString>, size: f32, t: &Tokens) -> Div {
    div()
        .w_full()
        .max_w(css(WORDS))
        .flex()
        .flex_col()
        .items_center()
        .child(icon(icon_name, 72.0, false, faded(t.ink, 0.3)).mb(tw(5.0)))
        .child(line(eyebrow, 20.0, 28.0, 400.0, faded(t.ink, 0.7)))
        .child(tracked(line(name.into(), size, size, 600.0, t.ink), -0.025).mt(tw(4.0)))
}

fn shown(slide: &Slide, is_small: bool, t: &Tokens, words: &Words) -> Div {
    // A step larger in a small window, not in a wide one: `sm` is the view's narrowest (3.0.5).
    let [big, name, day, head] = if is_small { [96.0, 72.0, 60.0, 48.0] } else { [72.0, 60.0, 48.0, 36.0] };
    let say = |key: &str| words.t(&format!("statsPage.recap.{key}"));
    let count = |key: &str, count: i64| words.count(&format!("statsPage.recap.{key}"), count as usize);
    let with = |key: &str, options: Options| words.with(&format!("statsPage.recap.{key}"), &options);
    let date = |day: &str| parse_day(day).map(|day| words.on(day, DateSet::DateLong)).unwrap_or_default();
    let dim = faded(t.ink, 0.65);
    match slide {
        Slide::Listening { total_listens, approx_listening_time_sec, year, year_share, .. } => {
            let seconds = *approx_listening_time_sec as f64;
            let hours = (seconds / 3600.0).round();
            let heard = if hours >= 1.0 {
                count("hours", hours as i64)
            } else {
                count("minutes", (seconds / 60.0).round() as i64)
            };
            let share = Options::new().with("percent", Value::Number((year_share * 100.0).round()));
            let share = share.text("year", year.to_string());
            about("headphones", say("listeningEyebrow"), words.number(*total_listens as f64), big, t)
                .child(line(say("listens"), 24.0, 32.0, 400.0, t.ink).mt(tw(2.0)))
                .child(line(heard, 18.0, 28.0, 400.0, faded(t.ink, 0.75)).mt(tw(8.0)))
                .child(line(with("yearShare", share), 14.0, 20.0, 400.0, faded(t.ink, 0.55)).mt(tw(2.0)))
        }
        Slide::TopSongs { songs } => {
            let songs = songs.iter().enumerate().map(|(at, song)| {
                let place = text((at + 1).to_string(), 24.0, 32.0, 600.0, faded(t.ink, 0.45));
                let title = cut(text(song.title.clone(), 20.0, 28.0, 500.0, t.ink));
                let artists = cut(text(whose(song, words), 14.0, 20.0, 400.0, faded(t.ink, 0.6)));
                div()
                    .flex()
                    .items_center()
                    .gap(tw(4.0))
                    .rounded(css(12.0))
                    .bg(faded(t.canvas, 0.55))
                    .px(tw(5.0))
                    .py(tw(3.0))
                    .child(place.flex_none().w(tw(8.0)).text_right())
                    .child(div().flex_1().min_w_0().child(title).child(artists))
                    .child(text(count("plays", song.listens), 18.0, 28.0, 500.0, t.ink).flex_none())
            });
            div()
                .w_full()
                .max_w(css(LIST))
                .flex()
                .flex_col()
                .child(line(say("topSongs"), head, head.max(40.0), 600.0, t.ink).mb(tw(8.0)))
                .child(div().flex().flex_col().gap(tw(3.0)).children(songs))
        }
        Slide::TopArtist { artist, listens, peak_month, peak_month_listens } => {
            let month = words.on(days_from_civil(2000, *peak_month, 1), DateSet::MonthLong);
            let peak = Options::new().text("month", month).count(*peak_month_listens as f64);
            about("person", say("topArtist"), artist.clone(), name, t)
                .child(line(count("plays", *listens), 20.0, 28.0, 400.0, t.ink).mt(tw(6.0)))
                .child(line(with("peakMonth", peak), 16.0, 24.0, 400.0, dim).mt(tw(2.0)))
        }
        Slide::MostActiveDay { date: date_of, listens, top_song } => {
            let detail = Options::new().text("title", top_song.title.as_str()).count(*listens as f64);
            about("calendar_month", say("bestDay"), date(date_of), day, t)
                .child(line(with("dayDetail", detail), 20.0, 28.0, 400.0, t.ink).mt(tw(6.0)))
        }
        Slide::Discovery { song, .. } => about("auto_awesome", say("discovery"), song.title.clone(), name, t)
            .child(line(whose(song, words), 20.0, 28.0, 400.0, faded(t.ink, 0.7)).mt(tw(3.0)))
            .child(line(count("discoveryDetail", song.listens), 16.0, 24.0, 400.0, t.ink).mt(tw(6.0))),
        Slide::LongestStreak { days, start_date, end_date } => {
            let range = Options::new().text("start", date(start_date)).text("end", date(end_date));
            about("local_fire_department", say("streak"), count("streakDays", *days), big, t)
                .child(line(with("streakRange", range), 16.0, 24.0, 400.0, dim).mt(tw(6.0)))
        }
        Slide::Tierlist { song, tierlist_name, tier_name } => {
            let detail = Options::new().text("tier", tier_name.as_str()).text("tierlist", tierlist_name.as_str());
            about("leaderboard", say("tierlist"), song.title.clone(), name, t)
                .child(line(with("tierlistDetail", detail), 20.0, 28.0, 400.0, t.ink).mt(tw(6.0)))
        }
        Slide::EloClimber { song, rating_gain, duels } => {
            let detail = Options::new().text("gain", words.number(*rating_gain)).count(*duels as f64);
            about("trending_up", say("climber"), song.title.clone(), name, t)
                .child(line(with("climberDetail", detail), 20.0, 28.0, 400.0, t.ink).mt(tw(6.0)))
        }
    }
}

fn whose(song: &SongCount, words: &Words) -> SharedString {
    if song.artists.is_empty() { words.t("statsPage.recap.unknownArtist") } else { song.artists.join(", ").into() }
}
