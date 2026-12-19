//! `EqualizerSettings.tsx`: the ten bands, their presets, and the headphone correction that comes
//! before them.

use gpui_kit::*;
use nemora_app::equalizer::{BANDS, PRESETS, preset_of};

use super::Saved;
use super::headphones::HeadphoneCorrection;
use crate::css::{css, tw};
use crate::primitives::{Button, Dropdown, Slider, text};
use crate::shell::Size;
use crate::theme::Tokens;
use crate::words::Words;

/// The greatest gain of a band, up and down, in decibels, and how finely one is set.
const GAIN: f64 = 12.0;
const GAIN_STEP: f64 = 0.1;
/// How tall the bands stand (`w-48`, turned).
const BAND: f32 = 192.0;

impl Saved {
    fn set_gains(&self, gains: [f64; 10], cx: &Context<Self>) {
        if let Some(live) = self.parts().live(cx) {
            live.set_equalizer(gains);
        }
    }

    fn set_gain(&self, band: usize, gain: f64, cx: &Context<Self>) {
        let mut gains = self.settings().equalizer;
        gains[band] = gain;
        self.set_gains(gains, cx);
    }
}

pub fn body(saved: &Entity<Saved>, window: &mut Window, cx: &mut App) -> Div {
    let t = cx.global::<Tokens>().clone();
    let correction = {
        let saved = saved.clone();
        window.use_keyed_state("headphone-correction", cx, move |window, cx| {
            HeadphoneCorrection::new(saved.read(cx).parts().clone(), window, cx)
        })
    };
    div().pl(tw(6.0)).child(presets(saved, cx)).child(bands(saved, Size::of(window), &t, cx)).child(correction)
}

fn presets(saved: &Entity<Saved>, cx: &App) -> Div {
    let words = cx.global::<Words>();
    let chosen = preset_of(&saved.read(cx).settings().equalizer);
    let name = |preset: &str| words.t(&format!("equalizerPresets.{preset}"));
    let all = PRESETS.iter().map(|(preset, _)| (name(preset), *preset)).collect();
    let pick = {
        let saved = saved.clone();
        move |preset: &'static str, _: &mut Window, cx: &mut App| {
            let gains = PRESETS.iter().find(|(name, _)| *name == preset).map(|(_, gains)| *gains);
            saved.update(cx, |saved, cx| saved.set_gains(gains.unwrap_or_default(), cx));
        }
    };
    let chip = Dropdown::new("equalizerPreset", "tune", name(chosen.unwrap_or("custom")));
    let reset = {
        let saved = saved.clone();
        Button::new("resetEqualizer")
            .label(words.t("settingsPage.reset"))
            .icon("restart_alt")
            .disabled(chosen == Some(PRESETS[0].0))
            .on_click(move |_, _, cx| saved.update(cx, |saved, cx| saved.set_gains(PRESETS[0].1, cx)))
    };
    div()
        .flex()
        .items_center()
        .justify_between()
        .child(div().flex().ml(tw(2.0)).child(chip.choices(all, chosen.unwrap_or_default(), pick)))
        .child(div().mr(tw(4.0)).child(reset))
}

fn bands(saved: &Entity<Saved>, size: Size, t: &Tokens, cx: &App) -> Div {
    let around = if size.is_medium() { tw(2.0) } else { tw(6.0) };
    let gains = saved.read(cx).settings().equalizer;
    let zero = div()
        .absolute()
        .top(relative(0.5))
        .mt(css(-17.0))
        .left(relative(0.075))
        .ml(css(24.0))
        .w(relative(0.85))
        .h(css(2.0))
        .bg(t.surface_2)
        .opacity(0.75);
    let mark = |words: &'static str| text(words, 12.0, 16.0, 400.0, t.ink);
    let scale = div()
        .flex()
        .flex_none()
        .flex_col()
        .px(tw(2.0))
        .py(tw(4.0))
        .opacity(0.8)
        .child(mark("+12dB").mb(tw(20.0)))
        .child(mark("0dB"))
        .child(mark("-12dB").mt(tw(20.0)).mb(tw(8.0)));
    let bands = BANDS.iter().enumerate().map(|(band, (_, hertz))| {
        let keep = {
            let saved = saved.clone();
            move |place: f32, _: &mut Window, cx: &mut App| {
                let gain = ((f64::from(place) * 2.0 * GAIN - GAIN) / GAIN_STEP).round() * GAIN_STEP;
                // As the range input rounds it, so that a gain can be that of a preset.
                let gain = (gain * 10.0).round() / 10.0;
                saved.update(cx, |saved, cx| saved.set_gain(band, gain, cx));
            }
        };
        let slider = Slider::new(("band", band), ((gains[band] + GAIN) / (2.0 * GAIN)) as f32)
            .upright(BAND)
            .step((GAIN_STEP / (2.0 * GAIN)) as f32)
            .ink(t.echo)
            .always_with_thumb()
            .on_input(keep.clone())
            .on_commit(keep);
        let name = if *hertz > 1000 { format!("{}KHz", hertz / 1000) } else { format!("{hertz}Hz") };
        div()
            .flex()
            .flex_none()
            .flex_col()
            .items_center()
            .justify_end()
            .w(css(28.0))
            .mx(around)
            .h(css(240.0))
            .child(div().mb(css(19.0)).child(slider))
            .child(text(name, 14.0, 20.0, 400.0, t.ink).opacity(0.8))
    });
    div()
        .relative()
        .mt(tw(4.0))
        .mx_auto()
        .w_full()
        .max_w(css(1152.0))
        .px(tw(8.0))
        .flex()
        .items_center()
        .justify_around()
        .child(zero)
        .child(scale)
        .children(bands)
}
