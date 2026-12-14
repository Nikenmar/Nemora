//! Window geometry, including the monitor-straddle clamp.
//!
//! All coordinates in this module are physical pixels. Mixing logical and
//! physical units is precisely what makes restored mixed-DPI geometry unsafe.
//! The clamp itself is the core's (`nemora_core::window_geometry`), shared with the native build.

pub use nemora_core::window_geometry::{MonitorRect, Rect, clamp_rect};

#[cfg(windows)]
mod platform {
    use super::{MonitorRect, Rect};
    use std::mem::size_of;
    use windows::{
        Win32::{
            Foundation::{HWND, LPARAM, RECT},
            Graphics::Gdi::{
                EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR, MONITOR_DEFAULTTOPRIMARY, MONITORINFO,
                MonitorFromWindow,
            },
        },
        core::BOOL,
    };

    unsafe fn work_area(hmonitor: HMONITOR) -> Option<MonitorRect> {
        let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        if !GetMonitorInfoW(hmonitor, &mut info).as_bool() {
            return None;
        }
        let RECT { left, top, right, bottom } = info.rcWork;
        if right <= left || bottom <= top {
            return None;
        }
        Some(MonitorRect {
            work_area: Rect {
                x: left,
                y: top,
                width: u32::try_from(i64::from(right) - i64::from(left)).ok()?,
                height: u32::try_from(i64::from(bottom) - i64::from(top)).ok()?,
            },
            // `rcWork` is already expressed in physical desktop pixels. No
            // scale conversion is required or permitted here.
            scale_factor: 1.0,
        })
    }

    unsafe extern "system" fn enumerate_monitor(monitor: HMONITOR, _dc: HDC, _rect: *mut RECT, data: LPARAM) -> BOOL {
        let monitors = &mut *(data.0 as *mut Vec<MonitorRect>);
        if let Some(area) = work_area(monitor) {
            monitors.push(area);
        }
        true.into()
    }

    pub fn monitor_work_areas(hwnd: HWND) -> Result<Vec<MonitorRect>, String> {
        let mut monitors = Vec::new();
        let ok = unsafe {
            EnumDisplayMonitors(
                None,
                None,
                Some(enumerate_monitor),
                LPARAM((&mut monitors as *mut Vec<MonitorRect>) as isize),
            )
        };
        if ok.as_bool() && !monitors.is_empty() {
            return Ok(monitors);
        }

        // Enumeration failure is rare, but a primary-monitor fallback keeps a
        // recoverable saved rectangle from becoming an unbounded one.
        let primary = unsafe { MonitorFromWindow(hwnd, MONITOR_DEFAULTTOPRIMARY) };
        unsafe { work_area(primary) }
            .map(|monitor| vec![monitor])
            .ok_or_else(|| "Windows did not return a usable monitor work area".to_owned())
    }
}

/// Returns a rectangle fully contained in one current monitor's work area.
#[tauri::command]
#[cfg_attr(test, specta::specta)]
pub async fn clamp_rect_to_single_monitor(window: tauri::Window, rect: Rect) -> Result<Rect, String> {
    #[cfg(windows)]
    {
        let hwnd = window.hwnd().map_err(|error| error.to_string())?;
        let monitors = platform::monitor_work_areas(hwnd)?;
        clamp_rect(rect, &monitors).ok_or_else(|| "no usable monitor work area was found".to_owned())
    }

    #[cfg(not(windows))]
    {
        let _ = window;
        Ok(rect)
    }
}
