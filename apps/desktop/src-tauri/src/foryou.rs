//! Tauri bindings for foryou.

use nemora_core::shuffle::Options;
use nemora_core::smartlists::Mix;
use nemora_shell::app::App;
use nemora_shell::commands::Res;
use nemora_shell::foryou::SmartList;
use nemora_shell::tastemap::TasteMapCache;
use tauri::State;

#[tauri::command]
#[cfg_attr(test, specta::specta)]
pub async fn smart_lists(
    app: State<'_, App>,
    cache: State<'_, TasteMapCache>,
    options: Option<Options>,
    intensity: Option<f64>,
) -> Res<Vec<SmartList>> {
    nemora_shell::foryou::smart_lists(app.inner(), cache.inner(), options, intensity).await
}

#[tauri::command]
#[cfg_attr(test, specta::specta)]
pub async fn mix_of_day(
    app: State<'_, App>,
    cache: State<'_, TasteMapCache>,
    today: String,
    fresh: Option<bool>,
    options: Option<Options>,
    intensity: Option<f64>,
) -> Res<Mix> {
    nemora_shell::foryou::mix_of_day(app.inner(), cache.inner(), today, fresh, options, intensity).await
}

#[tauri::command]
#[cfg_attr(test, specta::specta)]
pub async fn stats_insights(
    app: State<'_, App>,
    cache: State<'_, TasteMapCache>,
) -> Res<Vec<nemora_core::insights::Insight>> {
    nemora_shell::foryou::stats_insights(app.inner(), cache.inner()).await
}
