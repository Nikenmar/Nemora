//! Tauri bindings for persist.

use nemora_shell::app::App;
use nemora_shell::commands::Res;
use nemora_shell::persist::{Persisted, QueueFullResult, QueuePositionCheckpoint, QueuePositionResult};
use std::collections::HashMap;
use tauri::State;

#[tauri::command]
#[cfg_attr(test, specta::specta)]
pub fn persist_write(app: State<'_, App>, slices: HashMap<String, String>) -> Res<()> {
    nemora_shell::persist::persist_write(app.inner(), slices)
}

#[tauri::command]
#[cfg_attr(test, specta::specta)]
pub fn persist_queue_full(app: State<'_, App>, slices: HashMap<String, String>) -> Res<QueueFullResult> {
    nemora_shell::persist::persist_queue_full(app.inner(), slices)
}

#[tauri::command]
#[cfg_attr(test, specta::specta)]
pub fn persist_queue_position(app: State<'_, App>, checkpoint: QueuePositionCheckpoint) -> Res<QueuePositionResult> {
    nemora_shell::persist::persist_queue_position(app.inner(), checkpoint)
}

#[tauri::command]
#[cfg_attr(test, specta::specta)]
pub fn persist_read(app: State<'_, App>) -> Res<Persisted> {
    nemora_shell::persist::persist_read(app.inner())
}
