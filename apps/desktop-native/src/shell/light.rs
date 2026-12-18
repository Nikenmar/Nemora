//! Cover light (`other/coverLight.ts`, `CoverGlow.tsx`): the playing cover's tones over the top of
//! every page and the left of the player bar.

use std::sync::Arc;

use gpui_kit::*;

use crate::css::css;
use crate::gradient::{RadialLayer, radial_over, render_image};
use crate::motion::{CLEAR, Curve, NOTHING, PLAIN, Passage, Timing, glide_colour, ms, passing};
use crate::theme::Tokens;

/// The box the page's light is drawn for: the page of a 1600 × 900 window. Both its gradients are
/// sized in shares of their box, so a page of another width shows the same picture stretched.
const PAGE_LIGHT: (u32, u32) = (1395, 365);

/// How long one song's light takes to become the next one's.
const CHANGE: Timing = Timing::new(ms(600), Curve::Ease);

/// The light at the top of every page, and the way from one song's to the next one's.
pub struct PageLight {
    tones: Option<[Rgba; 2]>,
    canvas: Rgba,
    /// None while no cover lights the page.
    picture: Option<Arc<RenderImage>>,
    /// How many there were before it.
    number: usize,
    passage: Passage,
}

impl PageLight {
    pub fn new(tokens: &Tokens) -> Self {
        let picture = page_light(tokens);
        Self { tones: tokens.cover_glow, canvas: tokens.canvas, picture, number: 0, passage: NOTHING }
    }

    pub fn follow(&mut self, tokens: &Tokens) {
        let is_same_canvas = self.canvas == tokens.canvas;
        if is_same_canvas && self.tones == tokens.cover_glow {
            return;
        }
        *self = Self { number: self.number + 1, ..Self::new(tokens) };
        if is_same_canvas {
            // The new light comes over the old one, which stays until it is all there.
            let to = if self.picture.is_some() { PLAIN } else { CLEAR };
            self.passage = Passage { from: CLEAR, comes: CHANGE, to, goes: CHANGE };
        }
    }

    pub fn draw(&self) -> Div {
        let light = self.picture.clone().map(|light| {
            let light = img(light).size_full().object_fit(ObjectFit::Fill).rounded_tl(css(16.0));
            (("light", self.number), light)
        });
        let light = passing("page-light", light, self.passage);
        div().absolute().top_0().left_0().w_full().h(css(384.0)).child(light)
    }
}

/// The light over the page's canvas; none while no cover lights it.
fn page_light(tokens: &Tokens) -> Option<Arc<RenderImage>> {
    let [first, second] = tokens.cover_glow?.map(|tone| [tone.r, tone.g, tone.b].map(|channel| channel * 255.0));
    let channel = |value: f32| (value * 255.0).round() as u8;
    let canvas = [channel(tokens.canvas.r), channel(tokens.canvas.g), channel(tokens.canvas.b)];
    let strength = tokens.glow_strength();
    // The first layer is on top.
    let layers = [
        RadialLayer { radius: (0.70, 1.00), center: (0.18, -0.12), color: (first, strength), end: 0.72 },
        RadialLayer { radius: (0.45, 0.80), center: (1.00, -0.20), color: (second, strength * 0.6), end: 0.70 },
    ];
    Some(render_image(radial_over(PAGE_LIGHT.0, PAGE_LIGHT.1, canvas, &layers)))
}

/// The player bar's light (`SongControlsContainer.tsx`): the cover's tone fading out by 46% of it.
pub fn bar_light(window: &mut Window, cx: &mut App) -> Option<Background> {
    let tokens = cx.global::<Tokens>();
    let strength = tokens.glow_strength();
    let glow = tokens.cover_glow.map_or(transparent_black(), |[glow, _]| Hsla::from(Rgba { a: strength, ..glow }));
    // `--cover-glow` is a registered `<color>`: a song change takes it to the next in 600 ms.
    let glow = Rgba::from(glide_colour("bar-light", glow, CHANGE, window, cx));
    let edge = Rgba { a: 0.0, ..glow };
    (glow.a > 0.0).then(|| linear_gradient(90.0, linear_color_stop(glow, 0.0), linear_color_stop(edge, 0.46)))
}
