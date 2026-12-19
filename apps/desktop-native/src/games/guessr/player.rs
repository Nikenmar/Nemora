//! A round that goes on: the disc that stands for the cover, how much of the song is open, the guess
//! and those made so far (`SongGuessr/SongGuessrPlayer.tsx`, `SongGuessrAttemptList.tsx`).

use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use nemora_app::excerpt;
use nemora_app::guessr::{MAX_ATTEMPTS, SNIPPETS};
use nemora_i18n::{Options, Value};

use super::{Guessr, Tried};
use crate::css::{css, tw};
use crate::layers::{Tip, shadow_float};
use crate::motion::{Curve, Timing, glide, glide_colour, ms, spinning};
use crate::player::Press;
use crate::primitives::focus::{focus, outline};
use crate::primitives::link::cut;
use crate::primitives::touch::{Touched, sunk, touch};
use crate::primitives::{Button, Size, Variant, glyph, icon, tabular, text};
use crate::shell::volume_slider;
use crate::theme::Tokens;
use crate::words::Words;

/// The bars on the disc while nothing is heard.
const STILL_BARS: [f32; 5] = [0.35, 0.62, 0.45, 0.72, 0.4];
const DOTS: [&str; MAX_ATTEMPTS] =
    ["guessr-dot-1", "guessr-dot-2", "guessr-dot-3", "guessr-dot-4", "guessr-dot-5", "guessr-dot-6"];

/// The height of a bar of the disc so many seconds into what is heard, of 1.
fn bar_height(bar: usize, seconds: f64) -> f32 {
    let at = bar as f64;
    let wave = (seconds * 11.0 + at * 1.7).sin() + (seconds * 5.3 + at * 0.9).sin();
    (0.3 + wave.abs() * 0.32) as f32
}

impl Guessr {
    pub(super) fn guessing(&mut self, t: &Tokens, words: &Words, window: &mut Window, cx: &mut Context<Self>) -> Div {
        div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .gap(tw(5.0))
            .child(self.player(t, words, window, cx))
            .child(self.dots(t, words))
            .child(self.guesses(t, words, cx))
    }

    /// How much of the song is open, in seconds.
    fn open_seconds(&self) -> f64 {
        SNIPPETS[self.tried.len().min(MAX_ATTEMPTS - 1)]
    }

    fn player(&self, t: &Tokens, words: &Words, window: &mut Window, cx: &mut Context<Self>) -> Div {
        div()
            .flex_none()
            .flex()
            .flex_col()
            .items_center()
            .child(self.disc(t, window, cx))
            .child(self.ladder(t, words))
            .child(self.play_button(t, words, window, cx))
            .child(self.volume(t, words, cx))
    }

    fn disc(&self, t: &Tokens, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let (phase, position) = self.heard;
        let is_heard = phase == excerpt::Phase::Playing;
        // `-inset-3 bg-echo/20 blur-2xl`, as the light of the disc itself.
        let timing = Timing::new(ms(500), Curve::Colour);
        let lit = glide("guessr-light", if is_heard { 1.0 } else { 0.0 }, timing, window, cx);
        let light = BoxShadow {
            color: Hsla::from(t.echo).opacity(0.2 * lit),
            offset: Point::default(),
            blur_radius: css(80.0),
            spread_radius: css(12.0),
            inset: false,
        };
        let ring = |inset: f32, strength: f32| {
            let line = Hsla::from(t.line).opacity(strength);
            div().absolute().inset(css(inset)).rounded_full().border(css(1.0)).border_color(line)
        };
        let bars = STILL_BARS.into_iter().enumerate().map(|(bar, still)| {
            let height = if is_heard { bar_height(bar, position) } else { still };
            div().w(tw(1.5)).h(tw(10.0) * height).rounded_full().bg(t.echo)
        });
        let middle = || div().absolute().inset_0().flex().items_center().justify_center();
        div()
            .relative()
            .flex_none()
            .size(tw(32.0))
            .rounded_full()
            .border(css(1.0))
            .border_color(t.line)
            .bg(t.surface_2)
            .shadow(if lit > 0.0 { vec![shadow_float(t), light] } else { vec![shadow_float(t)] })
            .children([(12.0, 1.0), (24.0, 0.7), (36.0, 0.5)].map(|(inset, strength)| ring(inset, strength)))
            .child(middle().child(div().size(tw(3.0)).rounded_full().bg(t.surface_3)))
            .child(middle().child(div().flex().items_end().gap(tw(1.0)).h(tw(10.0)).children(bars)))
    }

