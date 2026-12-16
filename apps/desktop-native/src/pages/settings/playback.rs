//! `AudioPlaybackSettings.tsx`: what the player shows and saves, how Smart Shuffle chooses, and the
//! speed everything plays at.

use gpui_kit::*;
use nemora_app::json::Json;
use nemora_i18n::Options;

use super::jobs::{Job, aside};
use super::saved::Setting::{self, Not, Own};
use super::simple::{choices, one};
use super::{Saved, check_with, description, rows};
use crate::css::{css, tw};
use crate::primitives::{Button, Rich, Slider, tabular, text, tracked};
use crate::theme::Tokens;
use crate::words::Words;

/// How much Smart Shuffle goes by what it knows, until the user says otherwise.
const SMART_PART: f64 = 0.6;
/// The speeds the player has, and how finely one is chosen.
const RATES: (f64, f64) = (0.25, 4.0);
const RATE_STEP: f64 = 0.05;
/// How far the wheel moves the seek bar, in seconds, and until the user says otherwise.
const SEEK_STEPS: [&str; 6] = ["1", "2.5", "5", "10", "15", "20"];
const SEEK_STEP: &str = "5";

/// A part of Smart Shuffle, its words, and whether what has not played is ordered anew after it.
struct Part {
    setting: Setting,
    words: &'static str,
    reorders: bool,
}

const fn part(setting: Setting, words: &'static str, reorders: bool) -> Part {
    Part { setting, words, reorders }
}

const SKIP_AWARE: Setting = Not("isSkipAwareDisabled");
const ENERGY_FLOW: Setting = Own("isEnergyFlowEnabled");

/// Those that are on at first are kept as "disabled", so that a profile without them has them on.
const PARTS: [(&str, &[Part]); 6] = [
    (
        "groupExplain",
        &[
            part(Not("isShuffleReasonsHidden"), "showReasons", false),
            part(Not("isShuffleSteeringHidden"), "steeringActions", false),
            part(SKIP_AWARE, "skipAware", true),
            part(Own("isSessionFiltersEnabled"), "sessionFilters", true),
            part(Not("isTasteMapHidden"), "tasteMap", false),
        ],
    ),
    (
        "groupLearning",
        &[
            part(Not("isListeningLearningDisabled"), "learn", true),
            part(Not("isAdaptiveShuffleDisabled"), "adaptive", true),
            part(Not("isImplicitDuelsDisabled"), "implicitDuels", true),
        ],
    ),
    (
        "groupVariety",
        &[
            part(Not("isFreshnessByDaysDisabled"), "freshnessByDays", true),
            part(Not("isFairRotationDisabled"), "fairRotation", true),
            part(Own("isArtistFatigueEnabled"), "artistFatigue", true),
        ],
    ),
    (
        "groupMemory",
        &[
            part(Not("isForgottenFavouritesDisabled"), "forgottenFavourites", true),
            part(Own("isFavouriteMomentsEnabled"), "favouriteMoments", false),
        ],
    ),
    (
        "groupContext",
        &[
            part(Own("isNightShuffleEnabled"), "night", true),
            part(ENERGY_FLOW, "energyFlow", true),
            part(Own("isFollowTasteMapEnabled"), "followMap", true),
        ],
    ),
    ("groupDuels", &[part(Not("isTeachingDuelsDisabled"), "teachingDuels", false)]),
];

/// What came after 3.0's shuffle: on at first (kept as "disabled"), and only when asked for.
const NEW_AT_FIRST: [&str; 7] = [
    "isListeningLearningDisabled",
    "isAdaptiveShuffleDisabled",
    "isImplicitDuelsDisabled",
    "isFreshnessByDaysDisabled",
    "isFairRotationDisabled",
    "isForgottenFavouritesDisabled",
    "isTeachingDuelsDisabled",
];
const NEW_WHEN_ASKED: [&str; 5] = [
    "isArtistFatigueEnabled",
    "isFavouriteMomentsEnabled",
    "isNightShuffleEnabled",
    "isEnergyFlowEnabled",
    "isFollowTasteMapEnabled",
];

impl Saved {
    /// Smart Shuffle as it was in 3.0, without every new part; or with those that are on at first.
    fn shuffle_as(&mut self, is_classic: bool, cx: &mut Context<Self>) {
        let Some(live) = self.parts().live(cx) else { return };
        let at_first = NEW_AT_FIRST.iter().map(|key| (*key, is_classic));
        live.prefer_all(at_first.chain(NEW_WHEN_ASKED.iter().map(|key| (*key, false))).collect(), true);
        self.run_job(Job::Energy, false, cx);
    }

