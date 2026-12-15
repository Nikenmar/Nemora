//! The window's place, its limits of size and its layer, set through Windows. GPUI opens a window
//! where it is told to and can only give it another size afterwards.
//!
//! Every call here lets Windows send the window its messages before it returns, so it is made
//! between GPUI's own turns: from a task, outside `update`.

use nemora_core::window_geometry::Rect;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::UI::HiDpi::{GetDpiForWindow, GetSystemMetricsForDpi};
use windows::Win32::UI::Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass};
use windows::Win32::UI::WindowsAndMessaging::{
    GetWindowRect, HWND_NOTOPMOST, HWND_TOPMOST, IsIconic, IsZoomed, MINMAXINFO, SM_CXPADDEDBORDER, SM_CXSIZEFRAME,
    SW_MAXIMIZE, SW_RESTORE, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, SetWindowPos, ShowWindow,
    WM_GETMINMAXINFO, WM_NCDESTROY,
};

use crate::geometry::Limits;

const SUBCLASS: usize = 0x4e4c_494d; // "NLIM"

/// The width of the resize border left, right and under the client area at `dpi`; there is none
/// over it.
pub fn border(dpi: u32) -> u32 {
    // SAFETY: both only read the system's metrics.
    let width = unsafe { GetSystemMetricsForDpi(SM_CXSIZEFRAME, dpi) + GetSystemMetricsForDpi(SM_CXPADDEDBORDER, dpi) };
    width.max(0) as u32
}

/// The window with its border.
fn outer(hwnd: HWND) -> Option<Rect> {
    let mut rect = RECT::default();
    // SAFETY: the out-parameter is a local.
    unsafe { GetWindowRect(hwnd, &mut rect) }.ok()?;
    let (width, height) = (u32::try_from(rect.right - rect.left).ok()?, u32::try_from(rect.bottom - rect.top).ok()?);
    Some(Rect { x: rect.left, y: rect.top, width, height })
}

/// Where the window is, unless it is minimised or fills the screen: that is no place to come back to.
pub fn resting(hwnd: HWND) -> Option<Rect> {
    // SAFETY: both only read the window's state.
    let is_away = unsafe { IsIconic(hwnd).as_bool() || IsZoomed(hwnd).as_bool() };
    if is_away { None } else { outer(hwnd) }
}

pub fn dpi(hwnd: HWND) -> u32 {
    // SAFETY: reads the window's scale.
    match unsafe { GetDpiForWindow(hwnd) } {
        0 => 96,
        dpi => dpi,
    }
}

pub fn put(hwnd: HWND, rect: Rect) {
    // A monitor with another scale makes GPUI size the window anew as it arrives there.
    for _ in 0..2 {
        let (width, height) = (rect.width as i32, rect.height as i32);
        // SAFETY: the application's own window.
        let moved = unsafe { SetWindowPos(hwnd, None, rect.x, rect.y, width, height, SWP_NOZORDER | SWP_NOACTIVATE) };
        if let Err(error) = moved {
            return log::warn!("the window's place: {error}");
        }
        if outer(hwnd) == Some(rect) {
            return;
        }
    }
}

pub fn set_on_top(hwnd: HWND, is_on_top: bool) {
    let layer = if is_on_top { HWND_TOPMOST } else { HWND_NOTOPMOST };
    // SAFETY: the application's own window.
    let set = unsafe { SetWindowPos(hwnd, Some(layer), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE) };
    if let Err(error) = set {
        log::warn!("the window over the others: {error}");
    }
}

pub fn is_maximized(hwnd: HWND) -> bool {
    // SAFETY: reads the window's state.
    unsafe { IsZoomed(hwnd) }.as_bool()
}

pub fn maximize(hwnd: HWND, is_maximized: bool) {
    // SAFETY: the application's own window.
    let _ = unsafe { ShowWindow(hwnd, if is_maximized { SW_MAXIMIZE } else { SW_RESTORE }) };
}

/// Keeps the window within these sizes from now on.
pub fn limit(hwnd: HWND, limits: Limits) {
    // SAFETY: the procedure lives as long as the program, and what it is given is a plain number.
    if !unsafe { SetWindowSubclass(hwnd, Some(limiting), SUBCLASS, pack(limits)) }.as_bool() {
        log::warn!("the window's limits of size could not be set");
    }
}

fn pack(Limits { min, max }: Limits) -> usize {
    let max = max.unwrap_or_default();
    [min.0, min.1, max.0, max.1].into_iter().fold(0, |packed, side| packed << 16 | (side as usize & 0xFFFF))
}

fn unpack(packed: usize) -> Limits {
    let side = |at: u32| (packed >> (at * 16) & 0xFFFF) as u32;
    let max = (side(1), side(0));
    Limits { min: (side(3), side(2)), max: (max != (0, 0)).then_some(max) }
}

unsafe extern "system" fn limiting(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    _: usize,
    limits: usize,
) -> LRESULT {
    if message == WM_NCDESTROY {
        // SAFETY: takes away what `limit` has set.
        let _ = unsafe { RemoveWindowSubclass(hwnd, Some(limiting), SUBCLASS) };
    }
    // SAFETY: hands on the message as it came.
    let result = unsafe { DefSubclassProc(hwnd, message, wparam, lparam) };
    if message == WM_GETMINMAXINFO {
        let (limits, dpi) = (unpack(limits), dpi(hwnd));
        // SAFETY: with this message `lparam` points to the structure to fill in.
        let info = unsafe { &mut *(lparam.0 as *mut MINMAXINFO) };
        let (width, height) = limits.min_outer(dpi, border(dpi));
        (info.ptMinTrackSize.x, info.ptMinTrackSize.y) = (width as i32, height as i32);
        if let Some((width, height)) = limits.max_outer(dpi, border(dpi)) {
            (info.ptMaxTrackSize.x, info.ptMaxTrackSize.y) = (width as i32, height as i32);
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn limits_go_through_windows_as_one_number() {
        for limits in [Limits::NORMAL, Limits::MINI] {
            assert_eq!(unpack(pack(limits)), limits);
        }
    }
}
