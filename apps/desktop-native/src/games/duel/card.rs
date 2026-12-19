//! A song of a duel as a card (`EloDuel/DuelCard.tsx`), and the two of them face to face.

use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use nemora_i18n::{Options, Value};

use super::{COVER, Duel, file_of, hint};
use crate::covers::Stock;
use crate::css::{css, tw};
use crate::duels::Contender;
use crate::games::Key;
use crate::layers::{Tip, shadow_float};
use crate::motion::{Curve, Timing, ms};
use crate::primitives::link::cut;
use crate::primitives::touch::{Over, Touched, touch};
use crate::primitives::{glyph, tabular, text};
use crate::theme::Tokens;
use crate::words::Words;

/// `rounded-panel`, and `rounded-cover-lg` of the cover in it.
const CORNER: f32 = 12.0;
const SIDES: [Side; 2] = [
    Side { card: "duel-left", button: "duel-left-play", title: "duel-left-title", arrow: "keyboard_arrow_left" },
    Side { card: "duel-right", button: "duel-right-play", title: "duel-right-title", arrow: "keyboard_arrow_right" },
];

struct Side {
    card: &'static str,
    button: &'static str,
    title: &'static str,
    arrow: &'static str,
}

/// How a duel ended.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Outcome {
    /// The side picked.
    pub winner: usize,
    /// What it did to the two ratings.
    pub deltas: [f64; 2],
}

/// As `Math.round` does it.
fn rounded(number: f64) -> f64 {
    (number + 0.5).floor()
}

impl Duel {
    /// The two songs, with the sign between them.
    pub(super) fn versus(
        &self,
        outcome: Option<Outcome>,
        t: &Tokens,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        let sign = text("VS", 12.0, 16.0, 600.0, t.ink_dim)
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .size(tw(11.0))
            .rounded_full()
            .border(css(1.0))
            .border_color(t.line)
            .bg(t.surface_2);
        let [left, right] = self.sides()?;
        let left = self.card(0, left, outcome, t, window, cx);
        let right = self.card(1, right, outcome, t, window, cx);
        Some(div().flex().items_center().gap(tw(4.0)).child(left).child(sign).child(right))
    }

    fn card(
        &self,
        side: usize,
        song: &Contender,
        outcome: Option<Outcome>,
        t: &Tokens,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let (words, names) = (cx.global::<Words>(), &SIDES[side]);
        let is_open = self.is_open();
        let is_winner = outcome.map(|outcome| outcome.winner == side);
        let rating = Options::new().with("rating", Value::Number(rounded(song.rating))).count(song.games as f64);
        let rating = text(words.with("eloDuels.ratingWithGames", &rating), 11.5, 14.0, 500.0, t.ink_dim);
        let pick = (!self.is_tournament).then(|| hint(Key::Icon(names.arrow), words.t("eloDuels.keyPick"), t));
        let delta = outcome.map(|outcome| rounded(outcome.deltas[side])).map(|delta| {
            let ink = if delta >= 0.0 { t.success } else { t.danger };
            let said = if delta >= 0.0 { format!("+{delta}") } else { format!("{delta}") };
            let chip = text(said, 12.0, 16.0, 600.0, ink).bg(Rgba { a: 0.15, ..ink });
            tabular(chip.flex_none().rounded_full().px(tw(2.5)).py(tw(1.0)))
        });
        let under = div().mt(tw(3.0)).flex().items_center().gap(tw(2.0)).h(tw(7.0)).children(pick);
        let under = under
            .child(tabular(rating.flex_none().rounded_full().bg(t.surface_2).px(tw(2.5)).py(tw(1.0))))
            .children(delta);
        let title = cut(text(song.title.clone(), 15.0, 20.0, 600.0, t.ink)).mt(tw(4.0)).w_full().text_center();
        let artists = cut(text(song.artists.clone(), 13.5, 18.0, 400.0, t.ink_dim)).w_full().text_center();

        let is_focused = self.cards[side].is_focused(window) && window.last_input_was_keyboard() && is_open;
        let is_ringed = is_focused || is_winner == Some(true);
        let hover = t.glass_hover;
        let touch = touch(&names.card.into(), window, cx);
        div()
            .id(names.card)
            .debug_selector(|| names.card.into())
            .touched(&touch)
            .relative()
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .items_center()
            .rounded(css(CORNER))
            .p(tw(4.0))
            .when(is_open, |d| {
                d.track_focus(&self.cards[side])
                    .cursor_pointer()
                    .hover(move |s| s.bg(hover))
                    .on_click(cx.listener(move |duel, _, _, cx| duel.pick(side, cx)))
            })
            .when(is_winner == Some(true), |d| d.bg(t.accent_soft))
            .when(is_winner == Some(false), |d| d.opacity(0.45))
            .child(self.cover(side, song, is_open, t, window, cx))
            .child(title.child(Tip::of_cut_text(names.title, song.title.clone())))
            .child(artists)
            .child(under)
            .when(is_ringed, |d| d.child(ring(t)))
    }

    /// The cover, with the button that plays the song.
    fn cover(
        &self,
        side: usize,
        song: &Contender,
        is_open: bool,
        t: &Tokens,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let names = &SIDES[side];
        let is_heard = self.heard.as_ref() == Some(&song.id);
        let button = div()
            .id(names.button)
            .debug_selector(|| names.button.into())
            .absolute()
            .bottom(tw(3.0))
            .right(tw(3.0))
            .size(tw(10.0))
            .flex()
            .items_center()
            .justify_center()
            .rounded_full()
            .bg(Rgba { a: 0.55, ..t.shade })
            .backdrop_blur(css(12.0))
            .text_color(t.on_media)
            .when(is_open, |d| d.cursor_pointer())
            .on_click(cx.listener(move |duel, _, _, cx| {
                cx.stop_propagation();
                duel.toggle(side, cx);
            }))
            .child(glyph(if is_heard { "pause" } else { "play_arrow" }, 22.0, true))
            .child(Tip::new((names.button, 1_usize), cx.global::<Words>().t("eloDuels.preview")));
        let is_shown = is_heard || touch(&names.card.into(), window, cx).read(cx).is_over;
        let over = Over { from: 0.0, timing: Timing::new(ms(150), Curve::Colour), ..Over::cover(is_shown) };
        let button = over.draw(names.button.into(), button, window, cx);
        let picture = self.parts.covers.picture(file_of(song), Stock::Song, css(CORNER));
        let cover = div().relative().flex_none().size(css(COVER)).rounded(css(CORNER));
        cover.shadow(vec![shadow_float(t)]).child(picture.size_full()).child(button)
    }
}

/// `ring-2 ring-echo` around a card.
fn ring(t: &Tokens) -> Div {
    let width = css(2.0);
    div().absolute().inset(-width).rounded(css(CORNER) + width).border(width).border_color(t.echo)
}

#[cfg(test)]
mod tests {
    use super::rounded;

    #[test]
    fn halves_go_up() {
        assert_eq!([2.5, -2.5, -2.6, 0.4].map(rounded), [3.0, -2.0, -3.0, 0.0]);
    }
}
