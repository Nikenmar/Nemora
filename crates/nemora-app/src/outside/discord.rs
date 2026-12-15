//! Discord Rich Presence decisions (`App.tsx`, `platform/api/player-controls.ts` and
//! `platform/runtime/index.ts`, 3.0.5): activity formatting, event triggers and the 3-second
//! throttle window. Sending over Discord's named pipe stays in `nemora-shell::discord`.

use nemora_i18n::{Catalog, Options as Texts};
use serde::{Deserialize, Serialize};

use super::{artist_line, artists, text};
use crate::{
    json::Json,
    playback::{Playback, Request as PlaybackRequest},
};

/// Minimum interval between outbound Discord activity pushes, in milliseconds.
const WINDOW_MS: f64 = 3000.0;
/// Maximum UTF-16 length of Discord's `details` and `state` fields as truncated by `App.tsx`.
const MAX_TEXT: usize = 128;
const GITHUB_URL: &str = "https://github.com/Nikenmar/Nemora";

/// Translated fallback texts used in Discord Rich Presence (`discordrpc.*`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Labels {
    pub untitled_song: String,
    pub unknown_artist: String,
    pub playing_a_song: String,
    pub nora_on_github: String,
}

impl Labels {
    /// Reads the Discord labels from the translation catalog for the active language.
    pub fn from_catalog(texts: &Catalog) -> Self {
        let empty = Texts::default();
        Self {
            untitled_song: texts.t("discordrpc.untitledSong", &empty),
            unknown_artist: texts.t("discordrpc.unknownArtist", &empty),
            playing_a_song: texts.t("discordrpc.playingASong", &empty),
            nora_on_github: texts.t("discordrpc.noraOnGitHub", &empty),
        }
    }
}

/// One presence button (`nemora_shell::discord::DiscordButton`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Button {
    pub label: String,
    pub url: String,
}

/// What `discord_set_activity` takes (`nemora_shell::discord::DiscordActivity`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Activity {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub details: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub state: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub large_image: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub large_text: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub small_image: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub small_text: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub start_timestamp: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub end_timestamp: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub buttons: Option<Vec<Button>>,
}

/// What the shell has to send to `nemora_shell::discord`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Request {
    SetActivity(Activity),
    Disconnect,
}

fn truncate_text(value: &str, max_utf16: usize) -> String {
    let total: usize = value.chars().map(char::len_utf16).sum();
    if total <= max_utf16 {
        return value.to_owned();
    }
    let limit = max_utf16.saturating_sub(3);
    let mut out = String::new();
    let mut units = 0;
    for ch in value.chars() {
        let len = ch.len_utf16();
        if units + len > limit {
            break;
        }
        out.push(ch);
        units += len;
    }
    out.push_str("...");
    out
}

fn to_millis(value: f64) -> Option<i64> {
    if !value.is_finite() {
        return None;
    }
    // JavaScript `Math.round` rounds negative halves towards +Infinity.
    let rounded = if value.fract() == -0.5 { value.ceil() } else { value.round() };
    Some(rounded as i64)
}

/// The player state read for a single Discord presence update.
#[derive(Debug, Clone, Copy)]
pub struct Snapshot<'a> {
    pub song: &'a Json,
    pub duration: Option<f64>,
    pub position: f64,
    pub paused: bool,
    pub wall_clock_ms: i64,
}

