//! Tauri bindings for smtc.

use nemora_shell::commands::Res;
use nemora_shell::smtc::NowPlaying;
use tauri::{AppHandle, Manager};

#[tauri::command]
#[cfg_attr(test, specta::specta)]
pub fn smtc_update(handle: AppHandle, now: Option<NowPlaying>) -> Res<()> {
    let profile = handle.state::<crate::app::App>().profile.clone();
    let main = handle.clone();
    handle
        .run_on_main_thread(move || {
            nemora_shell::smtc::smtc_update(
                &crate::Desktop(main.clone()),
                #[cfg(windows)]
                || main.get_webview_window("main")?.hwnd().ok(),
                &profile,
                now,
            );
        })
        .map_err(|e| e.to_string())
}
