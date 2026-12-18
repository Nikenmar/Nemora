//! What Windows changes under Nemora, looked at every five seconds as the web build does
//! (`system::spawn_system_watcher`): the power source, for the stillness that goes by it even while
//! nothing else moves, and the monitors, a window left off every monitor coming back onto one
//! (`WindowGeometryController.reclamp`).

use std::time::Duration;

use gpui_kit::{App, Entity, Window};
use nemora_core::window_geometry::Rect;
use nemora_shell::system::read_power_state;
use windows::Win32::Foundation::RECT;
use windows::Win32::UI::WindowsAndMessaging::{
    GetWindowRect, IsIconic, IsZoomed, SWP_NOACTIVATE, SWP_NOZORDER, SetWindowPos,
};

use crate::deck::Deck;
use crate::geometry::{self, Monitor};
use crate::reveal::hwnd;

/// As often as the web build looks.
const EVERY: Duration = Duration::from_secs(5);

/// Follows the power source and the monitors for as long as the window is open.
pub fn follow(window: &Window, deck: Entity<Deck>, cx: &App) {
    window
        .spawn(cx, async move |cx| {
            let mut power = read_power_state().ok();
            let mut monitors = geometry::monitors();
            loop {
                cx.background_executor().timer(EVERY).await;
                let (power_now, monitors_now) = (read_power_state().ok(), geometry::monitors());
                let followed = cx.update(|window, cx| {
                    if power_now != power {
                        power = power_now;
                        // The deck's watchers read the stillness again.
                        deck.update(cx, |_, cx| cx.notify());
                    }
                    if !monitors_now.is_empty() && monitors_now != monitors {
                        monitors = monitors_now;
                        if !window.is_fullscreen() {
                            bring_onto(window, &monitors);
                        }
                    }
                });
                if followed.is_err() {
                    break;
                }
            }
        })
        .detach();
}

/// Moves the window, and shrinks it if it must, to lie wholly on one monitor. A minimized or a
/// maximized window is left to Windows: its rectangle is not the one it comes back to.
fn bring_onto(window: &Window, monitors: &[Monitor]) {
    let Some(hwnd) = hwnd(window) else { return };
    // SAFETY: questions about our own window, and a move of it that neither activates it nor
    // changes its place among the others.
    unsafe {
        if IsIconic(hwnd).as_bool() || IsZoomed(hwnd).as_bool() {
            return;
        }
        let mut outer = RECT::default();
        if GetWindowRect(hwnd, &raw mut outer).is_err() {
            return;
        }
        let width = u32::try_from(outer.right - outer.left).unwrap_or(0);
        let height = u32::try_from(outer.bottom - outer.top).unwrap_or(0);
        let rect = Rect { x: outer.left, y: outer.top, width, height };
        if let Some(moved) = geometry::within(rect, monitors)
            && moved != rect
        {
            let (width, height) = (moved.width as i32, moved.height as i32);
            let flags = SWP_NOZORDER | SWP_NOACTIVATE;
            let _ = SetWindowPos(hwnd, None, moved.x, moved.y, width, height, flags);
        }
    }
}
