//! Tauri bindings for appdata.

use nemora_shell::app::App;
use nemora_shell::commands::Res;
use serde_json::Value;
use tauri::{AppHandle, State};

#[tauri::command]
#[cfg_attr(test, specta::specta)]
pub async fn storage_usage(handle: AppHandle, app: State<'_, App>) -> Res<Value> {
    nemora_shell::appdata::storage_usage(handle.path().app_log_dir().ok(), app.inner()).await
}

#[tauri::command]
#[cfg_attr(test, specta::specta)]
pub fn appdata_export(app: State<'_, App>, folder: String, local_storage: String) -> Res<()> {
    nemora_shell::appdata::appdata_export(app.inner(), folder, local_storage)
}

#[tauri::command]
#[cfg_attr(test, specta::specta)]
pub fn appdata_import(app: State<'_, App>, folder: String) -> Res<Option<String>> {
    nemora_shell::appdata::appdata_import(app.inner(), folder)
}

#[tauri::command]
#[cfg_attr(test, specta::specta)]
pub fn appdata_reset(app: State<'_, App>) -> Res<()> {
    nemora_shell::appdata::appdata_reset(app.inner())
}

#[tauri::command]
#[cfg_attr(test, specta::specta)]
pub fn song_from_path(app: State<'_, App>, path: String) -> Res<Value> {
    nemora_shell::appdata::song_from_path(app.inner(), path)
}

use tauri::Manager;
