//! Tauri bindings for commands.

use nemora_shell::app::{App, DefaultArtwork};
use nemora_shell::commands::{
    Count, LibraryCounts, LikesChanged, OrderedSongKeys, PlaylistAddResult, SearchPreviewLimits, SessionInput,
    StoredLyrics,
};
pub use nemora_shell::commands::{Outcome, Res, Success};
use serde_json::Value;
use tauri::{AppHandle, State};

#[tauri::command]
#[cfg_attr(test, specta::specta)]
pub fn app_hydrate(app: State<'_, App>, defaults: DefaultArtwork) -> Res<Value> {
    nemora_shell::commands::app_hydrate(app.inner(), defaults)
}

#[tauri::command]
#[cfg_attr(test, specta::specta)]
pub fn user_data_get(app: State<'_, App>) -> Res<Value> {
    nemora_shell::commands::user_data_get(app.inner())
}

#[tauri::command]
#[cfg_attr(test, specta::specta)]
pub fn user_data_set(app: State<'_, App>, key: String, value: Value) -> Res<()> {
    nemora_shell::commands::user_data_set(app.inner(), key, value)
}

#[tauri::command]
#[cfg_attr(test, specta::specta)]
pub fn legacy_import_state(app: State<'_, App>) -> Res<Value> {
    nemora_shell::commands::legacy_import_state(app.inner())
}

#[tauri::command]
#[cfg_attr(test, specta::specta)]
pub async fn library_counts(handle: AppHandle) -> Res<LibraryCounts> {
    nemora_shell::commands::library_counts(crate::Desktop(handle)).await
}

#[tauri::command]
#[cfg_attr(test, specta::specta)]
pub async fn library_songs(
    handle: AppHandle,
    sort_type: Option<String>,
    filter_type: Option<String>,
    start: Option<i64>,
    end: Option<i64>,
    today: String,
) -> Res<Value> {
    nemora_shell::commands::library_songs(crate::Desktop(handle), sort_type, filter_type, start, end, today).await
}

#[tauri::command]
#[cfg_attr(test, specta::specta)]
pub async fn library_song_keys(
    handle: AppHandle,
    sort_type: Option<String>,
    filter_type: Option<String>,
    start: Option<i64>,
    end: Option<i64>,
    today: String,
) -> Res<OrderedSongKeys> {
    nemora_shell::commands::library_song_keys(crate::Desktop(handle), sort_type, filter_type, start, end, today).await
}

#[tauri::command]
#[cfg_attr(test, specta::specta)]
pub async fn library_song_info(
    handle: AppHandle,
    song_ids: Vec<String>,
    sort_type: Option<String>,
    filter_type: Option<String>,
    limit: Option<usize>,
    preserve_id_order: Option<bool>,
    today: String,
) -> Res<Vec<Value>> {
    nemora_shell::commands::library_song_info(
        crate::Desktop(handle),
        song_ids,
        sort_type,
        filter_type,
        limit,
        preserve_id_order,
        today,
    )
    .await
}

#[tauri::command]
#[cfg_attr(test, specta::specta)]
pub async fn library_song_for_playback(handle: AppHandle, song_id: String) -> Res<Value> {
    nemora_shell::commands::library_song_for_playback(crate::Desktop(handle), song_id).await
}

#[tauri::command]
#[cfg_attr(test, specta::specta)]
pub fn artists_toggle_like(
    handle: AppHandle,
    app: State<'_, App>,
    artist_ids: Vec<String>,
    like: Option<bool>,
) -> Res<LikesChanged> {
    nemora_shell::commands::artists_toggle_like(crate::Desktop(handle), app.inner(), artist_ids, like)
}

#[tauri::command]
#[cfg_attr(test, specta::specta)]
pub fn artist_set_online_artworks(
    handle: AppHandle,
    app: State<'_, App>,
    artist_id: String,
    artworks: Value,
) -> Res<()> {
    nemora_shell::commands::artist_set_online_artworks(crate::Desktop(handle), app.inner(), artist_id, artworks)
}

