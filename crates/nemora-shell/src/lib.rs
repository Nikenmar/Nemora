//! Desktop services shared by the web and native windows.

pub mod app;

pub mod folders;

pub mod view;

pub mod user_data;

pub mod trace;

pub mod profile;

pub mod discord;

pub mod secrets;

pub mod widget_server;

#[allow(unsafe_op_in_unsafe_fn)]
pub mod shellops;

pub mod bench;

/// Sends a named notification to the view.
pub trait Events: Clone + Send + Sync + 'static {
    fn emit<S: serde::Serialize + Clone>(&self, name: &str, payload: S) -> Result<(), String>;
}

pub mod audio_session;

pub mod system;

pub mod window_reveal;

#[allow(unsafe_op_in_unsafe_fn)]
pub mod window_state;

#[allow(unsafe_op_in_unsafe_fn)]
pub mod window_backdrop;

pub mod dragout;

#[allow(unsafe_op_in_unsafe_fn)]
pub mod taskbar;

pub mod smtc;

pub mod commands;

pub mod appdata;

pub mod duels;

pub mod energy;

pub mod lyrics_library;

pub mod visuals;

pub mod tastemap;

pub mod watch;

/// The shared state needed by scans and jobs that outlive a command.
pub trait Host: Events {
    fn app(&self) -> &app::App;
    fn folders(&self) -> &watch::FolderWatch;
}
pub mod startup;

pub mod engine;

pub mod correction;

pub mod versions;

pub mod sounds;

pub mod tags_cmd;

pub mod persist;

pub mod guessr;

pub mod foryou;

pub mod spotify_import;

pub mod color;

pub mod order;

pub mod i18n;
