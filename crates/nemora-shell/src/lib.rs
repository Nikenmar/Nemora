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
