//! Tauri bindings for window reveal.

#[tauri::command]
#[cfg_attr(test, specta::specta)]
pub fn window_conceal(window: tauri::Window, concealed: bool) -> Result<(), String> {
    nemora_shell::window_reveal::window_conceal(
        #[cfg(windows)]
        window.hwnd().map_err(|error| error.to_string())?,
        concealed,
    )
}
