//! Tauri bindings for shellops.

use nemora_shell::shellops::{AutoLaunchBackend, ScreenSleepState};
use tauri::{AppHandle, Manager};
use tauri_plugin_autostart::{AutoLaunchManager, ManagerExt};

#[tauri::command]
#[cfg_attr(test, specta::specta)]
pub fn trash_item(path: String) -> Result<(), String> {
    nemora_shell::shellops::trash_item(path)
}

#[tauri::command]
#[cfg_attr(test, specta::specta)]
pub fn reveal_song_in_file_explorer(path: String) -> Result<(), String> {
    nemora_shell::shellops::reveal_song_in_file_explorer(path)
}

#[tauri::command]
#[cfg_attr(test, specta::specta)]
pub fn reveal_folder_in_file_explorer(path: String) -> Result<(), String> {
    nemora_shell::shellops::reveal_folder_in_file_explorer(path)
}

#[tauri::command]
#[cfg_attr(test, specta::specta)]
pub fn open_log_file(app: AppHandle) -> Result<(), String> {
    nemora_shell::shellops::open_log_file(app.path().app_log_dir().map_err(|e| e.to_string()), &app.package_info().name)
}

#[tauri::command]
#[cfg_attr(test, specta::specta)]
pub async fn directory_size(path: String) -> Result<u64, String> {
    nemora_shell::shellops::directory_size(path).await
}

#[tauri::command]
#[cfg_attr(test, specta::specta)]
pub async fn paths_share_volume(first: String, second: String) -> Result<bool, String> {
    nemora_shell::shellops::paths_share_volume(first, second).await
}

#[tauri::command]
#[cfg_attr(test, specta::specta)]
pub fn toggle_auto_launch(app: AppHandle, enabled: bool) -> Result<(), String> {
    nemora_shell::shellops::toggle_auto_launch(&AutoLaunch(&app.autolaunch()), enabled)
}

#[tauri::command]
#[cfg_attr(test, specta::specta)]
pub fn open_devtools(app: AppHandle) -> Result<(), String> {
    nemora_shell::shellops::open_devtools(|| app.get_webview_window("main").map(|window| window.open_devtools()))
}

#[tauri::command]
#[cfg_attr(test, specta::specta)]
pub fn stop_screen_sleeping(state: tauri::State<'_, ScreenSleepState>) -> Result<(), String> {
    nemora_shell::shellops::stop_screen_sleeping(state.inner())
}

#[tauri::command]
#[cfg_attr(test, specta::specta)]
pub fn allow_screen_sleeping(state: tauri::State<'_, ScreenSleepState>) -> Result<(), String> {
    nemora_shell::shellops::allow_screen_sleeping(state.inner())
}

struct AutoLaunch<'a>(&'a AutoLaunchManager);
impl AutoLaunchBackend for AutoLaunch<'_> {
    fn enable(&self) -> Result<(), String> {
        AutoLaunchManager::enable(self.0).map_err(|error| error.to_string())
    }

    fn disable(&self) -> Result<(), String> {
        AutoLaunchManager::disable(self.0).map_err(|error| error.to_string())
    }

    fn is_enabled(&self) -> Result<bool, String> {
        AutoLaunchManager::is_enabled(self.0).map_err(|error| error.to_string())
    }
}
