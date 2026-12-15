//! What Windows' media controls (SMTC) are told and when (`other/systemMedia.ts` and `App.tsx`, 3.0.5).
//!
//! There is no position timer: Windows is told only when playback starts or pauses, a seek lands,
//! or the track's length changes.

use nemora_i18n::{Catalog, Options as Texts};
use serde::{Deserialize, Serialize};

use super::{artist_line, text};
use crate::{
    json::Json,
    playback::{Playback, Request},
};

/// Translated fallbacks when a song has no artist or album (`common.unknownArtist`, `common.unknownAlbum`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Fallbacks {
    pub artist: String,
    pub album: String,
}

impl Fallbacks {
    /// Reads the fallbacks from the translation catalog for the active language.
    pub fn from_catalog(texts: &Catalog) -> Self {
        let empty = Texts::default();
        Self { artist: texts.t("common.unknownArtist", &empty), album: texts.t("common.unknownAlbum", &empty) }
    }
}

/// What `smtc_update` sends to Windows (`nemora_shell::smtc::NowPlaying`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NowPlaying {
    pub title: String,
    pub artist: String,
    pub album: String,
    pub artwork: String,
    pub duration: f64,
    pub position: f64,
    pub playing: bool,
}

/// Decides what Windows' media controls show (`updateSystemMedia`); `None` clears them.
pub fn now_playing(
    song: &Json,
    duration: Option<f64>,
    position: f64,
    playing: bool,
    fallbacks: &Fallbacks,
) -> Option<NowPlaying> {
    let title = text(song, "title").filter(|s| !s.is_empty())?.to_owned();
    // 0 when the length is unknown: the engine says so for a file that does not state it.
    let duration = duration.filter(|d| d.is_finite() && *d > 0.0).unwrap_or(0.0);
    let position = if position.is_finite() && position > 0.0 { position } else { 0.0 };
    let position = if duration > 0.0 { position.min(duration) } else { 0.0 };
    let artists = artist_line(song, false);
    let artist = if artists.is_empty() { fallbacks.artist.clone() } else { artists };
    let album = song
        .get("album")
        .and_then(|album| text(album, "name"))
        .filter(|s| !s.is_empty())
        .unwrap_or(&fallbacks.album)
        .to_owned();
    let artwork = text(song, "artworkPath").unwrap_or("").to_owned();
    Some(NowPlaying { title, artist, album, artwork, duration, position, playing })
}

/// Whether `request` triggers an SMTC update in `App.tsx` (`play`, `pause`, `seeked`, `durationchange`).
pub fn is_trigger(request: &Request) -> bool {
    matches!(request, Request::PlayingChanged(_) | Request::Sought | Request::LengthChanged)
}

/// Builds the SMTC updates (`Some` = now playing, `None` = clear) for one step of [`Playback`].
pub fn updates(playback: &Playback, requests: &[Request], now: f64, fallbacks: &Fallbacks) -> Vec<Option<NowPlaying>> {
    let count = requests.iter().filter(|request| is_trigger(request)).count();
    if count == 0 {
        return Vec::new();
    }
    let player = playback.player();
    let state =
        now_playing(playback.model().song(), player.duration(), player.position(now), !player.paused(), fallbacks);
    vec![state; count]
}