#[tauri::command]
#[cfg_attr(test, specta::specta)]
pub async fn library_artists(
    handle: AppHandle,
    ids_or_names: Option<Vec<String>>,
    sort_type: Option<String>,
    filter_type: Option<String>,
    limit: Option<usize>,
) -> Res<Vec<Value>> {
    nemora_shell::commands::library_artists(crate::Desktop(handle), ids_or_names, sort_type, filter_type, limit).await
}

#[tauri::command]
#[cfg_attr(test, specta::specta)]
pub async fn library_albums(
    handle: AppHandle,
    ids_or_titles: Option<Vec<String>>,
    sort_type: Option<String>,
) -> Res<Vec<Value>> {
    nemora_shell::commands::library_albums(crate::Desktop(handle), ids_or_titles, sort_type).await
}

#[tauri::command]
#[cfg_attr(test, specta::specta)]
pub async fn library_genres(
    handle: AppHandle,
    ids_or_names: Option<Vec<String>>,
    sort_type: Option<String>,
) -> Res<Vec<Value>> {
    nemora_shell::commands::library_genres(crate::Desktop(handle), ids_or_names, sort_type).await
}

#[tauri::command]
#[cfg_attr(test, specta::specta)]
pub async fn library_playlists(
    handle: AppHandle,
    ids: Option<Vec<String>>,
    sort_type: Option<String>,
    mutable_only: Option<bool>,
) -> Res<Vec<Value>> {
    nemora_shell::commands::library_playlists(crate::Desktop(handle), ids, sort_type, mutable_only).await
}

#[tauri::command]
#[cfg_attr(test, specta::specta)]
pub async fn library_search(handle: AppHandle, filter: String, value: String) -> Res<Value> {
    nemora_shell::commands::library_search(crate::Desktop(handle), filter, value).await
}

#[tauri::command]
#[cfg_attr(test, specta::specta)]
pub async fn library_search_preview(
    handle: AppHandle,
    filter: String,
    value: String,
    limits: SearchPreviewLimits,
) -> Res<Value> {
    nemora_shell::commands::library_search_preview(crate::Desktop(handle), filter, value, limits).await
}

#[tauri::command]
#[cfg_attr(test, specta::specta)]
pub async fn library_search_song_keys(handle: AppHandle, filter: String, value: String) -> Res<OrderedSongKeys> {
    nemora_shell::commands::library_search_song_keys(crate::Desktop(handle), filter, value).await
}

#[tauri::command]
#[cfg_attr(test, specta::specta)]
pub fn playlist_create(
    handle: AppHandle,
    app: State<'_, App>,
    name: String,
    song_ids: Option<Vec<String>>,
    artwork_path: Option<String>,
) -> Res<Value> {
    nemora_shell::commands::playlist_create(crate::Desktop(handle), app.inner(), name, song_ids, artwork_path)
}

#[tauri::command]
#[cfg_attr(test, specta::specta)]
pub fn playlist_add_songs(
    handle: AppHandle,
    app: State<'_, App>,
    playlist_id: String,
    song_ids: Vec<String>,
) -> Res<PlaylistAddResult> {
    nemora_shell::commands::playlist_add_songs(crate::Desktop(handle), app.inner(), playlist_id, song_ids)
}

#[tauri::command]
#[cfg_attr(test, specta::specta)]
pub fn playlist_rename(handle: AppHandle, app: State<'_, App>, playlist_id: String, name: String) -> Res<()> {
    nemora_shell::commands::playlist_rename(crate::Desktop(handle), app.inner(), playlist_id, name)
}

#[tauri::command]
#[cfg_attr(test, specta::specta)]
pub fn playlist_remove(handle: AppHandle, app: State<'_, App>, playlist_ids: Vec<String>) -> Res<bool> {
    nemora_shell::commands::playlist_remove(crate::Desktop(handle), app.inner(), playlist_ids)
}