    /// The seconds opened so far and how far the song is in them.
    fn ladder(&self, t: &Tokens, words: &Words) -> Div {
        let (open, position) = (self.open_seconds(), self.heard.1);
        let steps = SNIPPETS.into_iter().map(|step| {
            let fill = if step <= open { t.echo } else { t.line };
            div().flex_1().h(tw(1.0)).rounded_full().bg(fill)
        });
        let played = (position / open).clamp(0.0, 1.0) as f32;
        let next = SNIPPETS.into_iter().find(|step| *step > open);
        let next = match next {
            _ if self.is_measuring => words.t("songGuessr.analyzing"),
            Some(next) => words.with("songGuessr.nextUnlock", &Options::new().with("seconds", Value::Number(next))),
            None => words.t("songGuessr.lastRung"),
        };
        let bar = div().w_full().h(tw(1.5)).rounded_full().overflow_hidden().bg(t.line);
        div()
            .mt(tw(6.0))
            .w_full()
            .child(div().mb(tw(2.0)).flex().items_center().gap(tw(1.0)).children(steps))
            .child(bar.child(div().h_full().w(relative(played)).rounded_full().bg(t.echo)))
            .child(
                div()
                    .mt(tw(2.0))
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(tabular(text(format!("{position:.1}s / {open}s"), 12.0, 16.0, 600.0, t.ink)))
                    .child(text(next, 12.0, 16.0, 400.0, t.ink_faint)),
            )
    }

    fn play_button(&self, t: &Tokens, words: &Words, window: &mut Window, cx: &mut Context<Self>) -> Group {
        let is_preparing = self.heard.0 == excerpt::Phase::Preparing;
        let (sign, says) = match self.heard.0 {
            excerpt::Phase::Preparing => ("progress_activity", "songGuessr.preparing"),
            excerpt::Phase::Playing => ("graphic_eq", "songGuessr.playing"),
            _ if self.has_played => ("replay", "songGuessr.replaySnippet"),
            _ => ("play_arrow", "songGuessr.playSnippet"),
        };
        let focus = focus(&"guessr-play".into(), window, cx);
        let id = ElementId::from("guessr-play");
        let touch = touch(&id, window, cx);
        let on_it = *touch.read(cx);
        let fill = if on_it.is_over { t.accent_hover } else { t.accent };
        let fill = glide_colour("guessr-play-fill", fill, Timing::new(ms(150), Curve::Out), window, cx);
        let scale = sunk(&id, on_it, (1.05, 0.95), Timing::new(ms(150), Curve::Out), window, cx);
        let button = div()
            .id(id)
            .touched(&touch)
            .debug_selector(|| "guessr-play".into())
            .relative()
            .flex_none()
            .mt(tw(6.0))
            .size(tw(14.0))
            .flex()
            .items_center()
            .justify_center()
            .rounded_full()
            .bg(fill)
            .text_color(t.on_accent)
            .shadow(vec![shadow_float(t)])
            .cursor_pointer()
            .track_focus(&focus.handle)
            .on_click(cx.listener(|game, _, _, cx| game.play(cx)))
            .map(|button| match is_preparing {
                true => button.child(spinning("guessr-waits", ms(1000), Curve::Linear, glyph(sign, 30.0, true))),
                false => button.child(glyph(sign, 30.0, true)),
            })
            .child(Tip::new("guessr-play", words.t(says)).focused(focus.visible))
            .children(focus.visible.then(|| outline(2.0, None, 0.0, window, cx)));
        group(button).scale(scale)
    }

    /// The player's volume, which is also the game's.
    fn volume(&self, t: &Tokens, words: &Words, cx: &mut Context<Self>) -> Div {
        let (volume, is_muted) = self.volume;
        let sign = match volume {
            _ if is_muted => "volume_off",
            volume if volume > 50.0 => "volume_up",
            _ => "volume_down_alt",
        };
        let deck = self.parts.deck.clone();
        let mute = Button::new("guessr-mute")
            .icon(sign)
            .square(28.0)
            .icon_size(18.0)
            .lit(is_muted)
            .tooltip(words.t("songGuessr.muteUnmute"))
            .on_click(move |_, _, cx| deck.read(cx).press(Press::Mute));
        let slider = volume_slider("guessr-volume", &self.parts.deck, cx);
        let number = tabular(text(format!("{}", volume.round()), 12.0, 16.0, 400.0, t.ink_faint));
        div()
            .mt(tw(3.0))
            .flex()
            .items_center()
            .gap(tw(2.0))
            .h(tw(7.0))
            .w_full()
            .max_w(css(320.0))
            .child(mute)
            .child(div().flex_1().min_w_0().flex().items_center().when(is_muted, |d| d.opacity(0.4)).child(slider))
            .child(number.flex_none().w(tw(8.0)).text_right())
    }

