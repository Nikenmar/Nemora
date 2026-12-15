//! Tauri bindings for bench.

pub use nemora_shell::bench::{dir, in_background, logs, prepare, profile, seed, write_env};
use serde_json::Value;
use tauri::AppHandle;

#[tauri::command]
#[cfg_attr(test, specta::specta)]
pub fn bench_config() -> Option<Value> {
    nemora_shell::bench::bench_config()
}

#[tauri::command]
#[cfg_attr(test, specta::specta)]
pub fn bench_mark(name: String, at: i64, data: Option<Value>) {
    nemora_shell::bench::bench_mark(name, at, data)
}

#[tauri::command]
#[cfg_attr(test, specta::specta)]
pub fn bench_signal(name: String) -> bool {
    nemora_shell::bench::bench_signal(name)
}

#[tauri::command]
#[cfg_attr(test, specta::specta)]
pub fn bench_background() -> bool {
    nemora_shell::bench::bench_background()
}

#[tauri::command]
#[cfg_attr(test, specta::specta)]
pub fn bench_quit(handle: AppHandle) {
    handle.exit(0);
}

/// The stand's windows are created without the focus: otherwise the webview takes it the moment it
/// exists, long before the window is shown. The app itself still focuses its window on reveal.
pub fn context<R: tauri::Runtime>(mut context: tauri::Context<R>) -> tauri::Context<R> {
    if in_background() {
        for window in &mut context.config_mut().app.windows {
            window.focus = false;
        }
    }
    context
}

/// The stand's window has no taskbar button, stays behind every other window and is never
/// activated: showing a window activates it, and even a moment in front minimises a full-screen
/// game. Should Windows activate it by another path, the focus goes straight back.
pub fn keep_in_background(window: &tauri::WebviewWindow) {
    if !in_background() {
        return;
    }
    let _ = window.set_focusable(false);
    let _ = window.set_skip_taskbar(true);
    let _ = window.set_always_on_bottom(true);
    #[cfg(windows)]
    {
        let own = window.hwnd().map(|h| h.0 as isize).unwrap_or_default();
        let _ = window.run_on_main_thread(move || nemora_shell::bench::prevent_activation(own));
        nemora_shell::bench::restore_foreground(own);
    }
}
