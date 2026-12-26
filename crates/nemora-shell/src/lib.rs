//! Desktop services shared by the web and native windows.

pub mod agent;
pub mod agent_library;
pub mod agent_setup;
pub mod app;
pub mod appdata;
pub mod audio_session;
pub mod bench;
pub mod clock;
pub mod cloud;
pub mod color;
pub mod commands;
pub mod correction;
pub mod discord;
pub mod dragout;
pub mod duels;
pub mod energy;
pub mod engine;
pub mod folders;
pub mod foryou;
pub mod guessr;
pub mod i18n;
pub mod lyrics_library;
pub mod music;
pub mod native;
pub mod order;
pub mod persist;
pub mod profile;
pub mod secrets;
pub mod smtc;
pub mod sounds;
pub mod spotify_import;
pub mod startup;
pub mod system;
pub mod tags_cmd;
pub mod tastemap;
pub mod trace;
pub mod user_data;
pub mod versions;
pub mod view;
pub mod visuals;
pub mod watch;
pub mod widget_server;
pub mod window_reveal;

// Win32 code carried over from 1.1.9 (edition 2021), where an unsafe fn body was one unsafe block.
#[allow(unsafe_op_in_unsafe_fn)]
pub mod shellops;
#[allow(unsafe_op_in_unsafe_fn)]
pub mod taskbar;
#[allow(unsafe_op_in_unsafe_fn)]
pub mod window_backdrop;
#[allow(unsafe_op_in_unsafe_fn)]
pub mod window_state;

/// Sends a named notification to the view.
pub trait Events: Clone + Send + Sync + 'static {
    fn emit<S: serde::Serialize + Clone>(&self, name: &str, payload: S) -> Result<(), String>;
}

/// The shared state needed by scans and jobs that outlive a command.
pub trait Host: Events {
    fn app(&self) -> &app::App;
    fn folders(&self) -> &watch::FolderWatch;
    fn agents(&self) -> &agent::Agents;
    fn undo(&self) -> &agent_library::UndoStack;
}
