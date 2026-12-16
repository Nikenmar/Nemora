//! The controls that the player bar, the mini player and the full screen have in common.

use gpui_kit::*;

use crate::css::css;
use crate::deck::Deck;
use crate::layers::Tip;
use crate::player::{Bar, Press};
use crate::primitives::focus::{focus, outline};
use crate::primitives::{Slider, icon};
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
    pub fn draw(self, deck: &Entity<Deck>, window: &mut Window, cx: &mut App) -> Stateful<Div> {
        let is_playing = deck.read(cx).bar().is_playing;
        let focus = focus(&"play-pause".into(), window, cx);
        let ring = focus.visible.then(|| outline(2.0, None, 0.0, window, cx));
        let deck = deck.clone();
        div()
            .id("play-pause")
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
            .child(icon(if is_playing { "pause" } else { "play_arrow" }, self.icon, true, self.ink))
            .children(ring)
            .child(Tip::new("play-pause", cx.global::<Words>().t("player.playPause")).focused(focus.visible))
            .on_click(move |_, window, cx| {
                window.blur(cx);
                let deck = deck.read(cx);
                if !deck.bar().is_stalled {
                    deck.press(Press::PlayPause);
                }
            })
    }
}

/// `VolumeSlider.tsx`: the volume is heard while the slider is dragged.
pub fn volume_slider(id: &'static str, deck: &Entity<Deck>, cx: &App) -> Slider {
    let volume = deck.read(cx).bar().volume;
    let volume = if volume.is_finite() { (volume / 100.0).clamp(0.0, 1.0) as f32 } else { 0.0 };
    let set = || {
        let deck = deck.clone();
        move |place: f32, _: &mut Window, cx: &mut App| {
            deck.read(cx).press(Press::Volume(f64::from(place * 100.0).round()));
        }
    };
    let deck = deck.clone();
    Slider::new(id, volume)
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
