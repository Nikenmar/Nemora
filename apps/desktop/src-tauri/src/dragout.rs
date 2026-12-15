//! Tauri bindings for dragout.

use tauri::{AppHandle, Manager};

#[tauri::command]
#[cfg_attr(test, specta::specta)]
pub async fn start_file_drag(app: AppHandle, paths: Vec<String>, artwork: Option<String>) -> Result<(), String> {
    let start = nemora_shell::dragout::prepare_file_drag(|| app.get_webview_window("main"), paths, artwork)?;
    app.run_on_main_thread(start).map_err(|error| format!("could not start the drag: {error}"))
}
