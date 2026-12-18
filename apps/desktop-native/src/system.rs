//! What the web build's shell did for it with Tauri's plugins (docs/gpui/06-platform-release.md,
//! P1): one instance at a time and the arguments of later starts.

#[cfg(windows)]
pub mod instance;
