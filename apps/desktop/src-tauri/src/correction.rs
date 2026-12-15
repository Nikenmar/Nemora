//! Tauri bindings for correction.

use nemora_core::autoeq::Headphone;
use nemora_shell::app::App;
use nemora_shell::commands::Res;
use nemora_shell::correction::Preview;
use nemora_shell::engine::Engine;
use tauri::{AppHandle, State};

#[tauri::command]
#[cfg_attr(test, specta::specta)]
pub async fn autoeq_index(app: State<'_, App>, refresh: bool) -> Res<Vec<Headphone>> {
    nemora_shell::correction::autoeq_index(app.inner(), refresh).await
}

#[tauri::command]
#[cfg_attr(test, specta::specta)]
pub async fn autoeq_profile(headphone: Headphone) -> Res<String> {
    nemora_shell::correction::autoeq_profile(headphone).await
}

#[tauri::command]
#[cfg_attr(test, specta::specta)]
pub fn correction_preview(text: String) -> Res<Preview> {
    nemora_shell::correction::correction_preview(text)
}

#[tauri::command]
#[cfg_attr(test, specta::specta)]
pub fn engine_correction(handle: AppHandle, engine: State<'_, Engine>, text: Option<String>) -> Res<()> {
    nemora_shell::correction::engine_correction(crate::Desktop(handle), engine.inner(), text)
}
