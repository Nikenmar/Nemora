//! A later start of Nemora, handed over by [`super::instance`]: Nemora comes to the front and plays
//! the file it was given (`SingleInstanceController.handle`).

use gpui_kit::{App, Entity, Window};

use super::arguments::{file_to_open, sign_in};
use super::instance::Arguments;
use crate::deck::Deck;

/// Brings the window forward, then plays the music file among the start's arguments, if any.
pub fn later_start(start: &Arguments, deck: &Entity<Deck>, window: &mut Window, cx: &mut App) {
    super::window::bring_forward(window);
    // The web build's sign-ins (Last.fm) come back this way; the native build has none yet.
    if sign_in(&start.args).is_some() {
        log::warn!("a sign-in came back, but nothing waits for one");
    }
    if let Some(path) = file_to_open(&start.folder, &start.args)
        && let Some(live) = deck.read(cx).live()
    {
        live.open_file(path.display().to_string());
    }
}
