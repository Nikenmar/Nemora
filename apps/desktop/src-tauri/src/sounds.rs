//! Tauri bindings for sounds.

use nemora_core::song_sound::SongSound;
use nemora_shell::app::App;
use nemora_shell::commands::Res;
use nemora_shell::sounds::SoundSaved;
use std::collections::HashMap;
use tauri::State;

#[tauri::command]
#[cfg_attr(test, specta::specta)]
pub fn song_sounds(app: State<'_, App>) -> Res<HashMap<String, SongSound>> {
    nemora_shell::sounds::song_sounds(app.inner())
}

#[tauri::command]
#[cfg_attr(test, specta::specta)]
pub async fn song_sound_set(
    app: State<'_, App>,
    song_id: String,
    sound: Option<SongSound>,
    write_file: bool,
) -> Res<SoundSaved> {
    nemora_shell::sounds::song_sound_set(app.inner(), song_id, sound, write_file).await
}
