//! The window shown and hidden from outside it, by the tray and by a later start
//! (`TrayController.toggleVisibility`, `SingleInstanceController.restoreAndFocus`). GPUI hides a
//! window only by closing it, so this goes to Windows directly.

use gpui_kit::{App, Entity, Global, Window};
use windows::Win32::UI::WindowsAndMessaging::{IsWindowVisible, SW_HIDE, ShowWindow};

use crate::deck::Deck;
use crate::reveal::hwnd;

/// Whether the window is on the screen or in the taskbar, minimized included.
pub fn is_shown(window: &Window) -> bool {
    // SAFETY: a plain question about our own window.
    hwnd(window).is_some_and(|hwnd| unsafe { IsWindowVisible(hwnd) }.as_bool())
}

/// Shows the window where it was, restores it if it was minimized, and brings it to the front.
pub fn bring_forward(window: &mut Window) {
    if is_shown(window) {
        window.activate_window();
    } else {
        crate::reveal::show_again(window);
    }
}

/// Takes the window off the screen and out of the taskbar; Nemora goes on in the tray.
pub fn hide(window: &Window) {
    if let Some(hwnd) = hwnd(window) {
        // SAFETY: our own window, hidden.
        let _ = unsafe { ShowWindow(hwnd, SW_HIDE) };
    }
}

/// Hides a shown window and brings a hidden one forward.
pub fn toggle(window: &mut Window) {
    if is_shown(window) { hide(window) } else { bring_forward(window) }
}

/// The player whose settings say what the window's own close buttons do, there while the tray is.
struct HidesOnClose(Entity<Deck>);

impl Global for HidesOnClose {}

/// The window's own close buttons, in the title bar and the mini player, hide it in the tray
/// instead of closing it when the user asked for that (`hideWindowOnClose`), as the web build's do
/// (`WindowControlsContainer`). Alt+F4 and the taskbar's Close quit, as there.
pub fn hide_on_close(deck: Entity<Deck>, cx: &mut App) {
    cx.set_global(HidesOnClose(deck));
}

/// Whether the window's own close button hides it now.
pub fn hides_on_close(cx: &App) -> bool {
    cx.try_global::<HidesOnClose>().is_some_and(|HidesOnClose(deck)| {
        deck.read(cx).live().is_some_and(|live| live.is_preferred("hideWindowOnClose"))
    })
}
