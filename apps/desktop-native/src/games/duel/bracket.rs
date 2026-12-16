//! The tournament (`EloDuel/Tournament`): the sizes of a new one, and the rounds of the last.

use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use nemora_core::tournament::{Match, SIZES};
use nemora_i18n::Options;

use super::{Duel, caps};
use crate::css::{css, tw};
use crate::layers::Tip;
use crate::primitives::link::cut;
use crate::primitives::scrollbar::{self, sideways};
use crate::primitives::{Button, Variant, icon, text};
use crate::theme::Tokens;
use crate::words::Words;

/// `w-52`.
const ROUND: f32 = 52.0;

const fn size_button(size: usize) -> &'static str {
    match size {
        8 => "tournament-8",
        16 => "tournament-16",
        _ => "tournament-32",
    }
}

impl Duel {
    /// `TournamentSetup.tsx`.
    pub(super) fn setup(&self, t: &Tokens, words: &Words, cx: &mut Context<Self>) -> Div {
        let sizes = SIZES.map(|size| {
            let count = size as usize;
            let has_enough = self.bracket.eligible >= count;
            let hint = if has_enough { "duels.tournament.startSize" } else { "duels.tournament.notEnoughTracks" };
            Button::new(size_button(count))
                .label(words.count("duels.tournament.size", count))
                .icon("account_tree")
                .tooltip(words.count(hint, count))
                .variant(Variant::Outline)
                .disabled(self.is_busy || !has_enough)
                .on_click(cx.listener(move |duel, _, _, cx| duel.begin_tournament(size, cx)))
        });
        let about = text(words.t("duels.tournament.description"), 12.0, 16.0, 400.0, t.ink_dim);
        div()
            .rounded(css(12.0))
            .border(css(1.0))
            .border_color(t.line)
            .p(tw(5.0))
            .child(text(words.t("duels.tournament.newTournament"), 13.5, 18.0, 600.0, t.ink))
            .child(about.mt(tw(1.0)).whitespace_normal())
            .child(div().mt(tw(4.0)).flex().flex_wrap().gap(tw(3.0)).children(sizes))
    }

    /// What a place in a match says: its song, or that it waits for one.
    fn name_of(&self, song: Option<&String>, words: &Words) -> SharedString {
        match song {
            None => words.t("duels.tournament.pendingSlot"),
            Some(song) => match self.bracket.songs.get(song) {
                Some(song) => song.title.clone(),
                None => words.t("duels.tournament.missingTrack"),
            },
        }
    }

    /// `TournamentBracket.tsx`.
    pub(super) fn rounds(&self, t: &Tokens, words: &Words, cx: &App) -> Option<Div> {
        let state = self.bracket.state.as_ref()?;
        let champion = state.champion.as_ref().filter(|_| state.status == "completed").map(|song| {
            let title = self.name_of(Some(song), words).to_string();
            let said = words.with("duels.tournament.champion", &Options::new().text("title", title));
            div()
                .debug_selector(|| "tournament-champion".into())
                .min_w_0()
                .flex()
                .items_center()
                .gap(tw(1.5))
                .rounded_full()
                .bg(t.accent_soft)
                .px(tw(3.0))
                .py(tw(1.0))
                .child(icon("emoji_events", 16.0, true, t.echo))
                .child(cut(text(said, 12.0, 16.0, 600.0, t.echo)))
        });
        let last = state.matches.iter().map(|one| one.round).max().unwrap_or(0);
        let rounds = (0..=last).map(|round| {
            let name = match round == last {
                true => words.t("duels.tournament.final"),
                false => words.count("duels.tournament.round", round as usize + 1),
            };
            let matches = state.matches.iter().filter(|one| one.round == round).map(|one| self.place(one, t, words));
            div()
                .flex_none()
                .w(tw(ROUND))
                .child(caps(&name, t).mb(tw(2.0)))
                .child(div().flex().flex_col().gap(tw(2.0)).children(matches))
        });
        // The scrollbar stands under the rounds, when they go on past the edge.
        let is_wide = self.rounds.max_offset().x >= scrollbar::LEAST;
        let line = div()
            .id("tournament-rounds")
            .flex()
            .gap(tw(4.0))
            .pb(tw(2.0) + if is_wide { css(scrollbar::WIDTH) } else { px(0.0) })
            .overflow_x_scroll()
            .restrict_scroll_to_axis()
            .track_scroll(&self.rounds)
            .children(rounds);
        let head = div()
            .flex()
            .items_center()
            .justify_between()
            .gap(tw(4.0))
            .child(text(words.t("duels.tournament.bracket"), 13.5, 18.0, 600.0, t.ink).flex_none())
            .children(champion);
        let line = div().mt(tw(4.0)).relative().child(line).child(sideways("rounds-scroll", &self.rounds, cx));
        Some(div().mt(tw(7.0)).border_t(css(1.0)).border_color(t.line).pt(tw(5.0)).child(head).child(line))
    }

    /// A match: its two places, and how it was decided.
    fn place(&self, one: &Match, t: &Tokens, words: &Words) -> Div {
        let songs = [(0_usize, &one.song_a), (1, &one.song_b)].map(|(at, song)| {
            let is_winner = song.is_some() && *song == one.winner;
            let (weight, ink) = match (is_winner, &one.resolution, song) {
                (true, ..) => (600.0, t.ink),
                (false, None, Some(_)) => (400.0, t.ink_dim),
                _ => (400.0, t.ink_faint),
            };
            let is_waiting = song.is_none() && one.resolution.is_none();
            let name = self.name_of(song.as_ref(), words);
            let tip = Tip::of_cut_text(SharedString::from(format!("match-{}-{at}", one.id)), name.clone());
            let name = cut(text(name, 12.0, 16.0, weight, ink)).when(is_waiting, |d| d.italic()).child(tip);
            let line = div().flex().items_center().justify_between().gap(tw(2.0)).py(tw(1.0)).child(name);
            line.when(is_winner, |d| d.child(icon("arrow_forward", 16.0, false, t.echo)))
        });
        let decided = one.resolution.as_ref().map(|how| {
            text(words.t(&format!("duels.tournament.resolution.{how}")), 11.5, 14.0, 400.0, t.ink_faint)
                .mt(tw(1.0))
                .border_t(css(1.0))
                .border_color(t.line)
                .pt(tw(1.5))
        });
        div()
            .rounded(css(12.0))
            .border(css(1.0))
            .border_color(t.line)
            .bg(t.surface_2)
            .px(tw(3.0))
            .py(tw(2.0))
            .children(songs)
            .children(decided)
    }
}
