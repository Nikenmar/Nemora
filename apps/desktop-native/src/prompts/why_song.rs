//! `WhyThisSongPrompt.tsx`: every part of the song's Smart Shuffle weight as a bar, and its reasons
//! in words. Parts that do not apply (duels before there are enough of them) are left out.

use gpui_kit::*;
use nemora_app::smart_shuffle::{ReasonKind, reasons_of};
use nemora_core::shuffle::Explanation;
use nemora_i18n::{Options, Value};

use crate::css::{css, tw};
use crate::layers::{Prompt, Prompts};
use crate::parts::Parts;
use crate::primitives::{tabular, text};
use crate::theme::Tokens;
use crate::words::Words;

/// The reasons that are told, the strongest first.
const REASONS: usize = 3;

/// Asks about the song and shows the answer.
pub fn open(song: String, title: String, parts: &Parts, window: &mut Window, cx: &mut App) {
    let prompt = prompt(song, title, parts, cx);
    Prompts::show(prompt, window, cx);
}

pub fn prompt(song: String, title: String, parts: &Parts, cx: &mut App) -> Prompt {
    let asked = parts.deck.read(cx).explain(vec![song.clone()]);
    let view = cx.new(|cx| {
        cx.spawn(async move |view, cx| {
            let found = asked.recv().await.ok().and_then(|mut found| found.remove(&song));
            let _ = view.update(cx, |view: &mut WhySong, cx| {
                view.found = Some(found);
                cx.notify();
            });
        })
        .detach();
        WhySong { title, found: None }
    });
    Prompt::new(move |_, _| view.clone()).width(544.0)
}

struct WhySong {
    title: String,
    /// Nothing until the core has answered; nothing inside when it knows nothing of the song.
    found: Option<Option<Explanation>>,
}

/// A reason as the user reads it.
pub fn said(reason: &ReasonKind, words: &Words) -> SharedString {
    let number = |name: &str, value: i64| Options::new().with(name, Value::Number(value as f64));
    let options = match reason {
        ReasonKind::Tier { tier, tierlist } => Options::new().text("tier", tier).text("tierlist", tierlist),
        ReasonKind::Duels { percent } => number("percent", *percent),
        ReasonKind::Listens { count } | ReasonKind::OwnPicks { count } => Options::new().count(*count as f64),
        ReasonKind::NotHeard { weeks } => number("weeks", *weeks),
        _ => Options::new(),
    };
    words.with(&format!("smartShuffle.reasons.{}", reason.name()), &options)
}

/// The parts of the weight by their names in `smartShuffle.parts`, each 0 to 1.
fn parts_of(e: &Explanation) -> impl Iterator<Item = (&'static str, f64)> {
    [
        ("tier", Some(e.tier)),
        ("artist", Some(e.artist)),
        ("elo", e.elo),
        ("listens", Some(e.listens)),
        ("engagement", e.engagement),
        ("confidence", e.confidence),
        ("freshness", Some(e.freshness)),
        ("skip", Some(e.skip)),
        ("weight", Some(e.weight)),
    ]
    .into_iter()
    .filter_map(|(name, value)| Some((name, value?)))
}

impl Render for WhySong {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (t, words) = (cx.global::<Tokens>(), cx.global::<Words>());
        let title = words.with("smartShuffle.whyTitle", &Options::new().text("title", &self.title));
        let small = |words: SharedString| text(words, 12.0, 16.0, 400.0, t.ink_dim).whitespace_normal();
        let view = div()
            .debug_selector(|| "why-song".into())
            .w_full()
            .child(text(title, 20.0, 26.0, 600.0, t.ink).whitespace_normal().mt(tw(1.0)).mb(tw(2.0)).pr(tw(4.0)))
            .child(small(words.t("smartShuffle.whyDescription")).mb(tw(6.0)));
        let explanation = match &self.found {
            None => return view,
            Some(None) => return view.child(small(words.t("smartShuffle.reasons.plain"))),
            Some(Some(explanation)) => explanation,
        };
        let reasons = reasons_of(explanation, nemora_core::time::now_ms());
        let chips = reasons.iter().take(REASONS).map(|reason| {
            text(said(&reason.kind, words), 12.0, 16.0, 400.0, t.ink)
                .rounded_full()
                .bg(t.accent_soft)
                .px(tw(3.0))
                .py(tw(1.0))
        });
        let chips = (!reasons.is_empty()).then(|| div().mb(tw(6.0)).flex().flex_wrap().gap(tw(2.0)).children(chips));
        let lines = parts_of(explanation).map(|(name, value)| {
            let is_whole = name == "weight";
            let (ink, fill, weight) = if is_whole { (t.ink, t.echo, 600.0) } else { (t.ink_dim, t.ink_dim, 400.0) };
            let share = (value.clamp(0.0, 1.0) * 100.0).round() as f32 / 100.0;
            let name = text(words.t(&format!("smartShuffle.parts.{name}")), 12.0, 16.0, weight, ink);
            let number = tabular(text(format!("{:.0}", (value * 100.0).round()), 11.5, 14.0, 400.0, t.ink_faint));
            div()
                .flex()
                .items_center()
                .gap(tw(3.0))
                .child(name.flex_none().w(css(144.0)).whitespace_normal())
                .child(
                    div()
                        .flex_1()
                        .h(tw(1.5))
                        .rounded_full()
                        .bg(t.line)
                        .child(div().h_full().w(relative(share)).rounded_full().bg(fill)),
                )
                .child(number.flex_none().w(css(40.0)).flex().justify_end())
        });
        view.children(chips).child(div().flex().flex_col().gap(tw(2.5)).children(lines))
    }
}