    fn turn_part(&mut self, part: &Part, is_on: bool, cx: &mut Context<Self>) {
        let Some(live) = self.parts().live(cx) else { return };
        live.prefer_all(part.setting.kept(is_on).into_iter().collect(), part.reorders);
        if part.setting == ENERGY_FLOW {
            self.run_job(Job::Energy, is_on, cx);
        }
    }

    fn play_at(&self, rate: f64, cx: &mut Context<Self>) {
        self.parts().deck.clone().update(cx, |deck, cx| deck.set_rate(rate, cx));
    }
}

pub fn body(saved: &Entity<Saved>, _: &mut Window, cx: &mut App) -> Div {
    let t = cx.global::<Tokens>().clone();
    let remaining = ("settingsPage.showRemainingSongDurationDescription", "settingsPage.showRemainingSongDuration");
    let in_file = ("settingsPage.soundInFileDescription", "settingsPage.soundInFile");
    rows(
        &t,
        [
            one(Own("showSongRemainingTime"), remaining.0, remaining.1, saved, cx),
            one(Not("isSoundInFileDisabled"), in_file.0, in_file.1, saved, cx),
            smart_part(saved, &t, cx),
            smart_shuffle(saved, &t, cx),
            rate(saved, &t, cx),
            seek_step(saved, &t, cx),
        ],
    )
}

/// A slider in half of the row between its smallest and its greatest, under what it stands at.
fn ranged(now: String, [least, most]: [&'static str; 2], slider: Slider, t: &Tokens) -> Div {
    let end = |words| text(words, 14.0, 20.0, 400.0, t.ink).flex_none();
    let line = div()
        .flex()
        .w_full()
        .items_center()
        .pl(tw(2.0))
        .child(end(least))
        .child(div().flex_1().min_w_0().mx(tw(4.0)).child(slider.ink(t.echo).always_with_thumb()))
        .child(end(most));
    div()
        .flex()
        .flex_none()
        .w(relative(0.5))
        .min_w(css(120.0))
        .flex_col()
        .items_center()
        .child(tabular(text(now, 16.0, 24.0, 500.0, t.ink)))
        .child(line)
}

fn smart_part(saved: &Entity<Saved>, t: &Tokens, cx: &App) -> Div {
    let words = cx.global::<Words>();
    let part = saved.read(cx).settings().number("tierShuffleIntensity").unwrap_or(SMART_PART);
    let percent = (part * 100.0).round();
    let (smart, random) = (words.t("settingsPage.tierShuffleSmart"), words.t("settingsPage.tierShuffleRandom"));
    let keep = {
        let saved = saved.clone();
        move |place: f32, _: &mut Window, cx: &mut App| {
            let part = (f64::from(place) * 20.0).round() / 20.0;
            saved.update(cx, |saved, cx| saved.choose("tierShuffleIntensity", Json::Number(part), cx));
        }
    };
    let slider = Slider::new("tierShuffleIntensity", part as f32).step(0.05).on_input(keep.clone()).on_commit(keep);
    let now = format!("{percent}% {smart} / {}% {random}", 100.0 - percent);
    div()
        .child(description(words.t("settingsPage.tierShuffleIntensityDescription"), t))
        .child(div().mt(tw(6.0)).flex().child(ranged(now, ["0", "100"], slider, t)))
}

fn smart_shuffle(saved: &Entity<Saved>, t: &Tokens, cx: &App) -> Div {
    let words = cx.global::<Words>();
    let about = Rich::new("smart-shuffle", 13.5, 18.0)
        .dim()
        .strong(&words.t("smartShuffle.settings"))
        .plain(&format!(". {}", words.t("smartShuffle.settingsDescription")));
    let preset = |name: &'static str, is_classic| {
        let saved = saved.clone();
        Button::new(name)
            .label(words.t(&format!("smartShuffle.{name}")))
            .label_size(14.0)
            .tooltip(words.t(&format!("smartShuffle.{name}Description")))
            .on_click(move |_, _, cx| saved.update(cx, |saved, cx| saved.shuffle_as(is_classic, cx)))
    };
    let presets = [preset("recommended", false), preset("classic", true)];
    let groups = PARTS.iter().map(|(group, parts)| {
        let title = words.t(&format!("smartShuffle.{group}")).to_uppercase();
        div()
            .mt(tw(5.0))
            .child(tracked(text(title, 12.0, 16.0, 600.0, t.ink_dim), 0.025))
            .children(parts.iter().map(|part| smart_row(part, saved, t, cx)))
    });
    div().child(about).child(div().mt(tw(3.0)).flex().gap(tw(2.0)).children(presets)).children(groups)
}

