//! Tauri bindings for window state.

use nemora_shell::window_state::Rect;

#[tauri::command]
#[cfg_attr(test, specta::specta)]
pub async fn clamp_rect_to_single_monitor(window: tauri::Window, rect: Rect) -> Result<Rect, String> {
    nemora_shell::window_state::clamp_rect_to_single_monitor(
        #[cfg(windows)]
        window.hwnd().map_err(|error| error.to_string())?,
        rect,
    )
}
