//! The end of a round: the song, what may be done with it, and how the rounds went so far
//! (`SongGuessr/SongGuessrResult.tsx`, `SongGuessrStatsPanel.tsx`).

use gpui_kit::*;

use super::Guessr;
use crate::covers::Stock;
use crate::css::{css, tw};
use crate::guessr::Track;
use crate::layers::{Tip, shadow_float};
use crate::primitives::link::cut;
use crate::primitives::{Button, Variant, icon, tabular, text, tracked};
use crate::theme::Tokens;
use crate::words::Words;

/// `rounded-panel`, and `rounded-cover` of the cover in it.
const PANEL: f32 = 12.0;
const COVER: f32 = 8.0;

impl Guessr {
    pub(super) fn outcome(&self, is_won: bool, t: &Tokens, words: &Words, cx: &mut Context<Self>) -> Stateful<Div> {
        let answer = self.answer.as_ref().map(|answer| self.revealed(answer, is_won, t, words, cx));
        div()
            .id("guessr-result")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .track_scroll(&self.result)
            .flex()
            .flex_col()
            .gap(tw(4.0))
            .children(answer)
            .child(self.standing(is_won, t, words))
    }

    /// The song, with its cover as a glow behind it.
    fn revealed(&self, answer: &Track, is_won: bool, t: &Tokens, words: &Words, cx: &mut Context<Self>) -> Div {
        let covers = &self.parts.covers;
        let glow = div().absolute().inset_0().child(covers.glow(answer.cover.as_deref()).size_full());
        let cover = div().flex_none().size(tw(28.0)).rounded(css(COVER)).shadow(vec![shadow_float(t)]);
        let cover = cover.child(covers.picture(answer.cover.as_deref(), Stock::Song, css(COVER)).size_full());

        let (sign, fill, ink, said) = if is_won {
            let said = words.count("songGuessr.resultWinIn", self.tried.len());
            ("celebration", t.accent_soft, t.echo, said)
        } else {
            ("sentiment_dissatisfied", t.danger_soft, t.danger, words.t("songGuessr.resultLoss"))
        };
        let chip = div()
            .mb(tw(2.0))
            .flex()
            .items_center()
            .gap(tw(1.0))
            .rounded_full()
            .bg(fill)
            .py(tw(0.5))
            .pl(tw(1.5))
            .pr(tw(2.5))
            .child(icon(sign, 14.0, true, ink))
            .child(text(said, 11.5, 14.0, 600.0, ink));
        let line = |id: &'static str, words: SharedString, size: f32, line: f32, weight: f32, ink: Rgba| {
            cut(text(words.clone(), size, line, weight, ink)).w_full().child(Tip::of_cut_text(id, words))
        };
        let title = line("guessr-title", answer.song.title.clone().into(), 15.0, 18.75, 600.0, t.ink);
        let artists = answer.artists();
        let artists =
            artists.map(|names| line("guessr-artists", names.into(), 13.5, 18.0, 400.0, t.ink_dim).mt(tw(0.5)));
        let album = answer.album.clone();
        let album = album.map(|name| line("guessr-album", name, 12.0, 16.0, 400.0, t.ink_faint).mt(tw(0.5)));
        let steps = self.tried.iter().map(|tried| div().h(tw(1.5)).w(tw(5.0)).rounded_full().bg(tried.color(t)));
        let about = div()
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .items_start()
            .child(chip)
            .child(title)
            .children(artists)
            .children(album)
            .child(div().mt(tw(2.5)).flex().items_center().gap(tw(1.0)).children(steps));

        let (copy, copied) =
            if self.is_copied { ("check", "songGuessr.copied") } else { ("content_copy", "songGuessr.copyResult") };
        let buttons = [
            Button::new("guessr-next")
                .label(words.t("songGuessr.nextRound"))
                .icon("refresh")
                .variant(Variant::Primary)
                .on_click(cx.listener(|game, _, window, cx| game.begin(window, cx))),
            Button::new("guessr-play-answer")
                .label(words.t("songGuessr.playInNora"))
                .icon("play_arrow")
                .on_click(cx.listener(|game, _, _, cx| game.play_answer(cx))),
            Button::new("guessr-copy")
                .label(words.t(copied))
                .icon(copy)
                .active(self.is_copied)
                .on_click(cx.listener(move |game, _, _, cx| game.copy(is_won, cx))),
        ];
        let over = div().relative().flex().flex_col().bg(Rgba { a: 0.85, ..t.surface_1 }).p(tw(5.0));
        div()
            .debug_selector(|| "guessr-answer".into())
            .relative()
            .flex_none()
            .overflow_hidden()
            .rounded(css(PANEL))
            .border(css(1.0))
            .border_color(t.line)
            .child(glow)
            .child(
                over.child(div().flex().items_center().gap(tw(4.0)).child(cover).child(about))
                    .child(div().mt(tw(5.0)).flex().flex_wrap().items_center().gap(tw(2.0)).children(buttons)),
            )
    }

    /// How the rounds went so far.
    fn standing(&self, is_won: bool, t: &Tokens, words: &Words) -> Div {
        let stats = &self.state.stats;
        let sums = [
            ("songGuessr.gamesPlayed", stats.games_played().to_string()),
            ("songGuessr.winPercentage", format!("{}%", stats.win_percentage())),
            ("songGuessr.currentStreak", stats.current_streak().to_string()),
            ("songGuessr.maxStreak", stats.max_streak().to_string()),
        ];
        let sums = sums.map(|(name, sum)| {
            let name = text(words.t(name), 11.5, 14.0, 400.0, t.ink_faint).whitespace_normal().text_center();
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .items_center()
                .child(tabular(text(sum, 15.0, 15.0, 600.0, t.ink)))
                .child(name.mt(tw(1.5)))
        });
        let panel = div().flex_none().rounded(css(PANEL)).border(css(1.0)).border_color(t.line).px(tw(5.0));
        let panel = panel.py(tw(4.0)).child(div().flex().gap(tw(2.0)).children(sums));
        if stats.games_played() == 0 {
            return panel;
        }
        let won = stats.distribution();
        let most = won.into_iter().max().unwrap_or(0).max(1) as f32;
        // The bar this round went into.
        let latest = is_won.then(|| self.tried.len() - 1);
        let rows = won.into_iter().enumerate().map(|(at, count)| {
            let number = tabular(text((at + 1).to_string(), 11.5, 14.0, 400.0, t.ink_faint));
            let (fill, ink) = if latest == Some(at) { (t.echo, t.canvas) } else { (t.line, t.ink_dim) };
            let bar = if count == 0 {
                div().w_full().h(css(1.0)).bg(t.line)
            } else {
                div()
                    .h_full()
                    .w(relative(count as f32 / most))
                    .min_w(tw(6.0))
                    .flex()
                    .items_center()
                    .justify_end()
                    .rounded_full()
                    .px(tw(2.0))
                    .bg(fill)
                    .child(tabular(text(count.to_string(), 11.5, 14.0, 600.0, ink)))
            };
            div()
                .flex()
                .items_center()
                .gap(tw(2.0))
                .child(number.flex_none().w(tw(3.0)))
                .child(div().flex_1().min_w_0().h(tw(4.0)).flex().items_center().child(bar))
        });
        let name = words.t("songGuessr.distribution").to_uppercase();
        let name = tracked(text(name, 11.5, 14.0, 600.0, t.ink_faint), 0.025).mb(tw(2.0));
        panel.child(div().mt(tw(4.0)).child(name).child(div().flex().flex_col().gap(tw(1.0)).children(rows)))
    }
}
