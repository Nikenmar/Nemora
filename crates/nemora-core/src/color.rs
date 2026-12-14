//! The view's colour logic (docs/gpui/04-logic-to-rust.md, L7): a cover's tone from its own
//! pixels, the accent palette turned to a preset or to a cover, the dark frame's shades, and the
//! genre tiles' glow from a stored palette. A port, step for step, of the web view's
//! `coverTone.ts`, `accentPalette.ts`, `framePalette.ts` and `coverLight.ts` (3.0.5), whose copies in
//! `tools/oracle/color/` are the oracle (`tests/color_oracle.rs`). Each source file keeps its own
//! gamut tolerances and chroma steps, and so does each function here.

use image::DynamicImage;
use image::imageops::FilterType;
use serde::{Deserialize, Serialize};

use crate::palette::Palette;

/// An sRGB colour, 0..255 a channel.
pub type Rgb = [u8; 3];

/// The two themes the tokens are made for.
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Theme {
    Light,
    Dark,
}

fn to_linear(channel: f64) -> f64 {
    if channel <= 0.04045 { channel / 12.92 } else { ((channel + 0.055) / 1.055).powf(2.4) }
}

fn to_srgb(linear: f64) -> f64 {
    let c = linear.clamp(0.0, 1.0);
    if c <= 0.0031308 { c * 12.92 } else { 1.055 * c.powf(1.0 / 2.4) - 0.055 }
}

/// OKLab of an 8-bit sRGB colour.
fn oklab(r8: u8, g8: u8, b8: u8) -> [f64; 3] {
    oklab_linear(to_linear(r8 as f64 / 255.0), to_linear(g8 as f64 / 255.0), to_linear(b8 as f64 / 255.0))
}

fn oklab_linear(r: f64, g: f64, b: f64) -> [f64; 3] {
    let l = (0.4122214708 * r + 0.5363325363 * g + 0.0514459929 * b).cbrt();
    let m = (0.2119034982 * r + 0.6806995451 * g + 0.1073969566 * b).cbrt();
    let s = (0.0883024619 * r + 0.2817188376 * g + 0.6299787005 * b).cbrt();
    [
        0.2104542553 * l + 0.793617785 * m - 0.0040720468 * s,
        1.9779984951 * l - 2.428592205 * m + 0.4505937099 * s,
        0.0259040371 * l + 0.7827717662 * m - 0.808675766 * s,
    ]
}

/// Linear sRGB of an OKLCH colour (hue in degrees), possibly outside 0..1.
fn oklch_linear(lightness: f64, chroma: f64, hue: f64) -> [f64; 3] {
    let h = hue * std::f64::consts::PI / 180.0;
    let a = chroma * h.cos();
    let b = chroma * h.sin();
    let l = (lightness + 0.3963377774 * a + 0.2158037573 * b).powi(3);
    let m = (lightness - 0.1055613458 * a - 0.0638541728 * b).powi(3);
    let s = (lightness - 0.0894841775 * a - 1.291485548 * b).powi(3);
    [
        4.0767416621 * l - 3.3077115913 * m + 0.2309699292 * s,
        -1.2684380046 * l + 2.6097574011 * m - 0.3413193965 * s,
        -0.0041960863 * l - 0.7034186147 * m + 1.707614701 * s,
    ]
}

fn to_rgb8(linear: [f64; 3]) -> Rgb {
    linear.map(|v| (to_srgb(v) * 255.0).round() as u8)
}

fn degrees(radians: f64) -> f64 {
    radians * 180.0 / std::f64::consts::PI
}

/// JavaScript's `%` on numbers: the remainder takes the dividend's sign, as Rust's does.
fn wrap(value: f64, modulus: f64) -> f64 {
    value % modulus
}

// ---- Cover tone (coverTone.ts) ----

/// Chroma at which a cover's tone counts as fully colourful for the accent.
const VIVID_CHROMA: f64 = 0.1;
/// The side of the copy of the cover the tone is read from.
pub const TONE_SIDE: u32 = 32;
const BINS: usize = 36;

