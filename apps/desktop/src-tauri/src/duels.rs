//! Tauri bindings for duels.

use nemora_shell::app::App;
use nemora_shell::commands::{Outcome, Res, Success};
use nemora_shell::duels::SkipContext;
use serde_json::Value;
use std::collections::HashMap;
use tauri::{AppHandle, State};

#[tauri::command]
#[cfg_attr(test, specta::specta)]
pub async fn duel_pair(app: State<'_, App>, pinned_song_id: Option<String>, teach: Option<bool>) -> Res<Value> {
    nemora_shell::duels::duel_pair(app.inner(), pinned_song_id, teach).await
}

#[tauri::command]
#[cfg_attr(test, specta::specta)]
pub async fn skip_context(app: State<'_, App>) -> Res<SkipContext> {
    nemora_shell::duels::skip_context(app.inner()).await
}

#[tauri::command]
#[cfg_attr(test, specta::specta)]
pub async fn tier_suggestions(app: State<'_, App>) -> Res<Vec<nemora_core::suggest::TierSuggestion>> {
    nemora_shell::duels::tier_suggestions(app.inner()).await
}

#[tauri::command]
#[cfg_attr(test, specta::specta)]
pub async fn tier_suggestion_apply(
    handle: AppHandle,
    app: State<'_, App>,
    tierlist_id: String,
    song_id: String,
    to: usize,
) -> Res<bool> {
    nemora_shell::duels::tier_suggestion_apply(crate::Desktop(handle), app.inner(), tierlist_id, song_id, to).await
}

#[tauri::command]
#[cfg_attr(test, specta::specta)]
pub async fn tier_suggestion_dismiss(app: State<'_, App>, tierlist_id: String, song_id: String, to: usize) -> Res<()> {
    nemora_shell::duels::tier_suggestion_dismiss(app.inner(), tierlist_id, song_id, to).await
}

#[tauri::command]
#[cfg_attr(test, specta::specta)]
pub fn duel_pair_by_ids(app: State<'_, App>, song_a_id: String, song_b_id: String) -> Res<Value> {
    nemora_shell::duels::duel_pair_by_ids(app.inner(), song_a_id, song_b_id)
}

#[tauri::command]
#[cfg_attr(test, specta::specta)]
pub fn duel_select_anchor(
    app: State<'_, App>,
    candidates: Vec<Value>,
    excluded: Option<Vec<String>>,
) -> Res<Option<String>> {
    nemora_shell::duels::duel_select_anchor(app.inner(), candidates, excluded)
}

#[tauri::command]
#[cfg_attr(test, specta::specta)]
pub fn duel_submit(
    handle: AppHandle,
    app: State<'_, App>,
    song_a_id: String,
    song_b_id: String,
    winner_id: String,
) -> Res<Value> {
    nemora_shell::duels::duel_submit(crate::Desktop(handle), app.inner(), song_a_id, song_b_id, winner_id)
}

#[tauri::command]
#[cfg_attr(test, specta::specta)]
pub fn duel_skip(app: State<'_, App>, song_a_id: String, song_b_id: String, reason: Option<String>) -> Res<()> {
    nemora_shell::duels::duel_skip(app.inner(), song_a_id, song_b_id, reason)
}

#[tauri::command]
#[cfg_attr(test, specta::specta)]
pub fn tournament_start(app: State<'_, App>, size: u32) -> Res<Value> {
    nemora_shell::duels::tournament_start(app.inner(), size)
}

#[tauri::command]
#[cfg_attr(test, specta::specta)]
pub fn tournament_resume(app: State<'_, App>) -> Res<Value> {
    nemora_shell::duels::tournament_resume(app.inner())
}

#[tauri::command]
#[cfg_attr(test, specta::specta)]
pub fn tournament_overview(app: State<'_, App>) -> Res<Value> {
    nemora_shell::duels::tournament_overview(app.inner())
}

#[tauri::command]
#[cfg_attr(test, specta::specta)]
pub fn tournament_submit(
    handle: AppHandle,
    app: State<'_, App>,
    match_id: String,
    winner_song_id: String,
) -> Res<Value> {
    nemora_shell::duels::tournament_submit(crate::Desktop(handle), app.inner(), match_id, winner_song_id)
}

#[tauri::command]
#[cfg_attr(test, specta::specta)]
pub async fn tierlists_list(
    app: State<'_, App>,
    ids: Option<Vec<String>>,
    sort_type: Option<String>,
) -> Res<Vec<Value>> {
    nemora_shell::duels::tierlists_list(app.inner(), ids, sort_type).await
}

#[tauri::command]
#[cfg_attr(test, specta::specta)]
pub fn tierlist_add(
    handle: AppHandle,
    app: State<'_, App>,
    name: String,
    source_playlist_ids: Option<Vec<String>>,
    label_mode: Option<String>,
    source_folder_paths: Option<Vec<String>>,
) -> Res<Value> {
    nemora_shell::duels::tierlist_add(
        crate::Desktop(handle),
        app.inner(),
        name,
        source_playlist_ids,
        label_mode,
        source_folder_paths,
    )
}

#[tauri::command]
#[cfg_attr(test, specta::specta)]
pub fn tierlist_save(handle: AppHandle, app: State<'_, App>, tierlist: Value) -> Res<Outcome> {
    nemora_shell::duels::tierlist_save(crate::Desktop(handle), app.inner(), tierlist)
}

#[tauri::command]
#[cfg_attr(test, specta::specta)]
pub fn tierlists_remove(handle: AppHandle, app: State<'_, App>, ids: Vec<String>) -> Res<Success> {
    nemora_shell::duels::tierlists_remove(crate::Desktop(handle), app.inner(), ids)
}

#[tauri::command]
#[cfg_attr(test, specta::specta)]
pub fn tierlist_artworks(app: State<'_, App>, song_ids: Vec<String>) -> Res<HashMap<String, String>> {
    nemora_shell::duels::tierlist_artworks(app.inner(), song_ids)
}

#[tauri::command]
#[cfg_attr(test, specta::specta)]
pub async fn shuffle_data(
    app: State<'_, App>,
    taste_map: State<'_, crate::tastemap::TasteMapCache>,
    song_ids: Vec<String>,
    intensity: Option<f64>,
    options: Option<nemora_core::shuffle::Options>,
    steering: Option<nemora_core::shuffle::Steering>,
) -> Res<Value> {
    nemora_shell::duels::shuffle_data(app.inner(), taste_map.inner(), song_ids, intensity, options, steering).await
}

#[tauri::command]
#[cfg_attr(test, specta::specta)]
pub async fn shuffle_explain(
    app: State<'_, App>,
    song_ids: Vec<String>,
    intensity: Option<f64>,
    options: Option<nemora_core::shuffle::Options>,
) -> Res<Value> {
    nemora_shell::duels::shuffle_explain(app.inner(), song_ids, intensity, options).await
}
