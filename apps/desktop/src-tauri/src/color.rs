//! Tauri bindings for color.

use nemora_core::color::{AccentId, AccentTokens, CoverAccent, CoverTone, Rgb, Theme};

#[tauri::command]
#[cfg_attr(test, specta::specta)]
pub fn color_cover_tone(pixels: Vec<u8>) -> Option<CoverTone> {
    nemora_shell::color::color_cover_tone(pixels)
}

#[tauri::command]
#[cfg_attr(test, specta::specta)]
pub fn color_accent_tokens(id: AccentId, theme: Theme) -> AccentTokens {
    nemora_shell::color::color_accent_tokens(id, theme)
}

#[tauri::command]
#[cfg_attr(test, specta::specta)]
pub fn color_cover_accent_tokens(cover: CoverAccent, theme: Theme) -> AccentTokens {
    nemora_shell::color::color_cover_accent_tokens(cover, theme)
}

#[tauri::command]
#[cfg_attr(test, specta::specta)]
pub fn color_cover_glow(dark_vibrant: Option<String>, vibrant: Option<String>, muted: Option<String>) -> Option<Rgb> {
    nemora_shell::color::color_cover_glow(dark_vibrant, vibrant, muted)
}
