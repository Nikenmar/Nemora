//! The duel (`EloDuel/EloDuelPrompt.tsx`): two songs, and the user picks the better one. What they
//! pick rates the songs, one duel after another or in the matches of a tournament.

use std::path::Path;
use std::time::Duration;

use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use nemora_shell::native::Native;
use nemora_shell::{Host, duels as core};

use super::sampler::Sampler;
use super::{Key, Leave, header, key, window_buttons};
use crate::css::{css, tw};
use crate::duels::{self, Bracket, Contender, Pair};
use crate::parts::Parts;
use crate::player::Dealt;
use crate::primitives::scrollbar::{self, scrollbar as bar};
use crate::primitives::{Button, Segmented, Size, Variant, tabular, text, tracked};
use crate::shelf;
use crate::theme::Tokens;
use crate::words::Words;

mod bracket;
mod card;

use card::Outcome;

/// Duels in a series.
const SERIES: usize = 10;
/// How long the outcome is shown before the next duel.
const OUTCOME: Duration = Duration::from_secs(1);
/// The covers, `max-w-[15rem]`.
const COVER: f32 = 240.0;

/// `w-[min(50rem,94vw)]`.
pub fn width(window: &Window) -> Pixels {
    css(800.0).min(window.viewport_size().width * 0.94)
}

/// The side of a song's cover in the pixels of the screen.
pub fn cover_side(window: &Window) -> u32 {
    (f32::from(css(COVER)) * window.scale_factor()).round() as u32
}

