//! Tauri bindings for window backdrop.

use nemora_shell::window_backdrop::{DARK, LIGHT};

#[tauri::command]
#[cfg_attr(test, specta::specta)]
pub fn window_backdrop_set(is_dark: bool) {
    nemora_shell::window_backdrop::window_backdrop_set(is_dark)
}

/// The canvas of a theme as a Tauri colour, for the window and webview layers.
pub fn colour(is_dark: bool) -> tauri::webview::Color {
    let c = if is_dark { DARK } else { LIGHT };
    tauri::webview::Color((c >> 16) as u8, (c >> 8) as u8, c as u8, 0xff)
}

pub fn install(window: &tauri::WebviewWindow, is_dark: bool) -> Result<(), String> {
    nemora_shell::window_backdrop::install(
        #[cfg(windows)]
        window.hwnd().map_err(|error| format!("no window handle: {error}"))?,
        is_dark,
    )
}