/// A part of Smart Shuffle: its box, what it does, and what there is to tell of it.
fn smart_row(part: &'static Part, saved: &Entity<Saved>, t: &Tokens, cx: &App) -> Div {
    let words = cx.global::<Words>();
    let label = format!("smartShuffle.{}", part.words);
    let told = match part.setting {
        SKIP_AWARE => Some(skips(saved, t, cx)),
        ENERGY_FLOW if saved.read(cx).is_on(ENERGY_FLOW) => energy(saved, t, cx),
        _ => None,
    };
    let check = check_with(saved, part.setting, &label, cx, move |saved, is_on, cx| saved.turn_part(part, is_on, cx));
    let about = description(words.t(&format!("{label}Description")), t);
    div().mt(tw(2.0)).child(check).child(about.ml(tw(8.0))).children(told)
}

/// How skips are read, and those of the last week.
fn skips(saved: &Entity<Saved>, t: &Tokens, cx: &App) -> Div {
    let words = cx.global::<Words>();
    let counts = saved.read(cx).skips.filter(|(counted, ignored)| counted + ignored > 0).map(|(counted, ignored)| {
        let options = Options::new().text("counted", counted.to_string()).text("ignored", ignored.to_string());
        div().child(words.with("smartShuffle.skipContextCount", &options))
    });
    aside(t).child(div().child(words.t("smartShuffle.skipContext"))).children(counts)
}

/// How many songs the energy is known of.
fn energy(saved: &Entity<Saved>, t: &Tokens, cx: &App) -> Option<Div> {
    let progress = saved.read(cx).job(Job::Energy).filter(|progress| progress.total > 0)?;
    let key = if progress.is_running { "smartShuffle.energyRunning" } else { "smartShuffle.energyProgress" };
    let options = Options::new().text("analysed", progress.done.to_string()).text("total", progress.total.to_string());
    Some(aside(t).child(cx.global::<Words>().with(key, &options)))
}

fn rate(saved: &Entity<Saved>, t: &Tokens, cx: &App) -> Div {
    let words = cx.global::<Words>();
    let rate = saved.read(cx).rate();
    let (least, most) = RATES;
    let keep = {
        let saved = saved.clone();
        move |place: f32, _: &mut Window, cx: &mut App| {
            let steps = (f64::from(place) * (most - least) / RATE_STEP).round();
            saved.update(cx, |saved, cx| saved.play_at(least + steps * RATE_STEP, cx));
        }
    };
    let slider = Slider::new("playbackRate", ((rate - least) / (most - least)) as f32)
        .step((RATE_STEP / (most - least)) as f32)
        .on_input(keep.clone())
        .on_commit(keep);
    let reset = {
        let saved = saved.clone();
        Button::new("resetPlaybackRate")
            .label(words.t("settingsPage.resetPlaybackRate"))
            .icon("restart_alt")
            .disabled(rate == 1.0)
            .on_click(move |_, _, cx| saved.update(cx, |saved, cx| saved.play_at(1.0, cx)))
    };
    let now = format!("{}: {rate} x", words.t("settingsPage.playbackRate"));
    let line = div()
        .mt(tw(6.0))
        .flex()
        .items_center()
        .child(ranged(now, ["0.25x", "4x"], slider, t))
        .child(div().flex_none().ml(tw(6.0)).mr(tw(4.0)).child(reset));
    div().child(description(words.t("settingsPage.changePlaybackRate"), t)).child(line)
}

fn seek_step(saved: &Entity<Saved>, t: &Tokens, cx: &App) -> Div {
    let words = cx.global::<Words>();
    let all = SEEK_STEPS.map(|step| {
        let unit = words.t(if step == "1" { "settingsPage.second" } else { "settingsPage.second_other" });
        (format!("{step} {unit}").into(), step)
    });
    let now = saved.read(cx).settings().number("seekbarScrollInterval").map(|step| step.to_string());
    let now = SEEK_STEPS.into_iter().find(|step| Some(*step) == now.as_deref()).unwrap_or(SEEK_STEP);
    let chip = choices("seekbarScrollInterval", all.into(), now, saved, |saved, step, cx| {
        let step = step.parse().expect("a number of seconds");
        saved.choose("seekbarScrollInterval", Json::Number(step), cx);
    });
    description(words.t("settingsPage.seekbarScrollInterval"), t).child(chip.mt(tw(4.0)))
}
