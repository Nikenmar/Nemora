//! Tauri bindings for taskbar.

use nemora_shell::taskbar::TaskbarButtonState;
#[cfg(windows)]
use tauri::Emitter;

#[cfg(windows)]
fn on_window_thread<F>(window: tauri::Window, operation: F) -> Result<(), String>
where
    F: FnOnce(windows::Win32::Foundation::HWND, tauri::Window) -> Result<(), String> + Send + 'static,
{
    use std::{sync::mpsc, time::Duration};
    const COMMAND_TIMEOUT: Duration = Duration::from_secs(3);
    let (sender, receiver) = mpsc::sync_channel(1);
    let dispatch_window = window.clone();
    window
        .run_on_main_thread(move || {
            let result = dispatch_window
                .hwnd()
                .map_err(|error| error.to_string())
                .and_then(|hwnd| operation(hwnd, dispatch_window));
            let _ = sender.send(result);
        })
        .map_err(|error| error.to_string())?;
    receiver.recv_timeout(COMMAND_TIMEOUT).map_err(|_| "timed out waiting for the window thread".to_owned())?
}

/// Installs or updates the Previous, Play/Pause and Next thumbbar buttons.
#[tauri::command]
#[cfg_attr(test, specta::specta)]
pub async fn set_taskbar_buttons(window: tauri::Window, state: TaskbarButtonState) -> Result<(), String> {
    #[cfg(windows)]
    {
        on_window_thread(window, move |hwnd, window| {
            nemora_shell::taskbar::set(
                hwnd,
                Box::new(move |event| window.emit(event, ()).map_err(|e| e.to_string())),
                state,
            )
        })
    }

    #[cfg(not(windows))]
    {
        let _ = (window, state);
        Err("taskbar thumbnail buttons are only available on Windows".to_owned())
    }
}

/// Hides all Nora thumbbar buttons while retaining the subclass so a later
/// update cannot violate Windows' one-time `ThumbBarAddButtons` rule.
#[tauri::command]
#[cfg_attr(test, specta::specta)]
pub async fn clear_taskbar_buttons(window: tauri::Window) -> Result<(), String> {
    #[cfg(windows)]
    {
        on_window_thread(window, move |hwnd, _window| nemora_shell::taskbar::clear(hwnd))
    }

    #[cfg(not(windows))]
    {
        let _ = window;
        Ok(())
    }
}
