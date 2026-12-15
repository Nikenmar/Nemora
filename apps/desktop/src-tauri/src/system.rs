//! Tauri bindings for system.

use nemora_shell::system::{PendingSecondInstanceArgs, PowerState};
use tauri::{AppHandle, Manager};

#[tauri::command]
#[cfg_attr(test, specta::specta)]
pub async fn get_power_state() -> Result<PowerState, String> {
    nemora_shell::system::get_power_state().await
}

#[tauri::command]
#[cfg_attr(test, specta::specta)]
pub fn drain_pending_second_instance_args(state: tauri::State<'_, PendingSecondInstanceArgs>) -> Vec<Vec<String>> {
    nemora_shell::system::drain_pending_second_instance_args(state.inner())
}

#[tauri::command]
#[cfg_attr(test, specta::specta)]
pub fn startup_args() -> Vec<String> {
    nemora_shell::system::startup_args()
}

#[tauri::command]
#[cfg_attr(test, specta::specta)]
pub fn benchmark_mode() -> bool {
    nemora_shell::system::benchmark_mode()
}

/// A fingerprint of the current monitor layout, used to notice that a display
/// was added, removed, moved or resized.
pub fn monitor_fingerprint(app: &AppHandle) -> String {
    let Some(window) = app.get_webview_window("main") else {
        return String::new();
    };
    let Ok(monitors) = window.available_monitors() else {
        return String::new();
    };
    monitors
        .iter()
        .map(|monitor| {
            let position = monitor.position();
            let size = monitor.size();
            format!("{},{},{}x{}@{}", position.x, position.y, size.width, size.height, monitor.scale_factor())
        })
        .collect::<Vec<_>>()
        .join("|")
}
