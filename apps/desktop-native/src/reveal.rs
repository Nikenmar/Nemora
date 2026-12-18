//! Shows the window only once it has a finished frame, as `window_reveal.rs` does in the web build.
//!
//! GPUI shows a window while creating it, before its first frame is presented. Its client area
//! is a DirectComposition surface with nothing in it yet, so a quick first frame hides the gap,
//! but a slow one does not: recorded at 60 fps with the first frame held back 800 ms, Windows put
//! up the bare frame (the border and shadow around a see-through window) for the whole wait. The
//! window is created hidden instead (`show: false`), cloaked (DWM), then shown. A cloaked window
//! counts as shown, so Windows paints it and GPUI draws and presents its frames, but nothing,
//! the frame included, reaches the screen until the cloak is lifted. The cloak comes off once a
//! frame has been presented.
//!
//! `NEMORA_REVEAL_TRACE=1` prints the frame the cloak came off after, and whether the window was
//! still cloaked then, so the order can be checked without a camera.

use gpui_kit::Window;

/// Frames presented before the cloak comes off. `on_next_frame` runs right after a frame is drawn;
/// one more frame makes sure the first one has been presented and composited before uncloaking.
const FRAMES_BEFORE_REVEAL: u32 = 2;

/// Call from the window's build closure of a window opened with `show: false`: cloaks it, shows
/// it, and reveals it after its first frames.
pub fn hold(window: &mut Window) {
    set_cloak(window, true);
    window.activate_window();
    reveal_after(window, FRAMES_BEFORE_REVEAL);
}

/// Call from the build closure of a window the stand photographs (`--capture`), opened with
/// `show: true, focus: false`: it is never activated, and it stays cloaked, so it draws its frames
/// for the shot without ever reaching the screen, the taskbar or the foreground.
pub fn conceal(window: &mut Window) {
    set_cloak(window, true);
}

/// Shows a window that was hidden (in the tray, or started hidden) the way [`hold`] shows it at the
/// start: cloaked until it has drawn, so neither an old frame nor an empty one reaches the screen.
#[cfg(windows)]
pub fn show_again(window: &mut Window) {
    use windows::Win32::UI::WindowsAndMessaging::{SW_SHOW, ShowWindow};

    set_cloak(window, true);
    if let Some(hwnd) = hwnd(window) {
        // SAFETY: our own window, shown; it stays cloaked until its frames are ready.
        let _ = unsafe { ShowWindow(hwnd, SW_SHOW) };
    }
    window.activate_window();
    reveal_after(window, FRAMES_BEFORE_REVEAL);
}

fn reveal_after(window: &Window, frames_left: u32) {
    window.on_next_frame(move |window, _| {
        if frames_left > 1 {
            window.refresh();
            reveal_after(window, frames_left - 1);
            return;
        }
        if std::env::var_os("NEMORA_REVEAL_TRACE").is_some() {
            println!("REVEAL after frame {FRAMES_BEFORE_REVEAL}, cloaked until now: {}", is_cloaked(window));
        }
        set_cloak(window, false);
    });
}

/// The window as Windows knows it.
#[cfg(windows)]
pub(crate) fn hwnd(window: &Window) -> Option<windows::Win32::Foundation::HWND> {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    match HasWindowHandle::window_handle(window).ok()?.as_raw() {
        RawWindowHandle::Win32(handle) => Some(windows::Win32::Foundation::HWND(handle.hwnd.get() as _)),
        _ => None,
    }
}

#[cfg(windows)]
fn set_cloak(window: &Window, cloaked: bool) {
    use windows::Win32::Graphics::Dwm::{DWMWA_CLOAK, DwmSetWindowAttribute};
    use windows::core::BOOL;

    let Some(hwnd) = hwnd(window) else { return };
    let value = BOOL::from(cloaked);
    // SAFETY: our own window; the value has the attribute's type and size.
    let result =
        unsafe { DwmSetWindowAttribute(hwnd, DWMWA_CLOAK, (&raw const value).cast(), size_of::<BOOL>() as u32) };
    if let Err(error) = result {
        eprintln!("the window could not be {}: {error}", if cloaked { "cloaked" } else { "revealed" });
    }
}

#[cfg(windows)]
fn is_cloaked(window: &Window) -> bool {
    use windows::Win32::Graphics::Dwm::{DWMWA_CLOAKED, DwmGetWindowAttribute};

    let Some(hwnd) = hwnd(window) else { return false };
    let mut cloaked = 0u32;
    // SAFETY: our own window; the out-parameter is a local of the attribute's size.
    unsafe { DwmGetWindowAttribute(hwnd, DWMWA_CLOAKED, (&raw mut cloaked).cast(), size_of::<u32>() as u32) }
        .is_ok_and(|()| cloaked != 0)
}

#[cfg(not(windows))]
fn set_cloak(_: &Window, _: bool) {}

#[cfg(not(windows))]
fn is_cloaked(_: &Window) -> bool {
    false
}