#[tauri::command]
#[cfg_attr(test, specta::specta)]
pub fn playlist_remove_song(
    handle: AppHandle,
    app: State<'_, App>,
    playlist_id: String,
    song_id: String,
) -> Res<Success> {
    nemora_shell::commands::playlist_remove_song(crate::Desktop(handle), app.inner(), playlist_id, song_id)
}

#[tauri::command]
#[cfg_attr(test, specta::specta)]
pub fn playlist_set_artwork(handle: AppHandle, app: State<'_, App>, playlist_id: String, path: String) -> Res<Value> {
    nemora_shell::commands::playlist_set_artwork(crate::Desktop(handle), app.inner(), playlist_id, path)
}

#[tauri::command]
#[cfg_attr(test, specta::specta)]
pub fn playlist_import(handle: AppHandle, app: State<'_, App>, path: String) -> Res<()> {
    nemora_shell::commands::playlist_import(crate::Desktop(handle), app.inner(), path)
}

#[tauri::command]
#[cfg_attr(test, specta::specta)]
pub fn playlist_export(handle: AppHandle, app: State<'_, App>, playlist_id: String, path: String) -> Res<()> {
    nemora_shell::commands::playlist_export(crate::Desktop(handle), app.inner(), playlist_id, path)
}

#[tauri::command]
#[cfg_attr(test, specta::specta)]
pub fn history_clear(handle: AppHandle, app: State<'_, App>, now: i64) -> Res<Success> {
    nemora_shell::commands::history_clear(crate::Desktop(handle), app.inner(), now)
}

#[tauri::command]
#[cfg_attr(test, specta::specta)]
pub fn rediscover_refresh(
    handle: AppHandle,
    app: State<'_, App>,
    threshold_days: Option<i64>,
    today: String,
) -> Res<Count> {
    nemora_shell::commands::rediscover_refresh(crate::Desktop(handle), app.inner(), threshold_days, today)
}

#[tauri::command]
#[cfg_attr(test, specta::specta)]
pub async fn lyrics_get(app: State<'_, App>, path: String, network: bool) -> Res<Option<StoredLyrics>> {
    nemora_shell::commands::lyrics_get(app.inner(), path, network).await
}

#[tauri::command]
#[cfg_attr(test, specta::specta)]
pub fn lyrics_store_found(
    handle: AppHandle,
    app: State<'_, App>,
    path: String,
    text: String,
    source: String,
) -> Res<bool> {
    nemora_shell::commands::lyrics_store_found(crate::Desktop(handle), app.inner(), path, text, source)
}

#[tauri::command]
#[cfg_attr(test, specta::specta)]
pub fn lyrics_save(handle: AppHandle, app: State<'_, App>, path: String, text: String) -> Res<bool> {
    nemora_shell::commands::lyrics_save(crate::Desktop(handle), app.inner(), path, text)
}

#[tauri::command]
#[cfg_attr(test, specta::specta)]
pub async fn stats_dashboard(handle: AppHandle, time_range: String, today: String) -> Res<Value> {
    nemora_shell::commands::stats_dashboard(crate::Desktop(handle), time_range, today).await
}

#[tauri::command]
#[cfg_attr(test, specta::specta)]
pub fn stats_export(app: State<'_, App>, path: String, tier_shuffle_intensity: Option<f64>, now: i64) -> Res<Success> {
    nemora_shell::commands::stats_export(app.inner(), path, tier_shuffle_intensity, now)
}

#[tauri::command]
#[cfg_attr(test, specta::specta)]
pub fn stats_import(handle: AppHandle, app: State<'_, App>, path: String) -> Res<Value> {
    nemora_shell::commands::stats_import(crate::Desktop(handle), app.inner(), path)
}

#[tauri::command]
#[cfg_attr(test, specta::specta)]
pub fn stats_recap(app: State<'_, App>, period: Value, utc_offset_min: i64) -> Res<Value> {
    nemora_shell::commands::stats_recap(app.inner(), period, utc_offset_min)
}

#[tauri::command]
#[cfg_attr(test, specta::specta)]
pub async fn play_record(handle: AppHandle, app: State<'_, App>, session: SessionInput) -> Res<Value> {
    nemora_shell::commands::play_record(crate::Desktop(handle), app.inner(), session).await
}