/// The next duel, with covers of this side.
pub fn deal(parts: &Parts, side: u32, cx: &App) -> Task<Result<Option<Dealt>, String>> {
    if let Some(live) = parts.live(cx) {
        return live.next_duel(side, cx);
    }
    let pair = parts.shelf.read(cx).store().read(|reader| duels::draw(reader, None, false));
    Task::ready(pair.map(|pair| pair.map(|pair| (pair, [None, None]))))
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Phase {
    Voting,
    /// The answer is being written, or the next duel looked for.
    Busy,
    Over {
        outcome: Outcome,
        /// The next duel could not be found: the user asks for it.
        has_failed: bool,
    },
}

/// Why a duel is left undecided.
#[derive(Debug, Clone, Copy)]
struct Skip {
    reason: &'static str,
    icon: &'static str,
    words: &'static str,
    hint: &'static str,
}

const SKIPS: [Skip; 3] = [
    Skip { reason: "tooClose", icon: "balance", words: "eloDuels.tooClose", hint: "eloDuels.tooCloseHint" },
    Skip {
        reason: "tooDifferent",
        icon: "call_split",
        words: "eloDuels.tooDifferent",
        hint: "eloDuels.tooDifferentHint",
    },
    Skip { reason: CANT_DECIDE, icon: "help", words: "eloDuels.cantDecide", hint: "eloDuels.cantDecideHint" },
];
const CANT_DECIDE: &str = "cantDecide";

pub struct Duel {
    parts: Parts,
    sampler: Entity<Sampler>,
    cover_side: u32,
    pair: Pair,
    phase: Phase,
    /// How many duels of a series are played, while one goes on.
    series: Option<usize>,
    is_tournament: bool,
    bracket: Bracket,
    /// A tournament is being begun, or its match written.
    is_busy: bool,
    /// The key of the words of what went wrong with the tournament.
    failed: Option<&'static str>,
    /// The song heard.
    heard: Option<String>,
    waiting: usize,
    cards: [FocusHandle; 2],
    scroll: ScrollHandle,
    rounds: ScrollHandle,
    _next: Task<()>,
    _reading: Task<()>,
}

impl EventEmitter<Leave> for Duel {}

impl Duel {
    pub fn new(dealt: Dealt, parts: Parts, cover_side: u32, cx: &mut Context<Self>) -> Self {
        let sampler = cx.new(|cx| Sampler::new(parts.deck.clone(), cx));
        cx.observe(&sampler, |duel, sampler, cx| {
            let heard = sampler.read(cx).heard().map(str::to_owned);
            if duel.heard != heard {
                duel.heard = heard;
                cx.notify();
            }
        })
        .detach();
        let waiting = parts.deck.read(cx).bar().settings.waiting_duels;
        cx.observe(&parts.deck, |duel, deck, cx| {
            let waiting = deck.read(cx).bar().settings.waiting_duels;
            if std::mem::replace(&mut duel.waiting, waiting) != waiting {
                cx.notify();
            }
        })
        .detach();
        let mut duel = Self {
            sampler,
            cover_side,
            pair: dealt.0.clone(),
            phase: Phase::Voting,
            series: None,
            is_tournament: false,
            bracket: Bracket::default(),
            is_busy: false,
            failed: None,
            heard: None,
            waiting,
            cards: [0, 1].map(|_| cx.focus_handle().tab_stop(true)),
            scroll: ScrollHandle::new(),
            rounds: ScrollHandle::new(),
            parts,
            _next: Task::ready(()),
            _reading: Task::ready(()),
        };
        duel.lay_out(dealt);
        duel
    }

    pub fn sampler(&self) -> &Entity<Sampler> {
        &self.sampler
    }

    /// The two songs to choose from.
    pub fn pair(&self) -> &Pair {
        &self.pair
    }

    pub fn is_voting(&self) -> bool {
        self.phase == Phase::Voting
    }

    pub fn bracket(&self) -> &Bracket {
        &self.bracket
    }

    /// Nothing is heard here any longer.
    pub fn hush(&self, cx: &mut Context<Self>) {
        self.sampler.update(cx, |sampler, cx| sampler.stop(cx));
    }

    fn lay_out(&mut self, (pair, covers): Dealt) {
        for (song, cover) in pair.sides.iter().zip(covers) {
            if let (Some(file), Some(cover)) = (&song.cover, cover) {
                self.parts.covers.keep(file, self.cover_side, cover);
            }
        }
        (self.pair, self.phase) = (pair, Phase::Voting);
    }

    /// The songs on the cards: those of the duel, or of the match to play now.
    fn sides(&self) -> Option<[&Contender; 2]> {
        if !self.is_tournament {
            let [left, right] = &self.pair.sides;
            return Some([left, right]);
        }
        let now = self.bracket.now.as_ref()?;
        let song = |id: &Option<String>| id.as_ref().and_then(|id| self.bracket.songs.get(id));
        Some([song(&now.song_a)?, song(&now.song_b)?])
    }

    /// Whether the cards answer.
    fn is_open(&self) -> bool {
        if self.is_tournament { !self.is_busy } else { self.phase == Phase::Voting }
    }

    fn pick(&mut self, side: usize, cx: &mut Context<Self>) {
        if !self.is_open() {
            return;
        }
        if self.is_tournament {
            return self.play_match(side, cx);
        }
        self.hush(cx);
        self.phase = Phase::Busy;
        cx.notify();
        let [left, right] = [0, 1].map(|side: usize| self.pair.sides[side].id.clone());
        let winner = if side == 0 { left.clone() } else { right.clone() };
        let (duel, around) = (cx.weak_entity(), self.pair.around.clone());
        self.parts.work(
            "a duel",
            cx,
            move |host| core::duel_submit(host.clone(), host.app(), left, right, winner),
            move |done, parts, cx| {
                if done.is_ok() {
                    use_up(around, parts, cx);
                }
                let deltas = done.map(|done| ["deltaA", "deltaB"].map(|delta| done[delta].as_f64().unwrap_or(0.0)));
                let _ = duel.update(cx, |duel, cx| duel.picked(side, deltas, cx));
            },
        );
    }

    fn picked(&mut self, winner: usize, deltas: Result<[f64; 2], String>, cx: &mut Context<Self>) {
        cx.notify();
        let Ok(deltas) = deltas else { return self.phase = Phase::Voting };
        self.phase = Phase::Over { outcome: Outcome { winner, deltas }, has_failed: false };
        self.series = self.series.map(|done| done + 1);
        self._next = cx.spawn(async move |duel, cx| {
            cx.background_executor().timer(OUTCOME).await;
            let _ = duel.update(cx, Self::next);
        });
    }

    fn skip(&mut self, reason: &'static str, cx: &mut Context<Self>) {
        if self.phase != Phase::Voting {
            return;
        }
        self.hush(cx);
        self.phase = Phase::Busy;
        cx.notify();
        let [left, right] = [0, 1].map(|side: usize| self.pair.sides[side].id.clone());
        let (duel, around) = (cx.weak_entity(), self.pair.around.clone());
        self.parts.work(
            "a duel skipped",
            cx,
            move |host| core::duel_skip(host.app(), left, right, Some(reason.to_owned())),
            move |_, parts, cx| {
                use_up(around, parts, cx);
                let _ = duel.update(cx, |duel, cx| {
                    duel.series = duel.series.map(|done| done + 1);
                    duel.next(cx);
                });
            },
        );
    }

    /// On to the next duel. The outcome stays in sight until its songs are there.
    fn next(&mut self, cx: &mut Context<Self>) {
        let dealing = deal(&self.parts, self.cover_side, cx);
        self._next = cx.spawn(async move |duel, cx| {
            let dealt = dealing.await;
            let _ = duel.update(cx, |duel, cx| duel.dealt(dealt, cx));
        });
    }

    fn dealt(&mut self, dealt: Result<Option<Dealt>, String>, cx: &mut Context<Self>) {
        cx.notify();
        match dealt {
            Ok(Some(dealt)) => self.lay_out(dealt),
            Ok(None) => cx.emit(Leave::Close),
            Err(error) => {
                log::warn!("the next duel: {error}");
                self.phase = match self.phase {
                    Phase::Over { outcome, .. } => Phase::Over { outcome, has_failed: true },
                    _ => Phase::Voting,
                };
            }
        }
    }

    /// Plays the song on this card, or stops it.
    fn toggle(&mut self, side: usize, cx: &mut Context<Self>) {
        let Some(song) = self.sides().filter(|_| self.is_open()).map(|sides| sides[side].clone()) else { return };
        self.sampler.update(cx, |sampler, cx| sampler.toggle(&song.id, song.path, song.seconds, cx));
    }

    /// The side Space plays: the other one after the one heard.
    fn next_heard(&self) -> usize {
        usize::from(self.sides().is_some_and(|[left, _]| self.heard.as_ref() == Some(&left.id)))
    }

    /// The card that has the keyboard.
    fn card_in_hand(&self, window: &Window) -> Option<usize> {
        self.cards.iter().position(|card| card.is_focused(window))
    }

    /// Whether the keyboard has walked to a card.
    pub fn has_keyboard(&self, window: &Window) -> bool {
        self.card_in_hand(window).is_some()
    }

    /// Does what a key asks for. `false` leaves it to the control that has the keyboard.
    pub fn on_key(&mut self, key: &str, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let on_card = self.card_in_hand(window);
        if on_card.is_none() && window.focused(cx).is_some_and(|focus| focus.tab_stop) {
            return false;
        }
        if self.is_tournament {
            // Space on a match's card plays it, as it does in the duel.
            return match (key, on_card) {
                ("space", Some(side)) => {
                    self.toggle(side, cx);
                    true
                }
                _ => false,
            };
        }
        match (self.phase, key) {
            (Phase::Voting, "left") => self.pick(0, cx),
            (Phase::Voting, "right") => self.pick(1, cx),
            (Phase::Voting, "down") => self.skip(CANT_DECIDE, cx),
            (Phase::Voting, "space") => self.toggle(self.next_heard(), cx),
            (Phase::Over { .. }, "enter") => self.next(cx),
            _ => return false,
        }
        true
    }

    fn show_tournament(&mut self, is_tournament: bool, cx: &mut Context<Self>) {
        if std::mem::replace(&mut self.is_tournament, is_tournament) == is_tournament {
            return;
        }
        self.hush(cx);
        self.scroll = ScrollHandle::new();
        if is_tournament {
            self.read_bracket(cx);
        }
        cx.notify();
    }

    fn read_bracket(&mut self, cx: &mut Context<Self>) {
        let shelf = self.parts.shelf.clone();
        self._reading = shelf::ask(self, &shelf, cx, duels::bracket, |duel, bracket, cx| {
            duel.is_busy = false;
            match bracket {
                Ok(bracket) => duel.bracket = bracket,
                Err(error) => log::warn!("the tournament: {error}"),
            }
            cx.notify();
        });
    }

    fn begin_tournament(&mut self, size: u32, cx: &mut Context<Self>) {
        self.change_bracket("duels.tournament.startFailed", cx, move |host| core::tournament_start(host.app(), size));
    }

    fn play_match(&mut self, side: usize, cx: &mut Context<Self>) {
        let (Some(now), Some(sides)) = (&self.bracket.now, self.sides()) else { return };
        let (id, winner) = (now.id.clone(), sides[side].id.clone());
        self.hush(cx);
        self.change_bracket("duels.tournament.submitFailed", cx, move |host| {
            core::tournament_submit(host.clone(), host.app(), id, winner)
        });
    }

    fn change_bracket<T: Send + 'static>(
        &mut self,
        failed: &'static str,
        cx: &mut Context<Self>,
        work: impl FnOnce(&Native) -> Result<T, String> + Send + 'static,
    ) {
        if self.parts.live(cx).is_none() {
            return;
        }
        (self.is_busy, self.failed) = (true, None);
        cx.notify();
        let duel = cx.weak_entity();
        self.parts.work("the tournament", cx, work, move |done, _, cx| {
            let _ = duel.update(cx, |duel, cx| {
                duel.failed = done.is_err().then_some(failed);
                duel.read_bracket(cx);
            });
        });
    }

    fn head(&self, t: &Tokens, words: &Words, cx: &mut Context<Self>) -> Div {
        let names = ["eloDuels.dockName", "duels.tournament.open"].map(|key| words.t(key));
        let views = Segmented::new("duel-views", names, usize::from(self.is_tournament))
            .icons(["swords", "account_tree"])
            .small()
            .on_pick({
                let duel = cx.weak_entity();
                move |view, _, cx| {
                    let _ = duel.update(cx, |duel, cx| duel.show_tournament(view == 1, cx));
                }
            });
        let leave = |id: &'static str, icon: &'static str, words: SharedString, leave: Leave| {
            Button::new(id).icon(icon).tooltip(words).on_click(cx.listener(move |_, _, _, cx| cx.emit(leave)))
        };
        let buttons = window_buttons([
            leave("game-minimize", "remove", words.t("eloDuels.minimize"), Leave::PutAway),
            leave("game-close", "close", words.t("eloDuels.close"), Leave::Close),
        ]);
        let middle = div().flex_none().flex().items_center().gap(tw(3.0)).child(views).child(buttons);
        if self.is_tournament {
            return header("account_tree", words.t("duels.tournament.title"), None, middle, t);
        }
        let waiting = (self.waiting > 0).then(|| words.count("eloDuels.queuedRemaining", self.waiting));
        header("swords", words.t("eloDuels.dockName"), waiting, middle, t)
    }

    /// How far the series is, or the button that begins one.
    fn series(&self, t: &Tokens, words: &Words, cx: &mut Context<Self>) -> Div {
        let line = div().mb(tw(5.0)).flex().items_center().justify_center();
        let set = |id: &'static str, words: SharedString, series: Option<usize>| {
            let set = cx.listener(move |duel: &mut Self, _: &ClickEvent, _, cx| {
                duel.series = series;
                cx.notify();
            });
            Button::new(id).label(words).variant(Variant::Ghost).size(Size::Small).on_click(set)
        };
        let Some(done) = self.series else {
            let start = words.count("eloDuels.seriesStart", SERIES);
            return line.child(set("duel-series", start, Some(0)).icon("format_list_numbered"));
        };
        let is_over = done >= SERIES;
        let bars = (0..SERIES).map(|at| {
            let fill = if at < done { t.accent } else { t.surface_2 };
            div().h(tw(1.5)).w(tw(5.0)).rounded_full().bg(fill)
        });
        let said = match is_over {
            true => words.count("eloDuels.seriesDone", SERIES),
            false => format!("{done} / {SERIES}").into(),
        };
        let button = match is_over {
            true => set("duel-series", words.t("eloDuels.seriesAgain"), Some(0)),
            false => set("duel-series", words.t("eloDuels.seriesEnd"), None),
        };
        line.gap(tw(2.0))
            .child(div().flex().gap(tw(1.0)).children(bars))
            .child(tabular(text(said, 11.5, 14.0, 400.0, t.ink_faint)))
            .child(button)
    }

    /// The ways out of a duel without a pick. They keep their place while the outcome is shown.
    fn skips(&self, t: &Tokens, words: &Words, cx: &mut Context<Self>) -> Div {
        let place = div().mt(tw(4.0)).flex().flex_col().items_center().justify_center().gap(tw(2.5)).min_h(css(68.0));
        if let Phase::Over { has_failed: true, .. } = self.phase {
            let next = Button::new("duel-next").label(words.t("eloDuels.nextDuel")).icon("bolt");
            let next = next.variant(Variant::Primary).size(Size::Large);
            return place.child(next.on_click(cx.listener(|duel, _, _, cx| duel.next(cx))));
        }
        let is_voting = self.phase == Phase::Voting;
        let buttons = SKIPS.map(|skip| {
            Button::new(skip.words)
                .label(words.t(skip.words))
                .icon(skip.icon)
                .tooltip(words.t(skip.hint))
                .variant(Variant::Outline)
                .disabled(!is_voting)
                .on_click(cx.listener(move |duel, _, _, cx| duel.skip(skip.reason, cx)))
        });
        place.child(
            div()
                .flex()
                .flex_col()
                .items_center()
                .gap(tw(2.5))
                .map(|d| match self.phase {
                    Phase::Voting => d,
                    Phase::Busy => d.opacity(0.5),
                    Phase::Over { .. } => d.invisible(),
                })
                .child(caps(&words.t("eloDuels.skipReasonLabel"), t))
                .child(div().flex().flex_wrap().justify_center().gap(tw(2.0)).children(buttons)),
        )
    }

    fn duel(&self, t: &Tokens, words: &Words, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let outcome = match self.phase {
            Phase::Over { outcome, .. } => Some(outcome),
            _ => None,
        };
        div()
            .flex()
            .flex_col()
            .child(text(words.t("eloDuels.promptTitle"), 20.0, 26.0, 600.0, t.ink).mb(tw(2.0)).text_center())
            .child(self.series(t, words, cx))
            .children(self.versus(outcome, t, window, cx))
            .child(keys(t, words))
            .child(self.skips(t, words, cx))
    }

    fn tournament(&self, t: &Tokens, words: &Words, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let status = self.bracket.state.as_ref().map(|state| state.status.as_str());
        let failed = self.failed.map(|failed| {
            let failed = text(words.t(failed), 12.0, 16.0, 400.0, t.danger).whitespace_normal();
            failed.mb(tw(4.0)).rounded(css(12.0)).bg(t.danger_soft).px(tw(4.0)).py(tw(3.0))
        });
        let setup = (status != Some("active")).then(|| self.setup(t, words, cx));
        let now = self.bracket.now.as_ref().filter(|_| status == Some("active")).and_then(|now| {
            let round = |place: u32| nemora_i18n::Value::Number(f64::from(place + 1));
            let options =
                nemora_i18n::Options::new().with("round", round(now.round)).with("match", round(now.position));
            let name = caps(&words.with("duels.tournament.currentMatch", &options), t);
            let cards = self.versus(None, t, window, cx)?;
            Some(div().flex().flex_col().child(name.mb(tw(4.0)).text_center()).child(cards))
        });
        let subtitle = text(words.t("duels.tournament.subtitle"), 13.5, 18.0, 400.0, t.ink_dim);
        div()
            .flex()
            .flex_col()
            .child(subtitle.whitespace_normal().mb(tw(5.0)).max_w(css(596.0)))
            .children(failed)
            .children(setup)
            .children(now)
            .children(self.rounds(t, words, cx))
    }
}

