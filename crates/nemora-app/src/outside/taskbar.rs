//! Windows taskbar thumbnail buttons (`platform/api/taskbar-buttons.ts`) and window title
//! (`App.tsx` and `app/usePlayerListeners.ts`, 3.0.5).

use serde::{Deserialize, Serialize};

use super::{artist_line, text};
use crate::{
    json::Json,
    playback::{Playback, Request as PlaybackRequest},
};

/// Window title shown when playback is paused or idle (`usePlayerListeners.ts`).
pub const DEFAULT_TITLE: &str = "Nemora";

/// What `set_taskbar_buttons` takes (`nemora_shell::taskbar::TaskbarButtonState`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ButtonState {
    pub is_playing: bool,
    pub has_previous: bool,
    pub has_next: bool,
    pub is_playback_supported: bool,
    pub is_dark_mode: bool,
}

/// What the native window shell applies to the taskbar thumbbar and title bar.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Request {
    Buttons(ButtonState),
    Title(String),
}

/// Computes the window title on `play` (`App.tsx:addSongTitleToTitleBar`); `None` leaves the title untouched.
pub fn playing_title(song: &Json) -> Option<String> {
    let title = text(song, "title").filter(|s| !s.is_empty())?;
    let raw_artists = song.get("artists").filter(|v| v.is_truthy())?;
    if matches!(raw_artists, Json::Array(_)) {
        Some(format!("{title} - {}", artist_line(song, false)))
    } else {
        // Matches JS `${title} - ${Array.isArray(artists) && ...}` when `artists` is truthy non-array.
        Some(format!("{title} - false"))
    }
}

/// Keeps the taskbar thumbbar's playback and system-theme state so a theme switch can re-push it.
#[derive(Debug, Default)]
pub struct Taskbar {
    is_playing: bool,
    is_dark_mode: bool,
    requests: Vec<Request>,
}

impl Taskbar {
    /// Creates the tracker for the current Windows dark-mode preference (`prefers-color-scheme: dark`).
    pub fn new(is_dark_mode: bool) -> Self {
        Self { is_playing: false, is_dark_mode, requests: Vec::new() }
    }

    fn buttons(&self) -> ButtonState {
        ButtonState {
            is_playing: self.is_playing,
            has_previous: true,
            has_next: true,
            is_playback_supported: true,
            is_dark_mode: self.is_dark_mode,
        }
    }

    /// Seeds the taskbar thumbbar buttons at startup (`startTaskbarButtons`).
    pub fn start(&mut self) {
        self.requests.push(Request::Buttons(self.buttons()));
    }

    /// Re-pushes the taskbar buttons when Windows switches between light and dark mode.
    pub fn set_system_dark_mode(&mut self, is_dark_mode: bool) {
        self.is_dark_mode = is_dark_mode;
        self.requests.push(Request::Buttons(self.buttons()));
    }

    /// Applies one `play` or `pause` event to the taskbar buttons and window title.
    pub fn on_playing(&mut self, playing: bool, song: &Json) {
        self.is_playing = playing;
        self.requests.push(Request::Buttons(self.buttons()));
        if playing {
            if let Some(title) = playing_title(song) {
                self.requests.push(Request::Title(title));
            }
        } else {
            self.requests.push(Request::Title(DEFAULT_TITLE.to_owned()));
        }
    }

    /// Follows one step of [`Playback`], reacting to `PlayingChanged` requests.
    pub fn update(&mut self, playback: &Playback, requests: &[PlaybackRequest]) {
        for request in requests {
            if let PlaybackRequest::PlayingChanged(playing) = *request {
                self.on_playing(playing, playback.model().song());
            }
        }
    }

    /// Drains taskbar button and window title updates in the order they occurred.
    pub fn take_requests(&mut self) -> Vec<Request> {
        std::mem::take(&mut self.requests)
    }
}