    /// The attempts of the round, made or not.
    fn dots(&self, t: &Tokens, words: &Words) -> Div {
        let dots = DOTS.into_iter().enumerate().map(|(at, id)| {
            let tried = self.tried.get(at);
            let label = tried.map_or_else(|| words.t("songGuessr.emptyAttempt"), |tried| tried.label(words));
            let says = Options::new().with("number", Value::Number((at + 1) as f64)).text("label", label.as_str());
            div()
                .id(id)
                .relative()
                .h(tw(1.5))
                .w(tw(7.0))
                .rounded_full()
                .bg(tried.map_or(t.line, |tried| tried.color(t)))
                .child(Tip::new(id, words.with("songGuessr.attemptRow", &says)))
        });
        div().flex_none().flex().items_center().justify_center().gap(tw(1.5)).children(dots)
    }

    /// The field, its buttons and the guesses so far.
    fn guesses(&self, t: &Tokens, words: &Words, cx: &mut Context<Self>) -> Div {
        let is_chosen = self.field.read(cx).chosen().is_some();
        let guess = Button::new("guessr-guess")
            .label(words.t("songGuessr.submitGuess"))
            .variant(Variant::Primary)
            .size(Size::Large)
            .filling()
            .disabled(!is_chosen)
            .on_click(cx.listener(|game, _, _, cx| game.field.update(cx, |field, cx| field.submit(cx))));
        let skip = Button::new("guessr-skip")
            .label(words.t("songGuessr.skip"))
            .icon("skip_next")
            .variant(Variant::Outline)
            .size(Size::Large)
            .tooltip(words.count("songGuessr.skipHint", MAX_ATTEMPTS - self.tried.len()))
            .on_click(cx.listener(|game, _, window, cx| game.attempt(Tried::Skipped, window, cx)));
        let log = self.tried.iter().enumerate().map(|(at, tried)| log_row(at, tried, t, words));
        div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .child(self.field.clone())
            .child(div().flex_none().mt(tw(3.0)).flex().items_center().gap(tw(2.0)).child(guess).child(skip))
            .child(
                div()
                    .id("guessr-log")
                    .mt(tw(4.0))
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .track_scroll(&self.log)
                    .flex()
                    .flex_col()
                    .gap(tw(1.5))
                    .children(log),
            )
    }
}

/// An attempt in the list of them.
fn log_row(at: usize, tried: &Tried, t: &Tokens, words: &Words) -> Div {
    let (sign, fill, ink) = match tried {
        Tried::Skipped => ("skip_next", t.surface_2, t.ink_faint),
        Tried::Wrong(_) => ("close", t.surface_2, t.ink_dim),
        Tried::Right(_) => ("check_circle", t.accent_soft, t.ink),
    };
    let label = tried.label(words);
    let said = cut(text(label.clone(), 12.0, 16.0, 400.0, ink));
    let said = said.when(matches!(tried, Tried::Wrong(_)), |mut said| {
        said.text_style().strikethrough =
            Some(StrikethroughStyle { thickness: px(1.0), color: Some(t.ink_faint.into()) });
        said
    });
    div()
        .debug_selector(|| format!("guessr-log-{at}"))
        .flex_none()
        .flex()
        .items_center()
        .gap(tw(2.5))
        .rounded(css(12.0))
        .bg(fill)
        .px(tw(3.0))
        .py(tw(1.5))
        .child(icon(sign, 16.0, matches!(tried, Tried::Right(_)), tried.color(t)))
        .child(said.child(Tip::of_cut_text(("guessr-log", at), label)))
}

#[cfg(test)]
mod tests {
    use super::bar_height;

    #[test]
    fn the_bars_stay_on_the_disc() {
        for step in 0..1200 {
            for bar in 0..5 {
                let height = bar_height(bar, f64::from(step) / 100.0);
                assert!((0.3..=0.94).contains(&height), "{bar} at {step}: {height}");
            }
        }
    }
}
