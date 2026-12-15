//! Tauri bindings for visuals.

use nemora_shell::app::App;
use nemora_shell::commands::Res;
use nemora_shell::visuals::Visuals;
use tauri::State;
use tauri::ipc::Response;

#[tauri::command]
pub async fn track_visuals(app: State<'_, App>, visuals: State<'_, Visuals>, song_id: String) -> Res<Response> {
    nemora_shell::visuals::track_visuals(app.inner(), visuals.inner(), song_id).await.map(Response::new)
}
