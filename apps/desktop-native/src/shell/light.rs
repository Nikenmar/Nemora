//! Cover light (`other/coverLight.ts`, `CoverGlow.tsx`): the playing cover's tones over the top of
//! every page and the left of the player bar.

use std::sync::Arc;

use gpui_kit::*;

use crate::gradient::{RadialLayer, radial_over, render_image};
use crate::theme::{Appearance, Tokens};

/// The playing cover's two tones (`--cover-glow`, `--cover-glow-2`) for the reference song, as
/// the web view computed them (`other/coverTone.ts`); they are not derived from the cover yet.
const COVER_TONES: [[f32; 3]; 2] = [[27.0, 44.0, 83.0], [54.0, 22.0, 75.0]];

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

/// The light at the top of every page, over its canvas; the first layer is on top.
pub fn page_light(tokens: &Tokens) -> Arc<RenderImage> {
    let channel = |value: f32| (value * 255.0).round() as u8;
    let canvas = [channel(tokens.canvas.r), channel(tokens.canvas.g), channel(tokens.canvas.b)];
    let strength = strength(tokens);
    let layers = [
        RadialLayer { radius: (0.70, 1.00), center: (0.18, -0.12), color: (COVER_TONES[0], strength), end: 0.72 },
        RadialLayer { radius: (0.45, 0.80), center: (1.00, -0.20), color: (COVER_TONES[1], strength * 0.6), end: 0.70 },
    ];
    render_image(radial_over(PAGE_LIGHT.0, PAGE_LIGHT.1, canvas, &layers))
}

/// The player bar's light (`SongControlsContainer.tsx`): the cover's tone fading out by 46% of it.
pub fn bar_light(tokens: &Tokens) -> Background {
    let [r, g, b] = COVER_TONES[0].map(|channel| channel / 255.0);
    let tone = |a| Rgba { r, g, b, a };
    linear_gradient(90.0, linear_color_stop(tone(strength(tokens)), 0.0), linear_color_stop(tone(0.0), 0.46))
}
