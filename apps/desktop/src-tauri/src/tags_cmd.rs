//! Tauri bindings for tags cmd.

use nemora_shell::app::App;
use nemora_shell::commands::Res;
use nemora_shell::tags_cmd::SongFileDetails;
use serde_json::Value;
use tauri::{AppHandle, State};

#[tauri::command]
#[cfg_attr(test, specta::specta)]
pub async fn song_file_details(path: String) -> Res<SongFileDetails> {
    nemora_shell::tags_cmd::song_file_details(path).await
}

#[tauri::command]
#[cfg_attr(test, specta::specta)]
pub fn tags_get(app: State<'_, App>, song_id_or_path: String, is_known_source: bool) -> Res<Value> {
    nemora_shell::tags_cmd::tags_get(app.inner(), song_id_or_path, is_known_source)
}

#[tauri::command]
#[cfg_attr(test, specta::specta)]
pub async fn tags_update(
    handle: AppHandle,
    app: State<'_, App>,
    song_id_or_path: String,
    tags: Value,
    is_known_source: bool,
) -> Res<Value> {
    nemora_shell::tags_cmd::tags_update(crate::Desktop(handle), app.inner(), song_id_or_path, tags, is_known_source)
        .await
}

#[tauri::command]
#[cfg_attr(test, specta::specta)]
pub async fn song_reparse(handle: AppHandle, app: State<'_, App>, path: String) -> Res<Value> {
    nemora_shell::tags_cmd::song_reparse(crate::Desktop(handle), app.inner(), path).await
}

#[tauri::command]
#[cfg_attr(test, specta::specta)]
pub fn artwork_save(app: State<'_, App>, source: String, destination: String) -> Res<()> {
    nemora_shell::tags_cmd::artwork_save(app.inner(), source, destination)
}

#[tauri::command]
#[cfg_attr(test, specta::specta)]
pub fn artist_duplicates(app: State<'_, App>, artist_name: String) -> Res<Vec<Value>> {
    nemora_shell::tags_cmd::artist_duplicates(app.inner(), artist_name)
}

#[tauri::command]
#[cfg_attr(test, specta::specta)]
pub async fn artist_resolve_duplicates(
    handle: AppHandle,
    app: State<'_, App>,
    selected_artist_id: String,
    duplicate_ids: Vec<String>,
) -> Res<Value> {
    nemora_shell::tags_cmd::artist_resolve_duplicates(
        crate::Desktop(handle),
        app.inner(),
        selected_artist_id,
        duplicate_ids,
    )
    .await
}

#[tauri::command]
#[cfg_attr(test, specta::specta)]
pub async fn artist_resolve_separate(
    handle: AppHandle,
    app: State<'_, App>,
    separate_artist_id: String,
    separate_artist_names: Vec<String>,
) -> Res<Value> {
    nemora_shell::tags_cmd::artist_resolve_separate(
        crate::Desktop(handle),
        app.inner(),
        separate_artist_id,
        separate_artist_names,
    )
    .await
}

#[tauri::command]
#[cfg_attr(test, specta::specta)]
pub async fn artist_resolve_featuring(
    handle: AppHandle,
    app: State<'_, App>,
    song_id: String,
    feat_artist_names: Vec<String>,
    remove_feat_info_in_title: Option<bool>,
) -> Res<Value> {
    nemora_shell::tags_cmd::artist_resolve_featuring(
        crate::Desktop(handle),
        app.inner(),
        song_id,
        feat_artist_names,
        remove_feat_info_in_title,
    )
    .await
}
