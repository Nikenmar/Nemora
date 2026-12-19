//! Discord Rich Presence decisions (`App.tsx`, `platform/api/player-controls.ts` and
//! `platform/runtime/index.ts`, 3.0.5): activity formatting, event triggers and the 3-second
//! throttle window. Sending over Discord's named pipe stays in `nemora-shell::discord`.
//!
//! Since 3.1 the song goes with its activity, for the shell to find its cover on the internet, and an
//! artist without a picture leaves no stand-in. The title carries the tag of the sound as the player
//! bar does (`Song - Sped Up`), and the times run at the speed heard.

use nemora_i18n::{Catalog, Options as Texts};
use serde::{Deserialize, Serialize};

use super::{artist_line, artists, text};
use crate::{
    json::Json,
    net::SongNames,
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
    pub nora_on_github: String,
}

impl Labels {
    /// Reads the Discord labels from the translation catalog for the active language.
    pub fn from_catalog(texts: &Catalog) -> Self {
        let empty = Texts::default();
        Self {
            untitled_song: texts.t("discordrpc.untitledSong", &empty),
            unknown_artist: texts.t("discordrpc.unknownArtist", &empty),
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
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Request {
    /// `song` is what its cover can be found by.
    SetActivity {
        activity: Box<Activity>,
        song: Option<SongNames>,
    },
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
    /// The tag of the sound heard, as the player bar shows it beside the title.
    pub tag: Option<&'a str>,
    /// How many seconds of the song play in a second.
    pub rate: f64,
}

/// Formats one Discord activity from the current song and player state (`App.tsx:880-923` +
/// `platform/api/player-controls.ts:34-50`). Returns `None` only when `song` is null or undefined.
pub fn build_activity(snapshot: Snapshot<'_>, labels: &Labels) -> Option<Activity> {
    let Snapshot { song, duration, position, paused, wall_clock_ms, tag, rate } = snapshot;
    if song.is_nullish() {
        return None;
    }
    // `App.tsx` uses `??` for the title (so `""` stays `""`) and `||` for artists.
    let raw_title = text(song, "title").unwrap_or(&labels.untitled_song);
    let titled = tag.map(|tag| format!("{raw_title} - {tag}"));
    let details = truncate_text(titled.as_deref().unwrap_or(raw_title), MAX_TEXT);
    let raw_artists = artist_line(song, false);
    let state = truncate_text(if raw_artists.is_empty() { &labels.unknown_artist } else { &raw_artists }, MAX_TEXT);

    let pictured = artists(song).iter().find_map(|artist| {
        let picture = text(artist.get("onlineArtworkPaths")?, "picture_small").filter(|url| !url.is_empty())?;
        Some((picture.to_owned(), text(artist, "name").map(str::to_owned)))
    });
    let (small_image, small_text) = pictured.map_or((None, None), |(picture, name)| (Some(picture), name));

    let (start_timestamp, end_timestamp) = if paused {
        (None, None)
    } else {
        let now = wall_clock_ms as f64;
        let rate = if rate.is_finite() && rate > 0.0 { rate } else { 1.0 };
        let start = to_millis(now - position * 1000.0 / rate);
        let end = duration.and_then(|d| to_millis(now + (d - position) * 1000.0 / rate));
        (start, end)
    };

    Some(Activity {
        details: Some(details),
        state: Some(state),
        large_image: Some("nemora_logo".to_owned()),
        large_text: None,
        small_image,
        small_text,
        start_timestamp,
        end_timestamp,
        buttons: Some(vec![Button { label: labels.nora_on_github.clone(), url: GITHUB_URL.to_owned() }]),
    })
}

/// What the cover of `song` is found by; `None` without an artist, as a title alone finds any song.
fn names(song: &Json) -> Option<SongNames> {
    let title = text(song, "title").filter(|title| !title.is_empty())?;
    let artists: Vec<String> =
        artists(song).iter().filter_map(|artist| text(artist, "name")).map(str::to_owned).collect();
    // A file without tags is titled "Artist - Title", by its name.
    let (title, artists) = match title.split_once(" - ") {
        Some((artist, title)) if artists.is_empty() => (title, vec![artist.to_owned()]),
        _ => (title, artists),
    };
    let seconds = song.get("duration").and_then(Json::as_f64).filter(|seconds| *seconds > 0.0);
    (!artists.is_empty()).then(|| SongNames {
        title: title.to_owned(),
        artists,
        album: song.get("album").and_then(|album| text(album, "name")).map(str::to_owned),
        duration_ms: seconds.map(|seconds| (seconds * 1000.0) as u64),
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
    queued: Option<Request>,
    requests: Vec<Request>,
    /// The tag and the rate of the sound at the last step.
    heard: Option<(Option<String>, f64)>,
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
    /// queues an activity for every `play`, `pause` or `seeked` request, and when the sound changes.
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
        let heard = (playback.sound().tag(), player.speed() * player.varispeed());
        let sound_changed = self.heard.as_ref().is_some_and(|before| *before != heard);
        let triggers = requests.iter().filter(|request| is_trigger(request)).count();
        let snapshot = Snapshot {
            song: model.song(),
            duration: player.duration(),
            position: player.position(now),
            paused: player.paused(),
            wall_clock_ms,
            tag: heard.0.as_deref(),
            rate: heard.1,
        };
        for _ in 0..triggers.max(usize::from(sound_changed)) {
            self.report(snapshot, now, labels);
        }
        self.heard = Some(heard);
    }

    /// Enqueues or immediately sends an activity for a single triggering event.
    pub fn report(&mut self, snapshot: Snapshot<'_>, now: f64, labels: &Labels) {
        if !self.enabled {
            return;
        }
        let Some(activity) = build_activity(snapshot, labels) else {
            return;
        };
        let request = Request::SetActivity { activity: Box::new(activity), song: names(snapshot.song) };
        if self.window_ends.is_none() {
            self.requests.push(request);
            self.window_ends = Some(now + WINDOW_MS);
        } else {
            self.queued = Some(request);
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
            self.requests.push(latest);
        }
    }

    /// Drains the Discord requests produced since the last call.
    pub fn take_requests(&mut self) -> Vec<Request> {
        std::mem::take(&mut self.requests)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::json;

    fn labels() -> Labels {
        Labels {
            untitled_song: String::new(),
            unknown_artist: String::new(),
            nora_on_github: "Nemora on GitHub".to_owned(),
        }
    }

    #[test]
    fn the_title_says_the_sound_and_the_times_run_at_its_speed() {
        let song = json::parse(r#"{"title": "Song", "artists": [{"name": "Band"}], "duration": 240}"#).unwrap();
        let snapshot = |tag, rate| Snapshot {
            song: &song,
            duration: Some(240.0),
            position: 60.0,
            paused: false,
            wall_clock_ms: 1_000_000,
            tag,
            rate,
        };
        let plain = build_activity(snapshot(None, 1.0), &labels()).unwrap();
        assert_eq!(plain.details.as_deref(), Some("Song"));
        assert_eq!((plain.start_timestamp, plain.end_timestamp), (Some(940_000), Some(1_180_000)));
        let fast = build_activity(snapshot(Some("Sped Up"), 1.25), &labels()).unwrap();
        assert_eq!(fast.details.as_deref(), Some("Song - Sped Up"));
        assert_eq!((fast.start_timestamp, fast.end_timestamp), (Some(952_000), Some(1_144_000)));
        assert_eq!(build_activity(snapshot(None, f64::NAN), &labels()).unwrap(), plain);
    }
}
