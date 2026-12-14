//! L7 (docs/gpui/04-logic-to-rust.md): the view's colour logic from the core
//! (`nemora_core::color`), for the view's shadow (`other/colorShadow.ts`): the view computes every
//! colour itself, as before, asks these for the same colours and logs any difference.

use nemora_core::color::{self, AccentId, AccentTokens, CoverAccent, CoverTone, Rgb, Theme};
use nemora_core::palette::{Palette, Swatch};

/// A cover's tone from the RGBA pixels of the 32 px copy the view read.
#[tauri::command]
#[cfg_attr(test, specta::specta)]
pub fn color_cover_tone(pixels: Vec<u8>) -> Option<CoverTone> {
    color::cover_tone(&pixels)
}

/// One theme's accent tokens for a preset.
#[tauri::command]
#[cfg_attr(test, specta::specta)]
pub fn color_accent_tokens(id: AccentId, theme: Theme) -> AccentTokens {
    color::accent_tokens(id, theme)
}

/// One theme's accent tokens for a cover's accent.
#[tauri::command]
#[cfg_attr(test, specta::specta)]
pub fn color_cover_accent_tokens(cover: CoverAccent, theme: Theme) -> AccentTokens {
    color::cover_accent_tokens(cover, theme)
}

/// The genre tile's glow from a stored palette's swatches.
#[tauri::command]
#[cfg_attr(test, specta::specta)]
pub fn color_cover_glow(dark_vibrant: Option<String>, vibrant: Option<String>, muted: Option<String>) -> Option<Rgb> {
    let swatch = |hex: Option<String>| hex.map(|hex| Swatch { hex, hsl: [0.0; 3], population: 0 });
    color::cover_glow(&Palette {
        dark_vibrant: swatch(dark_vibrant),
        vibrant: swatch(vibrant),
        muted: swatch(muted),
        ..Palette::default()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_commands_answer_as_the_core() {
        assert_eq!(color_cover_tone(vec![0; 16]), None);
        assert_eq!(color_accent_tokens(AccentId::Blue, Theme::Dark).accent, [29, 64, 148]);
        assert_eq!(color_cover_glow(None, None, None), None);
        assert!(color_cover_glow(None, Some("#ff0000".into()), None).is_some());
    }
}
