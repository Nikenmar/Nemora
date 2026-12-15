//! Cover light (`other/coverLight.ts`, `CoverGlow.tsx`): the playing cover's tones over the top of
//! every page and the left of the player bar.

use std::sync::Arc;

use gpui_kit::*;

use crate::gradient::{RadialLayer, radial_over, render_image};
use crate::theme::{Appearance, Tokens};

/// The box the page's light is drawn for: the page of a 1600 × 900 window. Both its gradients are
/// sized in shares of their box, so a page of another width shows the same picture stretched.
const PAGE_LIGHT: (u32, u32) = (1395, 365);

/// `--cover-glow-strength` in `styles.css`: 45% dark, 16% light.
fn strength(tokens: &Tokens) -> f32 {
    match tokens.appearance {
        Appearance::Dark => 0.45,
        Appearance::Light => 0.16,
    }
}

/// The light at the top of every page, over its canvas; `None` while no cover lights it.
pub fn page_light(tokens: &Tokens) -> Option<Arc<RenderImage>> {
    let [first, second] = tokens.cover_glow?.map(|tone| [tone.r, tone.g, tone.b].map(|channel| channel * 255.0));
    let channel = |value: f32| (value * 255.0).round() as u8;
    let canvas = [channel(tokens.canvas.r), channel(tokens.canvas.g), channel(tokens.canvas.b)];
    let strength = strength(tokens);
    // The first layer is on top.
    let layers = [
        RadialLayer { radius: (0.70, 1.00), center: (0.18, -0.12), color: (first, strength), end: 0.72 },
        RadialLayer { radius: (0.45, 0.80), center: (1.00, -0.20), color: (second, strength * 0.6), end: 0.70 },
    ];
    Some(render_image(radial_over(PAGE_LIGHT.0, PAGE_LIGHT.1, canvas, &layers)))
}

/// The player bar's light (`SongControlsContainer.tsx`): the cover's tone fading out by 46% of it.
pub fn bar_light(tokens: &Tokens) -> Option<Background> {
    let [glow, _] = tokens.cover_glow?;
    let tone = |a| Rgba { a, ..glow };
    let (from, to) = (tone(strength(tokens)), tone(0.0));
    Some(linear_gradient(90.0, linear_color_stop(from, 0.0), linear_color_stop(to, 0.46)))
}
