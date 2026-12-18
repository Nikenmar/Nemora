//! What the web build's shell did for it with Tauri's plugins (docs/gpui/06-platform-release.md,
//! P1): one instance at a time, what the arguments of a start ask for, the start with Windows, the
//! tray, the window shown and hidden from outside it, the power and the monitors followed, the journal.

pub mod arguments;
#[cfg(windows)]
pub mod autostart;
#[cfg(windows)]
pub mod instance;
pub mod journal;
#[cfg(windows)]
pub mod starts;
#[cfg(windows)]
pub mod tray;
#[cfg(windows)]
pub mod watch;
#[cfg(windows)]
pub mod window;
