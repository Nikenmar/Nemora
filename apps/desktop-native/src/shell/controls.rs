//! The controls that the player bar, the mini player and the full screen have in common.

use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;

use crate::css::css;
use crate::deck::Deck;
use crate::layers::Tip;
use crate::motion::{CLEAR, Curve, Passage, SHORT, Timing, passing, scaled};
use crate::player::{Bar, Press};
use crate::primitives::focus::{focus, outline};
use crate::primitives::touch::{Touched, sunk, touch};
use crate::primitives::{Slider, icon, spinner};
use crate::words::Words;

/// What a turn of the wheel moves the volume by, of 100.
const WHEEL_VOLUME: f64 = 5.0;

/// The round play button: its side and its icon in CSS pixels, its fill and the colour on it.
pub struct PlayButton {
    pub side: f32,
    pub icon: f32,
    pub fill: Rgba,
    pub ink: Rgba,
}

impl PlayButton {
    pub fn draw(self, deck: &Entity<Deck>, window: &mut Window, cx: &mut App) -> impl IntoElement + use<> {
        let Bar { is_playing, is_stalled, .. } = *deck.read(cx).bar();
        let id = ElementId::from("play-pause");
        let touch = touch(&id, window, cx);
        let scale = sunk(&id, *touch.read(cx), (1.05, 0.95), Timing::new(SHORT, Curve::Spring), window, cx);
        // The one sign takes the place of the other with a quarter of a turn.
        let sign = if is_playing { "pause" } else { "play_arrow" };
        let from = GroupEffect { turn: radians(-std::f32::consts::FRAC_PI_2), ..scaled(CLEAR, 0.6) };
        let swap = Passage { from, comes: Timing::new(SHORT, Curve::Spring), to: CLEAR, goes: Timing::AT_ONCE };
        let sign = passing("play-sign", Some((sign, icon(sign, self.icon, true, self.ink))), swap);
        let focus = focus(&"play-pause".into(), window, cx);
        let ring = focus.visible.then(|| outline(2.0, None, 0.0, window, cx));
        let deck = deck.clone();
        let button = div()
            .id("play-pause")
            .touched(&touch)
            .debug_selector(|| "play-pause".into())
            .relative()
            .flex_none()
            .size(css(self.side))
            .rounded_full()
            .bg(self.fill)
            .flex()
            .items_center()
            .justify_center()
            .cursor_pointer()
            .track_focus(&focus.handle)
            .map(|button| match is_stalled {
                true => button.child(spinner("play-stalled", self.ink)),
                false => button.child(sign),
            })
            .children(ring)
            .child(Tip::new("play-pause", cx.global::<Words>().t("player.playPause")).focused(focus.visible))
            .on_click(move |_, window, cx| {
                window.blur(cx);
                let deck = deck.read(cx);
                if !deck.bar().is_stalled {
                    deck.press(Press::PlayPause);
                }
            });
        group(button).scale(scale)
    }
}

/// `VolumeSlider.tsx`: the volume is heard while the slider is dragged, and the tooltip says it.
pub fn volume_slider(id: &'static str, deck: &Entity<Deck>, cx: &App) -> Slider {
    let heard = deck.read(cx).bar().volume;
    let volume = if heard.is_finite() { (heard / 100.0).clamp(0.0, 1.0) as f32 } else { 0.0 };
    let set = || {
        let deck = deck.clone();
        move |place: f32, _: &mut Window, cx: &mut App| {
            deck.read(cx).press(Press::Volume(f64::from(place * 100.0).round()));
        }
    };
    let deck = deck.clone();
    Slider::new(id, volume)
        // `title={Math.round(volume)}`.
        .tip(format!("{}", heard.round()))
        .on_input(set())
        .on_commit(set())
        .on_wheel(move |turn, _, cx| deck.update(cx, |deck, cx| deck.turn_volume(f64::from(turn) * WHEEL_VOLUME, cx)))
}

pub fn volume_icon(bar: &Bar) -> &'static str {
    if bar.is_muted {
        "volume_off"
    } else if bar.volume > 50.0 {
        "volume_up"
    } else {
        "volume_down"
    }
}
