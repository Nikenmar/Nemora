//! Tauri bindings for tastemap.

use nemora_core::tastemap::TasteMap;
use nemora_shell::app::App;
use nemora_shell::commands::Res;
pub use nemora_shell::tastemap::TasteMapCache;
use tauri::State;

#[tauri::command]
#[cfg_attr(test, specta::specta)]
pub async fn taste_map(
    app: State<'_, App>,
    cache: State<'_, TasteMapCache>,
    options: Option<nemora_core::shuffle::Options>,
    intensity: Option<f64>,
    fresh: Option<bool>,
) -> Res<TasteMap> {
    nemora_shell::tastemap::taste_map(app.inner(), cache.inner(), options, intensity, fresh).await
}

#[tauri::command]
#[cfg_attr(test, specta::specta)]
pub async fn taste_map_rename(
    app: State<'_, App>,
    cache: State<'_, TasteMapCache>,
    island: usize,
    name: String,
) -> Res<()> {
    nemora_shell::tastemap::taste_map_rename(app.inner(), cache.inner(), island, name).await
}

#[tauri::command]
#[cfg_attr(test, specta::specta)]
pub async fn taste_map_session(app: State<'_, App>) -> Res<Vec<String>> {
    nemora_shell::tastemap::taste_map_session(app.inner()).await
}

#[tauri::command]
#[cfg_attr(test, specta::specta)]
pub async fn taste_map_journey(
    cache: State<'_, TasteMapCache>,
    from: String,
    to: String,
    length: Option<usize>,
) -> Res<Vec<String>> {
    nemora_shell::tastemap::taste_map_journey(cache.inner(), from, to, length).await
}
