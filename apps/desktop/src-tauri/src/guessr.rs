//! Tauri bindings for guessr.

use nemora_shell::app::App;
use nemora_shell::commands::Res;
use serde_json::Value;
use tauri::State;

#[tauri::command]
#[cfg_attr(test, specta::specta)]
pub fn guessr_pools(app: State<'_, App>) -> Res<Vec<Value>> {
    nemora_shell::guessr::guessr_pools(app.inner())
}

#[tauri::command]
#[cfg_attr(test, specta::specta)]
pub async fn song_moments(app: State<'_, App>, song_id: String) -> Res<Vec<(i64, i64)>> {
    nemora_shell::guessr::song_moments(app.inner(), song_id).await
}

#[tauri::command]
#[cfg_attr(test, specta::specta)]
pub async fn guessr_record(
    app: State<'_, App>,
    song_id: String,
    attempts: Option<u8>,
    pool_kind: Option<String>,
) -> Res<()> {
    nemora_shell::guessr::guessr_record(app.inner(), song_id, attempts, pool_kind).await
}

#[tauri::command]
#[cfg_attr(test, specta::specta)]
pub fn guessr_round(app: State<'_, App>, options: Value) -> Res<Value> {
    nemora_shell::guessr::guessr_round(app.inner(), options)
}

#[tauri::command]
#[cfg_attr(test, specta::specta)]
pub fn guessr_search(app: State<'_, App>, query: String, limit: Option<usize>, offset: Option<usize>) -> Res<Value> {
    nemora_shell::guessr::guessr_search(app.inner(), query, limit, offset)
}
