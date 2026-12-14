//! Where the window opens: where the web build left it (`geometry.ts`, `restore`).
//!
//! The web build saves the main window's rectangle in physical pixels
//! (`window_geometry::saved_rect`). Its window has no OS frame, so that rectangle is the client
//! area, and GPUI's `window_bounds` is the client area too, in logical pixels of one display. A
//! saved rectangle smaller than the minimum is grown, then clamped into one monitor's work area
//! (`clamp_rect`), and the window opens on that monitor at that monitor's scale, so the physical
//! rectangle comes back exactly. With nothing saved, the window is 1280×720 physical pixels,
//! centred in the primary monitor's work area.
//!
//! Only the restore so far: the native build does not save the rectangle back.

use std::path::Path;

use gpui_kit::{App, Bounds, DisplayId, Pixels, point, px, size};
use nemora_core::db::Db;
use nemora_core::window_geometry::{MonitorRect, Rect, clamp_rect, grown_to, saved_rect};

/// `WINDOW_LIMITS.normal` minimum in `geometry.ts`, which a saved rectangle is grown to.
pub const MIN_SIZE: (u32, u32) = (700, 500);

/// `DEFAULT_WINDOW_RECTS.normal` in `geometry.ts`, in physical pixels.
const DEFAULT_SIZE: (u32, u32) = (1280, 720);

/// A monitor as Windows describes it, in physical pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Monitor {
    /// The platform's identifier, which GPUI takes as a `DisplayId`.
    pub raw_id: u64,
    pub work_area: Rect,
    pub scale: f32,
    pub primary: bool,
}

/// The main window's saved rectangle in the profile, or `None` when there is none or the profile
/// cannot be read (said on stderr; the window then opens at the default).
pub fn saved(profile: &Path) -> Option<Rect> {
    let read = || -> Result<Option<Rect>, String> {
        let db = Db::open_read_only(&profile.join("nemora.db")).map_err(|e| format!("open the profile: {e}"))?;
        saved_rect(&db, "mainWindow").map_err(|e| format!("read the window geometry: {e}"))
    };
    read().unwrap_or_else(|message| {
        eprintln!("{message}");
        None
    })
}

/// The monitor to open on (an index into `monitors`) and the physical client rectangle there.
/// `None` without monitors.
pub fn place(saved: Option<Rect>, monitors: &[Monitor]) -> Option<(usize, Rect)> {
    if let Some(saved) = saved {
        let areas: Vec<MonitorRect> = monitors
            .iter()
            .map(|monitor| MonitorRect { work_area: monitor.work_area, scale_factor: f64::from(monitor.scale) })
            .collect();
        let rect = clamp_rect(grown_to(saved, MIN_SIZE.0, MIN_SIZE.1), &areas)?;
        let index = monitors.iter().position(|monitor| contains(monitor.work_area, rect))?;
        return Some((index, rect));
    }
    let index = monitors.iter().position(|monitor| monitor.primary).or((!monitors.is_empty()).then_some(0))?;
    let work = monitors[index].work_area;
    let (width, height) = (DEFAULT_SIZE.0.min(work.width), DEFAULT_SIZE.1.min(work.height));
    let rect = Rect {
        x: work.x + i32::try_from((work.width - width) / 2).ok()?,
        y: work.y + i32::try_from((work.height - height) / 2).ok()?,
        width,
        height,
    };
    Some((index, rect))
}

/// `rect` in logical pixels of a monitor at `scale`, as GPUI's `window_bounds` takes it: GPUI
/// multiplies by the same scale and rounds, which gives `rect` back.
pub fn logical(rect: Rect, scale: f32) -> Bounds<Pixels> {
    Bounds {
        origin: point(px(rect.x as f32 / scale), px(rect.y as f32 / scale)),
        size: size(px(rect.width as f32 / scale), px(rect.height as f32 / scale)),
    }
}

/// The display and bounds to open the main window with. Falls back to GPUI's centred default
/// when Windows gives no monitors or GPUI does not know the chosen one.
pub fn initial(saved: Option<Rect>, cx: &App) -> (Option<DisplayId>, Bounds<Pixels>) {
    let monitors = monitors();
    if let Some((index, rect)) = place(saved, &monitors) {
        let monitor = monitors[index];
        let id = DisplayId::new(monitor.raw_id);
        if cx.find_display(id).is_some() {
            return (Some(id), logical(rect, monitor.scale));
        }
    }
    let fallback = size(px(DEFAULT_SIZE.0 as f32), px(DEFAULT_SIZE.1 as f32));
    (None, Bounds::centered(None, fallback, cx))
}

