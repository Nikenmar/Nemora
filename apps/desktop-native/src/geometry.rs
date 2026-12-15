//! Where the window opens and what sizes it may have: as the web build left it (`geometry.ts`).
//!
//! A saved rectangle is the window with its resize border, in physical pixels. The border is left,
//! right and under the client area, and 3.0.5 has one pixel more of it above. GPUI's
//! `window_bounds` is the client area, in logical pixels of one display. A saved rectangle smaller
//! than the minimum is grown, then clamped into one monitor's work area (`clamp_rect`), and the
//! window opens on that monitor at that monitor's scale. With nothing saved, the window is 1280×720
//! physical pixels, centred in the primary monitor's work area.

use std::path::Path;

use gpui_kit::{App, Bounds, DisplayId, Pixels, point, px, size};
use nemora_core::db::Db;
use nemora_core::window_geometry::{MonitorRect, Rect, clamp_rect, grown_to, saved_rect};

/// The sizes the client area may have, in logical pixels (`WINDOW_LIMITS` in `geometry.ts`, which
/// counts them in physical ones, so there the mini player shrinks with the monitor's scale).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limits {
    pub min: (u32, u32),
    pub max: Option<(u32, u32)>,
}

impl Limits {
    pub const NORMAL: Self = Self { min: (700, 500), max: None };
    pub const MINI: Self = Self { min: (270, 200), max: Some((510, 300)) };

    /// The least size of the whole window, in physical pixels.
    pub fn min_outer(self, dpi: u32, border: u32) -> (u32, u32) {
        outer_size(self.min, dpi, border)
    }

    pub fn max_outer(self, dpi: u32, border: u32) -> Option<(u32, u32)> {
        self.max.map(|max| outer_size(max, dpi, border))
    }
}

fn outer_size((width, height): (u32, u32), dpi: u32, border: u32) -> (u32, u32) {
    (width * dpi / 96 + 2 * border, height * dpi / 96 + border)
}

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

/// The places a profile keeps for its windows.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Saved {
    pub main: Option<Rect>,
    pub mini: Option<Rect>,
}

/// The names of the two in `windowPositions` and `windowDiamensions`.
pub const MAIN: &str = "mainWindow";
pub const MINI: &str = "miniPlayer";

/// What the profile keeps; nothing when it cannot be read (said on stderr; the window then opens at
/// the default).
pub fn saved(profile: &Path) -> Saved {
    let read = || -> Result<Saved, String> {
        let db = Db::open_read_only(&profile.join("nemora.db")).map_err(|e| format!("open the profile: {e}"))?;
        let rect = |key| saved_rect(&db, key).map_err(|e| format!("read the window geometry: {e}"));
        Ok(Saved { main: rect(MAIN)?, mini: rect(MINI)? })
    };
    read().unwrap_or_else(|message| {
        eprintln!("{message}");
        Saved::default()
    })
}

/// The monitor to open on (an index into `monitors`) and the window's physical rectangle there, the
/// border included. `None` without monitors.
pub fn place(saved: Option<Rect>, monitors: &[Monitor]) -> Option<(usize, Rect)> {
    if let Some(saved) = saved {
        let rect = within(grown_to(saved, Limits::NORMAL.min.0, Limits::NORMAL.min.1), monitors)?;
        let index = monitors.iter().position(|monitor| contains(monitor.work_area, rect))?;
        return Some((index, rect));
    }
    let index = monitors.iter().position(|monitor| monitor.primary).or((!monitors.is_empty()).then_some(0))?;
    Some((index, centred(DEFAULT_SIZE, monitors[index].work_area)))
}

/// `rect` moved, and shrunk if it must be, to lie wholly on one monitor.
pub fn within(rect: Rect, monitors: &[Monitor]) -> Option<Rect> {
    let areas: Vec<MonitorRect> = monitors
        .iter()
        .map(|monitor| MonitorRect { work_area: monitor.work_area, scale_factor: f64::from(monitor.scale) })
        .collect();
    clamp_rect(rect, &areas)
}

/// A window of this size in the middle of a monitor's work area.
pub fn centred(size: (u32, u32), work: Rect) -> Rect {
    let (width, height) = (size.0.min(work.width), size.1.min(work.height));
    let middle = |start: i32, room: u32, side: u32| start + ((room - side) / 2) as i32;
    Rect { x: middle(work.x, work.width, width), y: middle(work.y, work.height, height), width, height }
}

/// Where the mini player goes: its `saved` place or, the first time, the middle of the monitor that
/// `window` is on.
pub fn mini(saved: Option<Rect>, window: Rect, monitors: &[Monitor], dpi: u32, border: u32) -> Option<Rect> {
    let least = Limits::MINI.min_outer(dpi, border);
    if let Some(saved) = saved {
        return within(grown_to(saved, least.0, least.1), monitors);
    }
    let on = within(window, monitors)?;
    let monitor = monitors.iter().find(|monitor| contains(monitor.work_area, on))?;
    Some(centred(least, monitor.work_area))
}

/// The client area of a window at `outer` with a resize border of this width.
fn client(outer: Rect, border: u32) -> Rect {
    Rect {
        x: outer.x + border as i32,
        y: outer.y,
        width: outer.width.saturating_sub(2 * border),
        height: outer.height.saturating_sub(border),
    }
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
            #[cfg(windows)]
            let rect = client(rect, crate::frame::border((monitor.scale * 96.0).round() as u32));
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
    fn the_client_area_is_inside_the_border() {
        let outer = Rect { x: 605, y: 74, width: 1923, height: 1124 };
        assert_eq!(client(outer, 8), Rect { x: 613, y: 74, width: 1907, height: 1116 });
        assert_eq!(Limits::MINI.min_outer(96, 8), (286, 208));
        assert_eq!(Limits::MINI.max_outer(144, 11), Some((787, 461)));
        assert_eq!(Limits::NORMAL.max_outer(96, 8), None);
    }

    #[test]
    fn the_mini_player_comes_back_or_opens_in_the_middle() {
        let monitors = [monitor(1, 0, 0, 2560, 1400, 1.0, true), monitor(2, 2560, 0, 1920, 1040, 1.0, false)];
        let window = Rect { x: 2700, y: 40, width: 1000, height: 700 };
        let saved = Rect { x: 1577, y: 591, width: 286, height: 209 };
        assert_eq!(mini(Some(saved), window, &monitors, 96, 8), Some(saved));
        let iconic = Rect { x: 2500, y: 1390, width: 160, height: 31 };
        assert_eq!(
            mini(Some(iconic), window, &monitors, 96, 8),
            Some(Rect { x: 2274, y: 1192, width: 286, height: 208 })
        );
        assert_eq!(mini(None, window, &monitors, 96, 8), Some(Rect { x: 3377, y: 416, width: 286, height: 208 }));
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
