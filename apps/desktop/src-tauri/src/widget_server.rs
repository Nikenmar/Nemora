//! Tauri bindings for widget server.

use nemora_shell::widget_server::WidgetStateInput;

#[tauri::command]
#[cfg_attr(test, specta::specta)]
pub async fn widget_set_state(state: WidgetStateInput) -> Result<(), String> {
    nemora_shell::widget_server::widget_set_state(state).await
}

#[tauri::command]
#[cfg_attr(test, specta::specta)]
pub async fn widget_set_enabled(enabled: bool) -> Result<(), String> {
    nemora_shell::widget_server::widget_set_enabled(enabled).await
}