#[tauri::command]
#[cfg_attr(test, specta::specta)]
pub fn favorites_toggle(
    handle: AppHandle,
    app: State<'_, App>,
    song_ids: Vec<String>,
    like: Option<bool>,
) -> Res<LikesChanged> {
    nemora_shell::commands::favorites_toggle(crate::Desktop(handle), app.inner(), song_ids, like)
}

#[tauri::command]
#[cfg_attr(test, specta::specta)]
pub fn library_blacklist(app: State<'_, App>) -> Res<Value> {
    nemora_shell::commands::library_blacklist(app.inner())
}

#[tauri::command]
#[cfg_attr(test, specta::specta)]
pub fn blacklist_songs(handle: AppHandle, app: State<'_, App>, song_ids: Vec<String>, value: bool) -> Res<()> {
    nemora_shell::commands::blacklist_songs(crate::Desktop(handle), app.inner(), song_ids, value)
}

#[tauri::command]
#[cfg_attr(test, specta::specta)]
pub fn blacklist_folders(
    handle: AppHandle,
    app: State<'_, App>,
    folder_paths: Vec<String>,
    value: Option<bool>,
) -> Res<()> {
    nemora_shell::commands::blacklist_folders(crate::Desktop(handle), app.inner(), folder_paths, value)
}

#[tauri::command]
#[cfg_attr(test, specta::specta)]
pub fn library_folder_structures(app: State<'_, App>) -> Res<Vec<Value>> {
    nemora_shell::commands::library_folder_structures(app.inner())
}

#[tauri::command]
#[cfg_attr(test, specta::specta)]
pub async fn library_folders(
    handle: AppHandle,
    folder_paths: Option<Vec<String>>,
    sort_type: Option<String>,
) -> Res<Vec<Value>> {
    nemora_shell::commands::library_folders(crate::Desktop(handle), folder_paths, sort_type).await
}

#[tauri::command]
#[cfg_attr(test, specta::specta)]
pub async fn folders_add(handle: AppHandle, app: State<'_, App>, paths: Vec<String>) -> Res<Vec<Value>> {
    nemora_shell::commands::folders_add(crate::Desktop(handle), app.inner(), paths).await
}

#[tauri::command]
#[cfg_attr(test, specta::specta)]
pub fn folders_remove(handle: AppHandle, app: State<'_, App>, path: String) -> Res<()> {
    nemora_shell::commands::folders_remove(crate::Desktop(handle), app.inner(), path)
}

#[tauri::command]
#[cfg_attr(test, specta::specta)]
pub async fn songs_delete_files(
    handle: AppHandle,
    app: State<'_, App>,
    paths: Vec<String>,
    permanent: bool,
) -> Res<Outcome> {
    nemora_shell::commands::songs_delete_files(crate::Desktop(handle), app.inner(), paths, permanent).await
}

#[tauri::command]
#[cfg_attr(test, specta::specta)]
pub async fn library_rescan(handle: AppHandle, app: State<'_, App>) -> Res<Value> {
    nemora_shell::commands::library_rescan(crate::Desktop(handle), app.inner()).await
}

#[tauri::command]
#[cfg_attr(test, specta::specta)]
pub async fn library_listening(handle: AppHandle, song_ids: Vec<String>) -> Res<Vec<Value>> {
    nemora_shell::commands::library_listening(crate::Desktop(handle), song_ids).await
}

pub use nemora_shell::commands::{albums_of, artists_of, fail, genres_of, rows_for, stored_rediscover, view};
pub fn notify(handle: &AppHandle, types: &[&str]) {
    nemora_shell::commands::notify(&crate::Desktop(handle.clone()), types);
}
pub fn report_partial_scan(
    handle: &AppHandle,
    app: &App,
    report: &nemora_core::scan::ScanReport,
    background: bool,
) -> bool {
    nemora_shell::commands::report_partial_scan(&crate::Desktop(handle.clone()), app, report, background)
}
