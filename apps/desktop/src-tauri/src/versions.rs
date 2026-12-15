//! Tauri bindings for versions.

use nemora_core::versions::Version;
use nemora_shell::app::App;
use nemora_shell::commands::Res;
use nemora_shell::versions::Saved;
use tauri::{AppHandle, State};

#[tauri::command]
#[cfg_attr(test, specta::specta)]
pub async fn version_create(handle: AppHandle, app: State<'_, App>, song_id: String, version: Version) -> Res<String> {
    nemora_shell::versions::version_create(crate::Desktop(handle), app.inner(), song_id, version).await
}

#[tauri::command]
#[cfg_attr(test, specta::specta)]
pub async fn version_rename(handle: AppHandle, app: State<'_, App>, version_id: i64, name: String) -> Res<()> {
    nemora_shell::versions::version_rename(crate::Desktop(handle), app.inner(), version_id, name).await
}

#[tauri::command]
#[cfg_attr(test, specta::specta)]
pub async fn version_update(handle: AppHandle, app: State<'_, App>, version_id: i64, sound: Version) -> Res<()> {
    nemora_shell::versions::version_update(crate::Desktop(handle), app.inner(), version_id, sound).await
}

#[tauri::command]
#[cfg_attr(test, specta::specta)]
pub async fn version_remove(handle: AppHandle, app: State<'_, App>, version_id: i64) -> Res<()> {
    nemora_shell::versions::version_remove(crate::Desktop(handle), app.inner(), version_id).await
}

#[tauri::command]
#[cfg_attr(test, specta::specta)]
pub async fn version_render(
    app: State<'_, App>,
    song_id: String,
    sound: Option<Version>,
    format: String,
    path: String,
) -> Res<Saved> {
    nemora_shell::versions::version_render(app.inner(), song_id, sound, format, path).await
}