/// Formats one Discord activity from the current song and player state (`App.tsx:880-923` +
/// `platform/api/player-controls.ts:34-50`). Returns `None` only when `song` is null or undefined.
pub fn build_activity(snapshot: Snapshot<'_>, labels: &Labels) -> Option<Activity> {
    let Snapshot { song, duration, position, paused, wall_clock_ms } = snapshot;
    if song.is_nullish() {
        return None;
    }
    // `App.tsx` uses `??` for the title (so `""` stays `""`) and `||` for artists.
    let raw_title = text(song, "title").unwrap_or(&labels.untitled_song);
    let details = truncate_text(raw_title, MAX_TEXT);
    let raw_artists = artist_line(song, false);
    let state = truncate_text(if raw_artists.is_empty() { &labels.unknown_artist } else { &raw_artists }, MAX_TEXT);

    let first_with_artwork = artists(song)
        .iter()
        .find(|artist| artist.get("onlineArtworkPaths").is_some_and(|v| !matches!(v, Json::Undefined)));
    let online_link =
        first_with_artwork.and_then(|artist| artist.get("onlineArtworkPaths")).and_then(|p| text(p, "picture_small"));
    let small_image = online_link.unwrap_or("song_artwork").to_owned();
    let small_text = match first_with_artwork {
        Some(artist) => text(artist, "name").map(str::to_owned),
        None => Some(labels.playing_a_song.clone()),
    };

    let (start_timestamp, end_timestamp) = if paused {
        (None, None)
    } else {
        let now = wall_clock_ms as f64;
        let start = to_millis(now - position * 1000.0);
        let end = duration.and_then(|d| to_millis(now + (d - position) * 1000.0));
        (start, end)
    };

    Some(Activity {
        details: Some(details),
        state: Some(state),
        large_image: Some("nemora_logo".to_owned()),
        large_text: None,
        small_image: Some(small_image),
        small_text,
        start_timestamp,
        end_timestamp,
        buttons: Some(vec![Button { label: labels.nora_on_github.clone(), url: GITHUB_URL.to_owned() }]),
    })
}

/// Whether `request` triggers a Discord Rich Presence update (`play`, `pause`, `seeked`).
pub fn is_trigger(request: &PlaybackRequest) -> bool {
    matches!(request, PlaybackRequest::PlayingChanged(_) | PlaybackRequest::Sought)
}

/// Tracks the 3-second Discord throttle window and preference switch.
#[derive(Debug, Default)]
pub struct Presence {
    enabled: bool,
    window_ends: Option<f64>,
    queued: Option<Activity>,
    requests: Vec<Request>,
}

impl Presence {
    /// Records an explicit change of `preferences.enableDiscordRPC`; disabling disconnects at once.
    pub fn set_enabled(&mut self, enabled: bool) {
        self.enabled = enabled;
        if !enabled {
            self.requests.push(Request::Disconnect);
        }
    }

    /// Follows one step of [`Playback`]: disconnects if the preference turned off, and sends or
    /// queues an activity for every `play`, `pause` or `seeked` request.
    pub fn update(
        &mut self,
        playback: &Playback,
        requests: &[PlaybackRequest],
        now: f64,
        wall_clock_ms: i64,
        labels: &Labels,
    ) {
        let model = playback.model();
        let wanted =
            model.user_data().get("preferences").and_then(|p| p.get("enableDiscordRPC")).is_some_and(Json::is_truthy);
        if self.enabled != wanted {
            self.enabled = wanted;
            if !wanted {
                self.requests.push(Request::Disconnect);
            }
        }
        let player = playback.player();
        for request in requests {
            if is_trigger(request) {
                let snapshot = Snapshot {
                    song: model.song(),
                    duration: player.duration(),
                    position: player.position(now),
                    paused: player.paused(),
                    wall_clock_ms,
                };
                self.report(snapshot, now, labels);
            }
        }
    }

    /// Enqueues or immediately sends an activity for a single triggering event.
    pub fn report(&mut self, snapshot: Snapshot<'_>, now: f64, labels: &Labels) {
        if !self.enabled {
            return;
        }
        let Some(activity) = build_activity(snapshot, labels) else {
            return;
        };
        if self.window_ends.is_none() {
            self.requests.push(Request::SetActivity(activity));
            self.window_ends = Some(now + WINDOW_MS);
        } else {
            self.queued = Some(activity);
        }
    }

    /// When [`Presence::wake`] must next be called to flush any throttled activity.
    pub fn wakes_at(&self) -> Option<f64> {
        self.window_ends
    }

    /// Closes an expired throttle window and emits the latest queued activity, if any.
    pub fn wake(&mut self, now: f64) {
        if self.window_ends.take_if(|at| *at <= now).is_some()
            && let Some(latest) = self.queued.take()
        {
            self.requests.push(Request::SetActivity(latest));
        }
    }

    /// Drains the Discord requests produced since the last call.
    pub fn take_requests(&mut self) -> Vec<Request> {
        std::mem::take(&mut self.requests)
    }
}