impl Render for Duel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (t, words) = (cx.global::<Tokens>().clone(), cx.global::<Words>().clone());
        let head = self.head(&t, &words, cx);
        let body = match self.is_tournament {
            true => self.tournament(&t, &words, window, cx),
            false => self.duel(&t, &words, window, cx),
        };
        // The scrollbar takes its width of what does not fit.
        let is_long = self.scroll.max_offset().y >= scrollbar::LEAST;
        let body = div()
            .id("game-content")
            .min_h_0()
            .pl(tw(8.0))
            .pr(tw(8.0) + if is_long { css(scrollbar::WIDTH) } else { px(0.0) })
            .pb(tw(7.0))
            .pt(tw(6.0))
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .child(body);
        let body = div().relative().flex().flex_col().min_h_0().child(body).child(bar("game-scroll", &self.scroll, cx));
        div().flex().flex_col().min_h_0().child(head).child(body)
    }
}

/// The duel of this song is played, if one was earned for it.
fn use_up(song: Option<String>, parts: &Parts, cx: &App) {
    if let (Some(song), Some(live)) = (song, parts.live(cx)) {
        live.duel_is_over(song);
    }
}

/// `text-micro font-semibold uppercase tracking-wide text-ink-faint`.
fn caps(words: &str, t: &Tokens) -> Div {
    tracked(text(words.to_uppercase(), 11.5, 14.0, 600.0, t.ink_faint), 0.025)
}

/// The keys of the duel, but for those under the cards.
fn keys(t: &Tokens, words: &Words) -> Div {
    let named = [
        (Key::Named("Space"), "eloDuels.keyPreview"),
        (Key::Icon("keyboard_arrow_down"), "eloDuels.cantDecide"),
        (Key::Named("Enter"), "eloDuels.keyNext"),
        (Key::Named("Esc"), "eloDuels.minimize"),
    ];
    div()
        .mt(tw(5.0))
        .flex()
        .items_center()
        .justify_center()
        .gap(tw(4.0))
        .children(named.map(|(name, does)| hint(name, words.t(does), t)))
}

/// A key and what it does.
fn hint(name: Key, does: SharedString, t: &Tokens) -> Div {
    div()
        .flex_none()
        .flex()
        .items_center()
        .gap(tw(1.5))
        .child(key(name, t))
        .child(text(does, 11.5, 14.0, 500.0, t.ink_dim))
}

fn file_of(song: &Contender) -> Option<&Path> {
    song.cover.as_deref()
}
