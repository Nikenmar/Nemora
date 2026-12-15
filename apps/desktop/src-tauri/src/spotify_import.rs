//! Tauri bindings for spotify import.

use nemora_shell::app::App;
use nemora_shell::commands::Res;
use nemora_shell::spotify_import::SpotifyPreview;
use tauri::State;

#[tauri::command]
#[cfg_attr(test, specta::specta)]
pub async fn spotify_playlist_preview(app: State<'_, App>, link: String) -> Res<SpotifyPreview> {
    nemora_shell::spotify_import::spotify_playlist_preview(app.inner(), link).await
}

#[tauri::command]
#[cfg_attr(test, specta::specta)]
pub async fn spotify_cover(id: String, url: String) -> Res<String> {
    nemora_shell::spotify_import::spotify_cover(id, url).await
}
