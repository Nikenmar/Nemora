//! A few sentences that read the history, above the figures (`Insights.tsx`). Each is there only when
//! the history supports it.

use gpui_kit::*;
use nemora_core::insights::Insight;
use nemora_i18n::{Options, Value};

use super::{CARDS, SECTIONS, StatsPage, TILE, section};
use crate::css::{css, tw};
use crate::navigation::Page;
use crate::player::{Press, Source};
use crate::primitives::{Button, icon, text};
use crate::stats::named_in;
use crate::theme::Tokens;
use crate::words::Words;

/// The narrowest a card gets (`15rem`).
const LEAST: f32 = 240.0;

/// What a card says and what it is for.
struct Told {
    icon: &'static str,
    title: SharedString,
    detail: Option<SharedString>,
    action: Option<Button>,
}

impl StatsPage {
    pub(super) fn told(&self, width: Pixels, t: &Tokens, words: &Words) -> Option<Div> {
        let told = &self.insights.told;
        if told.is_empty() {
            return None;
        }
        // One row shared evenly, whatever their number, and more of them in a narrow window.
        let fitting = ((width + tw(CARDS)) / (css(LEAST) + tw(CARDS))).floor() as usize;
        let columns = fitting.clamp(1, told.len()) as u16;
        let cards = told.iter().map(|insight| card(self.tell(insight, words), t));
        Some(
            div()
                .mb(tw(SECTIONS))
                .child(section(&words.t("insights.title"), t))
                .child(div().grid().grid_cols(columns).gap(tw(CARDS)).children(cards)),
        )
    }

    fn tell(&self, insight: &Insight, words: &Words) -> Told {
        match insight {
            Insight::Week { heard_ms, before_ms, songs, songs_before, first_time } => {
                let title = Options::new().text("time", length(*heard_ms)).count(*songs as f64);
                let detail = Options::new().text("before", length(*before_ms));
                let detail = detail.with("first", number(*first_time)).with("songsBefore", number(*songs_before));
                Told {
                    icon: if heard_ms >= before_ms { "trending_up" } else { "trending_down" },
                    title: words.with("insights.week", &title),
                    detail: Some(words.with("insights.weekDetail", &detail)),
                    action: None,
                }
            }
            Insight::OutOfRotation { songs, .. } => Told {
                icon: "history",
                title: words.count("insights.outOfRotation", songs.len()),
                detail: self.names(insight),
                action: Some(self.play("insight-rotation", songs, words)),
            },
            Insight::Rising { songs, .. } => Told {
                icon: "north_east",
                title: words.count("insights.rising", songs.len()),
                detail: self.names(insight),
                action: Some(self.play("insight-rising", songs, words)),
            },
            Insight::Islands { grew, faded } => {
                type Island = (usize, String, i64, i64);
                let say = |key: &str, (_, name, now, before): &Island| {
                    let options = Options::new().text("name", name.as_str());
                    words
                        .with(key, &options.with("now", number(*now as usize)).with("before", number(*before as usize)))
                };
                let faded = faded.as_ref().map(|island| say("insights.islandFaded", island));
                let (title, detail) = match grew.as_ref().map(|island| say("insights.islandGrew", island)) {
                    Some(grew) => (grew, faded),
                    None => (faded.unwrap_or_default(), None),
                };
                let parts = self.parts.clone();
                let open = Button::new("insight-map").label(words.t("insights.openMap")).icon("explore");
                let open = open.label_size(14.0).on_click(move |_, _, cx| parts.open(Page::TasteMap, cx));
                Told { icon: "explore", title, detail, action: Some(open) }
            }
            Insight::Hours { from, to, share, plays } => {
                let hour = |hour: u32| format!("{hour:02}:00");
                let title = Options::new().text("from", hour(*from)).text("to", hour(*to));
                let share = (share * 100.0).round() as usize;
                let detail = Options::new().with("share", number(share)).with("plays", number(*plays));
                Told {
                    icon: "schedule",
                    title: words.with("insights.hours", &title),
                    detail: Some(words.with("insights.hoursDetail", &detail)),
                    action: None,
                }
            }
        }
    }

    /// The titles of the first songs an insight is about.
    fn names(&self, insight: &Insight) -> Option<SharedString> {
        let titles: Vec<&str> =
            named_in(insight).iter().filter_map(|song| self.insights.titles.get(song)).map(AsRef::as_ref).collect();
        (!titles.is_empty()).then(|| titles.join(", ").into())
    }

    fn play(&self, id: &'static str, songs: &[String], words: &Words) -> Button {
        let (list, deck) = (songs.to_vec(), self.parts.deck.clone());
        Button::new(id).label(words.t("insights.playThem")).icon("play_arrow").label_size(14.0).on_click(
            move |_, _, cx| {
                deck.read(cx).press(Press::List { list: list.clone(), is_shuffled: false, from: Source::SONGS });
            },
        )
    }
}

fn card(told: Told, t: &Tokens) -> Div {
    let detail = told
        .detail
        .map(|detail| text(detail, 12.0, 16.0, 400.0, t.ink_dim).whitespace_normal().line_clamp(2).text_ellipsis());
    div()
        .min_w_0()
        .flex()
        .flex_col()
        .gap(tw(2.0))
        .rounded(css(TILE))
        .border(px(2.0))
        .border_color(t.surface_2)
        .p(tw(4.0))
        .child(icon(told.icon, 22.0, false, t.accent))
        .child(text(told.title, 13.5, 18.5625, 600.0, t.ink).whitespace_normal())
        .children(detail)
        .children(told.action.map(|action| div().mt_auto().pt(tw(1.0)).flex().child(action)))
}

fn number(value: usize) -> Value {
    Value::Number(value as f64)
}

/// A length of listening: "2 h 19 min".
fn length(ms: i64) -> String {
    let minutes = (ms as f64 / 60_000.0).round() as i64;
    if minutes >= 60 { format!("{} h {} min", minutes / 60, minutes % 60) } else { format!("{minutes} min") }
}
