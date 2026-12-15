//! Design tokens, one to one with `.light` / `.dark` in the web view's
//! `renderer/src/assets/styles/styles.css`.
//!
//! This is the only module with raw colours; everything else reads a [`Tokens`]
//! role. Translucent roles keep the alpha the stylesheet gives them.

use gpui_kit::{Global, Rgba};

/// Light or dark, as the web view's `.light` and `.dark` classes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Appearance {
    Light,
    Dark,
}

/// The colour roles of `styles.css`.
#[derive(Clone, Debug)]
pub struct Tokens {
    pub appearance: Appearance,
    pub chrome: Rgba,
    pub canvas: Rgba,
    pub surface_1: Rgba,
    pub surface_2: Rgba,
    pub surface_3: Rgba,
    pub line: Rgba,
    pub ink: Rgba,
    pub ink_dim: Rgba,
    pub ink_faint: Rgba,
    pub accent: Rgba,
    pub accent_hover: Rgba,
    pub on_accent: Rgba,
    pub accent_soft: Rgba,
    pub echo: Rgba,
    pub danger: Rgba,
    pub danger_soft: Rgba,
    pub success: Rgba,
    pub warning: Rgba,
    pub on_media: Rgba,
    pub shade: Rgba,
    /// `--glass` at `--glass-alpha`, the stylesheet's `bg-glass` fill.
    pub glass: Rgba,
    pub glass_hover: Rgba,
    pub glass_border: Rgba,
    pub scrim: Rgba,
    /// `--cover-echo`: the playing cover's echo, whatever the accent; the accent's while nothing plays.
    pub cover_echo: Rgba,
    /// `--cover-glow` and `--cover-glow-2`: the playing cover's light (`look.rs`).
    pub cover_glow: Option<[Rgba; 2]>,
}

impl Global for Tokens {}

/// `rgb(r g b)` from the stylesheet's channel triples.
const fn rgb(r: u8, g: u8, b: u8) -> Rgba {
    rgba(r, g, b, 1.0)
}

/// `rgb(r g b / a)`.
const fn rgba(r: u8, g: u8, b: u8, a: f32) -> Rgba {
    Rgba { r: r as f32 / 255.0, g: g as f32 / 255.0, b: b as f32 / 255.0, a }
}

impl Tokens {
    pub fn for_appearance(appearance: Appearance) -> Self {
        match appearance {
            Appearance::Light => Self::light(),
            Appearance::Dark => Self::dark(),
        }
    }

    /// `--cover-glow-strength`: how much of the cover's tone its light has.
    pub fn glow_strength(&self) -> f32 {
        match self.appearance {
            Appearance::Dark => 0.45,
            Appearance::Light => 0.16,
        }
    }

    /// `:root, .light`.
    pub fn light() -> Self {
        Self {
            appearance: Appearance::Light,
            chrome: rgb(255, 255, 255),
            canvas: rgb(246, 247, 248),
            surface_1: rgb(255, 255, 255),
            surface_2: rgb(237, 238, 239),
            surface_3: rgb(255, 255, 255),
            line: rgb(221, 222, 223),
            ink: rgb(17, 18, 18),
            ink_dim: rgb(99, 99, 100),
            ink_faint: rgb(158, 158, 159),
            accent: rgb(29, 64, 148),
            accent_hover: rgb(16, 49, 132),
            on_accent: rgb(255, 255, 255),
            accent_soft: rgb(216, 221, 234),
            echo: rgb(29, 64, 148),
            danger: rgb(201, 47, 51),
            danger_soft: rgb(241, 223, 224),
            success: rgb(0, 136, 68),
            warning: rgb(183, 119, 0),
            on_media: rgb(255, 255, 255),
            shade: rgb(0, 0, 0),
            glass: rgba(255, 255, 255, 0.62),
            glass_hover: rgba(0, 0, 0, 0.06),
            glass_border: rgba(0, 0, 0, 0.08),
            scrim: rgba(0, 0, 0, 0.35),
            cover_echo: rgb(29, 64, 148),
            cover_glow: None,
        }
    }

    /// `.dark`.
    pub fn dark() -> Self {
        Self {
            appearance: Appearance::Dark,
            chrome: rgb(8, 9, 12),
            canvas: rgb(17, 18, 22),
            surface_1: rgb(24, 25, 31),
            surface_2: rgb(30, 31, 38),
            surface_3: rgb(36, 37, 45),
            line: rgb(44, 45, 54),
            ink: rgb(239, 240, 243),
            ink_dim: rgb(148, 150, 160),
            ink_faint: rgb(98, 100, 110),
            accent: rgb(29, 64, 148),
            accent_hover: rgb(42, 79, 164),
            on_accent: rgb(255, 255, 255),
            accent_soft: rgb(20, 33, 68),
            echo: rgb(99, 151, 241),
            danger: rgb(210, 84, 80),
            danger_soft: rgb(50, 22, 22),
            success: rgb(46, 165, 92),
            warning: rgb(195, 146, 39),
            on_media: rgb(255, 255, 255),
            shade: rgb(0, 0, 0),
            glass: rgba(36, 37, 45, 0.55),
            glass_hover: rgba(255, 255, 255, 0.08),
            glass_border: rgba(255, 255, 255, 0.09),
            scrim: rgba(0, 0, 0, 0.6),
            cover_echo: rgb(99, 151, 241),
            cover_glow: None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn channels_map_to_unit_floats() {
        let dark = Tokens::dark();
        assert_eq!(dark.chrome, rgb(8, 9, 12));
        assert!((dark.chrome.r - 8.0 / 255.0).abs() < f32::EPSILON);
        assert!((dark.scrim.a - 0.6).abs() < f32::EPSILON);
        assert_eq!(Tokens::for_appearance(Appearance::Light).appearance, Appearance::Light);
    }
}