/// The accent taken from a cover: its hue, and how colourful it is from 0 (grey) to 1.
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct CoverAccent {
    pub hue: f64,
    pub vividness: f64,
}

/// A cover's colours: `primary` washes the top of the page and the player, `secondary` lights the
/// far corner, `light` is the cover's colour as a light, `accent` gives the accent from it.
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct CoverTone {
    pub primary: Rgb,
    pub secondary: Rgb,
    pub light: Rgb,
    pub accent: CoverAccent,
}

/// OKLCH to sRGB, giving up a tenth of the chroma at a time until the colour fits the screen.
fn tone_oklch(lightness: f64, chroma: f64, hue: f64) -> Rgb {
    let mut c = chroma;
    loop {
        let rgb = oklch_linear(lightness, c, hue);
        let fits = rgb.iter().all(|v| (-0.001..=1.001).contains(v));
        if fits || c < 0.005 {
            return to_rgb8(rgb);
        }
        c *= 0.9;
    }
}

fn grey(lightness: f64) -> Rgb {
    tone_oklch(lightness, 0.0, 0.0)
}

fn smoothstep(edge0: f64, edge1: f64, x: f64) -> f64 {
    let t = ((x - edge0) / (edge1 - edge0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn lerp(a: f64, b: f64, t: f64) -> f64 {
    a + (b - a) * t
}

fn circular(a: usize, b: usize) -> usize {
    let d = a.abs_diff(b);
    d.min(BINS - d)
}

/// A deep yellow reads as olive: yellows deepen towards amber, as dark gold does.
fn deep_hue(hue: f64) -> f64 {
    let h = wrap(hue + 360.0, 360.0);
    if (80.0..=115.0).contains(&h) { 62.0 + (h - 80.0) * 0.3 } else { h }
}

/// The tone of a cover given as RGBA pixels, row by row (the order of a canvas's `ImageData`);
/// `None` when no pixel is at least half opaque.
pub fn cover_tone(pixels: &[u8]) -> Option<CoverTone> {
    let mut weights = [0.0f64; BINS];
    let mut sum_a = [0.0f64; BINS];
    let mut sum_b = [0.0f64; BINS];
    let mut sum_c = [0.0f64; BINS];
    let mut colour = 0.0;
    let mut light = 0.0;
    let mut count = 0u32;
    let mut mean_a = 0.0;
    let mut mean_b = 0.0;
    for pixel in pixels.as_chunks::<4>().0 {
        if pixel[3] < 128 {
            continue;
        }
        let [l, a, b] = oklab(pixel[0], pixel[1], pixel[2]);
        let c = a.hypot(b);
        count += 1;
        light += l;
        mean_a += a;
        mean_b += b;
        // A pixel is colour by its chroma, less so near black and white where hue is noise.
        let w = (c - 0.03).max(0.0) * (1.0 - (l - 0.6).abs() * 0.8);
        if w <= 0.0 {
            continue;
        }
        colour += (w / 0.08).min(1.0);
        let turn = wrap(degrees(b.atan2(a)) + 360.0, 360.0) / 360.0;
        let bin = ((turn * BINS as f64).floor().max(0.0) as usize).min(BINS - 1);
        weights[bin] += w;
        sum_a[bin] += a * w;
        sum_b[bin] += b * w;
        sum_c[bin] += c * w;
    }
    if count == 0 {
        return None;
    }
    let count = count as f64;
    let colourful = colour / count;
    let mean_light = light / count;
    // How much of the tone is hue: none for a cover with only specks of colour, all of it from 16%.
    let amount = smoothstep(0.04, 0.16, colourful);
    // A grey as light as the cover: a white cover gives silver, a black one a near black.
    let grey_light = 0.22 + 0.58 * ((mean_light - 0.2) / 0.6).clamp(0.0, 1.0);
    let smooth: [f64; BINS] =
        std::array::from_fn(|i| weights[(i + BINS - 1) % BINS] * 0.5 + weights[i] + weights[(i + 1) % BINS] * 0.5);
    let first = (0..BINS).fold(0, |best, i| if smooth[i] > smooth[best] { i } else { best });
    if amount <= 0.0 || smooth[first] <= 0.0 {
        return Some(CoverTone {
            primary: grey(grey_light),
            secondary: grey(grey_light * 0.72),
            light: grey(0.72),
            accent: CoverAccent { hue: 0.0, vividness: 0.0 },
        });
    }
    let mut second: Option<usize> = None;
    for (i, &value) in smooth.iter().enumerate() {
        if circular(i, first) >= 5 && value >= smooth[first] * 0.35 && second.is_none_or(|s| value > smooth[s]) {
            second = Some(i);
        }
    }

    let cluster = |peak: usize| {
        let (mut a, mut b, mut c, mut w) = (0.0, 0.0, 0.0, 0.0);
        for d in [BINS - 1, 0, 1] {
            let i = (peak + d) % BINS;
            a += sum_a[i];
            b += sum_b[i];
            c += sum_c[i];
            w += weights[i];
        }
        (wrap(degrees(f64::atan2(b, a)) + 360.0, 360.0), c / w)
    };

    // A light cover gives a lighter tone, a dark one a deeper one.
    let colour_light = (0.36 + (mean_light - 0.5) * 0.4).max(0.28);
    let l = lerp(grey_light, colour_light, amount);
    // How much the cover's colours agree: the chroma of its average colour.
    let agree = 0.25 + 0.75 * smoothstep(0.015, 0.06, (mean_a / count).hypot(mean_b / count));
    let strength = amount * agree;
    let (hue, chroma) = cluster(first);
    let primary_chroma = chroma.min(0.13) * strength;
    let primary = tone_oklch(l, primary_chroma, deep_hue(hue));
    let secondary = match second {
        Some(second) => {
            let (hue2, chroma2) = cluster(second);
            tone_oklch(l * 0.92, chroma2.min(0.13) * strength, deep_hue(hue2))
        }
        // One colour: its neighbour on the wheel, a shade deeper, gives the corner some depth.
        None => tone_oklch(l * 0.85, chroma.min(0.13) * strength, deep_hue(hue + 22.0)),
    };
    Some(CoverTone {
        primary,
        secondary,
        light: tone_oklch(0.72, chroma.min(0.16) * strength, hue),
        accent: CoverAccent {
            hue: wrap(deep_hue(hue) + 360.0, 360.0),
            vividness: (primary_chroma / VIVID_CHROMA).min(1.0),
        },
    })
}

/// The tone of a decoded cover, read from a 32 px copy as the view reads it. The copy is made here
/// with a triangle filter, not by Chromium's canvas, so its pixels and in rare cases the tone can
/// differ from the view's by a unit; `cover_tone` itself matches the view exactly.
pub fn cover_tone_of_image(image: &DynamicImage) -> Option<CoverTone> {
    let small = image.resize_exact(TONE_SIDE, TONE_SIDE, FilterType::Triangle).to_rgba8();
    cover_tone(small.as_raw())
}

// ---- Accent palette (accentPalette.ts) ----

/// The accent presets, in the order the picker shows them.
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AccentId {
    Blue,
    Violet,
    Pink,
    Red,
    Orange,
    Green,
    Teal,
    Graphite,
}

/// Each preset with its OKLCH hue; `None` is colourless.
pub const ACCENT_PRESETS: [(AccentId, Option<f64>); 8] = [
    (AccentId::Blue, Some(264.0)),
    (AccentId::Violet, Some(300.0)),
    (AccentId::Pink, Some(345.0)),
    (AccentId::Red, Some(25.0)),
    (AccentId::Orange, Some(50.0)),
    (AccentId::Green, Some(150.0)),
    (AccentId::Teal, Some(190.0)),
    (AccentId::Graphite, None),
];

pub const DEFAULT_ACCENT: AccentId = AccentId::Blue;

/// The accent tokens of one theme.
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct AccentTokens {
    pub accent: Rgb,
    #[serde(rename = "accent-hover")]
    pub accent_hover: Rgb,
    #[serde(rename = "accent-soft")]
    pub accent_soft: Rgb,
    pub echo: Rgb,
}

/// The blue tokens exactly as styles.css declares them; the other accents are turned from these.
const BLUE_LIGHT: AccentTokens = AccentTokens {
    accent: [29, 64, 148],
    accent_hover: [16, 49, 132],
    accent_soft: [216, 221, 234],
    echo: [29, 64, 148],
};
const BLUE_DARK: AccentTokens = AccentTokens {
    accent: [29, 64, 148],
    accent_hover: [42, 79, 164],
    accent_soft: [20, 33, 68],
    echo: [99, 151, 241],
};

fn blue(theme: Theme) -> AccentTokens {
    match theme {
        Theme::Light => BLUE_LIGHT,
        Theme::Dark => BLUE_DARK,
    }
}

fn to_oklch(rgb: Rgb) -> [f64; 3] {
    let [l, a, b] = oklab(rgb[0], rgb[1], rgb[2]);
    [l, a.hypot(b), wrap(degrees(b.atan2(a)) + 360.0, 360.0)]
}

/// OKLCH to sRGB, giving up 0.002 of chroma at a time until the colour exists on screen.
fn accent_oklch(lightness: f64, chroma: f64, hue: f64) -> Rgb {
    let mut c = chroma;
    loop {
        let linear = oklch_linear(lightness, c, hue);
        if linear.iter().all(|v| (-0.0005..=1.0005).contains(v)) || c < 0.002 {
            return to_rgb8(linear);
        }
        c -= 0.002;
    }
}

/// Blue's tokens turned to `hue` (`None`: colourless) with their chroma scaled by `vividness`.
fn turned(theme: Theme, hue: Option<f64>, vividness: f64) -> AccentTokens {
    let blue_hue = to_oklch(BLUE_DARK.accent)[2];
    let turn = |rgb: Rgb| {
        let [l, c, h] = to_oklch(rgb);
        match hue {
            None => accent_oklch(l, 0.0, 0.0),
            Some(hue) => accent_oklch(l, c * vividness, wrap(h + hue - blue_hue + 360.0, 360.0)),
        }
    };
    let blue = blue(theme);
    AccentTokens {
        accent: turn(blue.accent),
        accent_hover: turn(blue.accent_hover),
        accent_soft: turn(blue.accent_soft),
        echo: turn(blue.echo),
    }
}

/// One theme's accent tokens for a preset.
pub fn accent_tokens(id: AccentId, theme: Theme) -> AccentTokens {
    match ACCENT_PRESETS.iter().find(|(preset, _)| *preset == id) {
        Some((AccentId::Blue, _)) | None => blue(theme),
        Some((_, hue)) => turned(theme, *hue, 1.0),
    }
}

/// One theme's accent tokens for a cover: the palette turned to the cover's hue, its chroma scaled
/// by the cover's vividness (clamped to 0..1).
pub fn cover_accent_tokens(cover: CoverAccent, theme: Theme) -> AccentTokens {
    turned(theme, Some(cover.hue), cover.vividness.clamp(0.0, 1.0))
}

// ---- Frame shades (framePalette.ts) ----

/// The dark theme's frame shades, darkest first; `black` is the design's own.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum FrameShadeId {
    Black,
    Charcoal,
    Graphite,
    Grey,
    LightGrey,
}

pub const FRAME_SHADES: [(FrameShadeId, Rgb); 5] = [
    (FrameShadeId::Black, [8, 9, 12]),
    (FrameShadeId::Charcoal, [14, 15, 19]),
    (FrameShadeId::Graphite, [21, 22, 26]),
    (FrameShadeId::Grey, [29, 30, 33]),
    (FrameShadeId::LightGrey, [38, 39, 42]),
];

pub const DEFAULT_FRAME_SHADE: FrameShadeId = FrameShadeId::Black;

// ---- Cover glow from a stored palette (coverLight.ts) ----

const GLOW_LIGHTNESS: f64 = 0.35;
const GLOW_MAX_CHROMA: f64 = 0.12;

fn hex_to_oklch(hex: &str) -> Option<[f64; 3]> {
    let digits: String = hex.replacen('#', "", 1).chars().take(6).collect();
    let n = u32::from_str_radix(&digits, 16).ok()?;
    let channel = |shift: u32| to_linear(((n >> shift) & 255) as f64 / 255.0);
    let [l, a, b] = oklab_linear(channel(16), channel(8), channel(0));
    Some([l, a.hypot(b), degrees(b.atan2(a))])
}

/// The glow colour for one swatch's hex: the swatch's hue at a fixed depth, chroma capped and
/// pulled in until the colour exists on screen. `None` for a hex that does not parse.
pub fn glow_of_hex(hex: &str) -> Option<Rgb> {
    let [_, chroma, hue] = hex_to_oklch(hex)?;
    let in_gamut = |rgb: [f64; 3]| rgb.iter().all(|v| (-0.0005..=1.0005).contains(v));
    let mut c = chroma.min(GLOW_MAX_CHROMA);
    while c > 0.0 && !in_gamut(oklch_linear(GLOW_LIGHTNESS, c, hue)) {
        c -= 0.005;
    }
    Some(oklch_linear(GLOW_LIGHTNESS, c.max(0.0), hue).map(|v| (to_srgb(v).clamp(0.0, 1.0) * 255.0).round() as u8))
}

/// The glow colour for a cover palette, from its dark vibrant swatch, else its vibrant, else its
/// muted; `None` without a usable swatch.
pub fn cover_glow(palette: &Palette) -> Option<Rgb> {
    let swatch = palette.dark_vibrant.as_ref().or(palette.vibrant.as_ref()).or(palette.muted.as_ref())?;
    if swatch.hex.is_empty() {
        return None;
    }
    glow_of_hex(&swatch.hex)
}

/// `rgb(r g b)`, the form the view sets.
pub fn css_rgb(rgb: Rgb) -> String {
    format!("rgb({} {} {})", rgb[0], rgb[1], rgb[2])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blue_is_the_design_own() {
        assert_eq!(accent_tokens(AccentId::Blue, Theme::Dark), BLUE_DARK);
        // Blue turned to its own hue at full vividness comes back within rounding.
        let turned =
            cover_accent_tokens(CoverAccent { hue: to_oklch(BLUE_DARK.accent)[2], vividness: 1.0 }, Theme::Dark);
        for (a, b) in turned.accent.iter().zip(BLUE_DARK.accent) {
            assert!(a.abs_diff(b) <= 1, "{turned:?}");
        }
    }

    #[test]
    fn a_transparent_cover_has_no_tone_and_a_grey_one_a_grey_tone() {
        assert_eq!(cover_tone(&[200, 30, 30, 0].repeat(16)), None);
        let tone = cover_tone(&[128, 128, 128, 255].repeat(16)).unwrap();
        assert_eq!(tone.accent.vividness, 0.0);
        assert!(tone.primary[0] == tone.primary[1] && tone.primary[1] == tone.primary[2]);
    }

    #[test]
    fn graphite_is_colourless() {
        let tokens = accent_tokens(AccentId::Graphite, Theme::Light);
        for rgb in [tokens.accent, tokens.accent_hover, tokens.accent_soft, tokens.echo] {
            assert!(rgb[0].abs_diff(rgb[1]) <= 1 && rgb[1].abs_diff(rgb[2]) <= 1, "{rgb:?}");
        }
    }
}
