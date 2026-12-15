//! Tauri bindings for order.

use nemora_core::mega_order::{MegaData, MegaOrder};

#[tauri::command]
#[cfg_attr(test, specta::specta)]
pub fn mega_order(song_ids: Vec<String>, data: MegaData, current_index: Option<i64>, draws53: Vec<u64>) -> MegaOrder {
    nemora_shell::order::mega_order(song_ids, data, current_index, draws53)
}
