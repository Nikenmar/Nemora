//! What the web build's shell did for it with Tauri's plugins (docs/gpui/06-platform-release.md,
//! P1): one instance at a time, what the arguments of a start ask for, the start with Windows, the
//! tray, the window shown and hidden from outside it, the power and the monitors followed, the journal;
//! and for P2 the update and the web view's state carried over from WebView2.

use gpui_kit::{App, Window};

pub mod arguments;
#[cfg(windows)]
pub mod autostart;
#[cfg(windows)]
pub mod edge;
#[cfg(windows)]
pub mod instance;
pub mod journal;
pub mod leveldb;
#[cfg(windows)]
pub mod starts;
#[cfg(windows)]
pub mod tray;
#[cfg(windows)]
pub mod update;
#[cfg(windows)]
pub mod watch;
pub mod webview;
#[cfg(windows)]
pub mod window;

/// What the window's own close button does: hides the window in the tray when the user asked for
/// that, otherwise closes it, and Nemora quits with its last window.
pub fn close(window: &mut Window, cx: &mut App) {
    #[cfg(windows)]
    if window::hides_on_close(cx) {
        window::hide(window);
        return;
    }
    let _ = cx;
    window.remove_window();
}
