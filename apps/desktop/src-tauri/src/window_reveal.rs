//! Lets the view show the window only once the page in it is finished.
//!
//! A hidden window is not composited, so a webview in it has no frame to give the moment the
//! window is shown: Windows put the window up white for ~200 ms, then the shell without its
//! page, then the page without its rows. Waiting longer while hidden does not help, because the
//! frames that matter are only produced once the window is visible.
//!
//! A cloaked window (DWM) is visible to everything but the screen: Windows treats it as shown,
//! WebView2 lays the page out and runs its frames, and nothing reaches the desktop until the cloak
//! is lifted. The view shows the window cloaked, waits for its first finished page, and uncloaks.
//!
//! Not a layered window at alpha 0, which was tried as well: WebView2 composites past the
//! window's alpha, so the window showed white at once.

/// Conceals (cloaks) or reveals the window. Off Windows there is no cloak and this does nothing.
#[tauri::command]
#[cfg_attr(test, specta::specta)]
pub fn window_conceal(window: tauri::Window, concealed: bool) -> Result<(), String> {
    #[cfg(windows)]
    {
        use windows::Win32::Graphics::Dwm::{DWMWA_CLOAK, DwmSetWindowAttribute};
        use windows::core::BOOL;

        let hwnd = window.hwnd().map_err(|error| error.to_string())?;
        let value = BOOL::from(concealed);
        unsafe {
            DwmSetWindowAttribute(hwnd, DWMWA_CLOAK, (&raw const value).cast(), std::mem::size_of::<BOOL>() as u32)
        }
        .map_err(|error| {
            format!("the window could not be {}: {error}", if concealed { "concealed" } else { "revealed" })
        })
    }
    #[cfg(not(windows))]
    {
        let _ = (window, concealed);
        Ok(())
    }
}
