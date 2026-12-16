//! The application model shared by the desktop views and, later, Android (docs/gpui/04-logic-to-rust.md,
//! "Модель приложения"). It holds what the web view keeps in its own state today and reads and writes
//! it in the same format, so a profile moves between the web build and the native one.

pub mod duels;
pub mod equalizer;
pub mod events;
pub mod excerpt;
pub mod for_you;
pub mod guessr;
pub mod json;
pub mod lyrics;
pub mod model;
pub mod net;
pub mod notices;
pub mod outside;
pub mod persister;
pub mod playback;
pub mod player;
pub mod queue;
pub mod smart_shuffle;
pub mod songs;
pub mod sound;
pub mod store;
pub mod tierlist;
pub mod user_data;
pub mod version_menu;
pub mod view_state;