fn contains(outer: Rect, inner: Rect) -> bool {
    let right = |r: Rect| i64::from(r.x) + i64::from(r.width);
    let bottom = |r: Rect| i64::from(r.y) + i64::from(r.height);
    inner.x >= outer.x && inner.y >= outer.y && right(inner) <= right(outer) && bottom(inner) <= bottom(outer)
}

/// Every monitor, in Windows' enumeration order (the clamp's tie-break).
#[cfg(windows)]
pub fn monitors() -> Vec<Monitor> {
    use windows::Win32::Foundation::{LPARAM, RECT};
    use windows::Win32::Graphics::Gdi::{EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR, MONITORINFO};
    use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
    use windows::Win32::UI::WindowsAndMessaging::MONITORINFOF_PRIMARY;
    use windows::core::BOOL;

    unsafe extern "system" fn each(handle: HMONITOR, _: HDC, _: *mut RECT, data: LPARAM) -> BOOL {
        // SAFETY: `data` is the `Vec` passed to `EnumDisplayMonitors` below, alive for the call.
        let monitors = unsafe { &mut *(data.0 as *mut Vec<Monitor>) };
        let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        let (mut dpi_x, mut dpi_y) = (0, 0);
        // SAFETY: a monitor handle Windows just enumerated; out-parameters are locals.
        let described = unsafe {
            GetMonitorInfoW(handle, &mut info).as_bool()
                && GetDpiForMonitor(handle, MDT_EFFECTIVE_DPI, &mut dpi_x, &mut dpi_y).is_ok()
        };
        let RECT { left, top, right, bottom } = info.rcWork;
        if described && right > left && bottom > top && dpi_x > 0 {
            monitors.push(Monitor {
                raw_id: handle.0 as u64,
                work_area: Rect { x: left, y: top, width: (right - left) as u32, height: (bottom - top) as u32 },
                scale: dpi_x as f32 / 96.0,
                primary: info.dwFlags & MONITORINFOF_PRIMARY != 0,
            });
        }
        true.into()
    }

    let mut monitors: Vec<Monitor> = Vec::new();
    // SAFETY: the callback only writes into `monitors`, which outlives the call.
    let _ = unsafe { EnumDisplayMonitors(None, None, Some(each), LPARAM((&raw mut monitors) as isize)) };
    monitors
}

#[cfg(not(windows))]
pub fn monitors() -> Vec<Monitor> {
    Vec::new()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn monitor(raw_id: u64, x: i32, y: i32, width: u32, height: u32, scale: f32, primary: bool) -> Monitor {
        Monitor { raw_id, work_area: Rect { x, y, width, height }, scale, primary }
    }

    #[test]
    fn a_saved_rectangle_comes_back_on_its_monitor() {
        let monitors = [monitor(1, 0, 0, 2560, 1400, 1.25, true), monitor(2, 2560, 0, 1920, 1040, 1.0, false)];
        let saved = Rect { x: 605, y: 74, width: 1923, height: 1124 };
        assert_eq!(place(Some(saved), &monitors), Some((0, saved)));
        let on_second = Rect { x: 2700, y: 40, width: 1000, height: 700 };
        assert_eq!(place(Some(on_second), &monitors), Some((1, on_second)));
    }

    #[test]
    fn a_small_saved_rectangle_is_grown_then_clamped() {
        let monitors = [monitor(1, 0, 0, 1920, 1040, 1.0, true)];
        let saved = Rect { x: 1700, y: 800, width: 300, height: 200 };
        assert_eq!(place(Some(saved), &monitors), Some((0, Rect { x: 1220, y: 540, width: 700, height: 500 })));
    }

    #[test]
    fn without_a_saved_rectangle_the_default_is_centred_on_the_primary_monitor() {
        let monitors = [monitor(1, -1920, 0, 1920, 1040, 1.0, false), monitor(2, 0, 0, 2560, 1400, 1.5, true)];
        assert_eq!(place(None, &monitors), Some((1, Rect { x: 640, y: 340, width: 1280, height: 720 })));
        let small = [monitor(1, 0, 0, 1024, 600, 1.0, true)];
        assert_eq!(place(None, &small), Some((0, Rect { x: 0, y: 0, width: 1024, height: 600 })));
        assert_eq!(place(None, &[]), None);
    }

    #[test]
    fn logical_bounds_give_the_physical_rectangle_back_at_the_monitor_scale() {
        for scale in [1.0, 1.25, 1.5, 1.75, 2.0, 2.25] {
            let rect = Rect { x: -1917, y: 73, width: 1923, height: 1123 };
            let device = logical(rect, scale).to_device_pixels(scale);
            assert_eq!(
                (device.origin.x.0, device.origin.y.0, device.size.width.0, device.size.height.0),
                (rect.x, rect.y, rect.width as i32, rect.height as i32),
                "scale {scale}"
            );
        }
    }
}
