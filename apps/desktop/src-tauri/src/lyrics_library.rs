//! Tauri bindings for lyrics library.

use nemora_shell::app::App;
use nemora_shell::commands::Res;
use nemora_shell::lyrics_library::{LyricsIndex, LyricsJob, LyricsLibraryStatus};
use tauri::{AppHandle, State};

#[tauri::command]
#[cfg_attr(test, specta::specta)]
pub async fn lyrics_library(
    handle: AppHandle,
    app: State<'_, App>,
    job: State<'_, LyricsJob>,
    start: Option<bool>,
) -> Res<LyricsLibraryStatus> {
    nemora_shell::lyrics_library::lyrics_library(crate::Desktop(handle), app.inner(), job.inner(), start).await
}

#[tauri::command]
#[cfg_attr(test, specta::specta)]
pub async fn lyrics_search(
    handle: AppHandle,
    app: State<'_, App>,
    index: State<'_, LyricsIndex>,
    query: String,
    limit: Option<usize>,
) -> Res<Vec<nemora_core::lyrics_index::Hit>> {
    nemora_shell::lyrics_library::lyrics_search(crate::Desktop(handle), app.inner(), index.inner(), query, limit).await
}
