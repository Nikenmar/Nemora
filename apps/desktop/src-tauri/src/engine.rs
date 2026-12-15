//! Tauri bindings for engine.

use nemora_shell::app::App;
use nemora_shell::commands::Res;
pub use nemora_shell::engine::Engine;
use tauri::{AppHandle, State};

#[tauri::command]
#[cfg_attr(test, specta::specta)]
pub fn engine_load(
    handle: AppHandle,
    engine: State<'_, Engine>,
    token: u64,
    source: String,
    play: bool,
    at: f64,
) -> Res<()> {
    nemora_shell::engine::engine_load(crate::Desktop(handle), engine.inner(), token, source, play, at)
}

#[tauri::command]
#[cfg_attr(test, specta::specta)]
pub fn engine_queue_next(
    handle: AppHandle,
    engine: State<'_, Engine>,
    app: State<'_, App>,
    token: u64,
    song_id: Option<String>,
) -> Res<Option<String>> {
    nemora_shell::engine::engine_queue_next(crate::Desktop(handle), engine.inner(), app.inner(), token, song_id)
}

#[tauri::command]
#[cfg_attr(test, specta::specta)]
pub fn engine_play(handle: AppHandle, engine: State<'_, Engine>) -> Res<()> {
    nemora_shell::engine::engine_play(crate::Desktop(handle), engine.inner())
}

#[tauri::command]
#[cfg_attr(test, specta::specta)]
pub fn engine_pause(handle: AppHandle, engine: State<'_, Engine>) -> Res<()> {
    nemora_shell::engine::engine_pause(crate::Desktop(handle), engine.inner())
}

#[tauri::command]
#[cfg_attr(test, specta::specta)]
pub fn engine_seek(handle: AppHandle, engine: State<'_, Engine>, seconds: f64) -> Res<()> {
    nemora_shell::engine::engine_seek(crate::Desktop(handle), engine.inner(), seconds)
}

#[tauri::command]
#[cfg_attr(test, specta::specta)]
pub fn engine_stop(handle: AppHandle, engine: State<'_, Engine>) -> Res<()> {
    nemora_shell::engine::engine_stop(crate::Desktop(handle), engine.inner())
}

#[tauri::command]
#[cfg_attr(test, specta::specta)]
pub fn engine_volume(handle: AppHandle, engine: State<'_, Engine>, percent: f64, muted: bool) -> Res<()> {
    nemora_shell::engine::engine_volume(crate::Desktop(handle), engine.inner(), percent, muted)
}

#[tauri::command]
#[cfg_attr(test, specta::specta)]
pub fn engine_equalizer(handle: AppHandle, engine: State<'_, Engine>, gains: [f64; 10]) -> Res<()> {
    nemora_shell::engine::engine_equalizer(crate::Desktop(handle), engine.inner(), gains)
}

#[tauri::command]
#[cfg_attr(test, specta::specta)]
pub fn engine_varispeed(handle: AppHandle, engine: State<'_, Engine>, factor: f64) -> Res<()> {
    nemora_shell::engine::engine_varispeed(crate::Desktop(handle), engine.inner(), factor)
}

#[tauri::command]
#[cfg_attr(test, specta::specta)]
pub fn engine_clipped() -> bool {
    nemora_shell::engine::engine_clipped()
}

#[tauri::command]
#[cfg_attr(test, specta::specta)]
pub fn engine_reverb(handle: AppHandle, engine: State<'_, Engine>, amount: f64, size: String) -> Res<()> {
    nemora_shell::engine::engine_reverb(crate::Desktop(handle), engine.inner(), amount, size)
}

#[tauri::command]
#[cfg_attr(test, specta::specta)]
pub fn engine_speed(handle: AppHandle, engine: State<'_, Engine>, speed: f64) -> Res<()> {
    nemora_shell::engine::engine_speed(crate::Desktop(handle), engine.inner(), speed)
}
