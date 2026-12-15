//! AI agent bridge (`other/agentBridge.ts` and `registerAgentBridge` in `App.tsx`, 3.0.5):
//! playback and queue commands, status queries, settled polling (up to 30 checks every 50 ms plus
//! 50 ms), concurrent `wait_change` waiters, page-open requests and user notices.
//!
//! Two intentional deviations from the web view of 3.0.5:
//! - When `wait_change` resolves because the song changed (`changed: true`), the answer carries
//!   [`Playback`]'s clean post-step state (`positionSeconds`, `durationSeconds`, `playing`,
//!   `queueLength`, `queueIndex`). In 3.0.5 `store.subscribe` fired synchronously inside
//!   `CURRENT_SONG_DATA_CHANGE` before `player.src` and `updateQueueOnSongPlay` ran, mixing the
//!   new song's metadata with the previous track's position/duration/playing/queue.
//! - When `wait_change` is given a `fromSongId` that already differs from the current song, it
//!   answers immediately with `changed: true`. In 3.0.5 it waited for the next `store.setState`.

use std::collections::HashSet;

use serde::Serialize;
use serde_json::{Map, Number, Value, json};

use super::text;
use crate::{
    json::Json,
    playback::{Outside, Playback, Skip},
    queue::{Place, ShuffleMode, Update},
    view_state::Repeat,
};

/// Error returned if an agent calls before the player is wired up.
pub const STILL_STARTING_ERROR: &str = "Nemora is still starting; try again in a moment.";
/// Poll interval and final settle delay of `settled()`, in milliseconds.
const SETTLE_STEP_MS: f64 = 50.0;
/// Maximum number of 50 ms polls before the final 50 ms settle delay (`agentBridge.ts:110`).
const SETTLE_MAX_CHECKS: u8 = 30;
/// Default duration of an agent notice (`App.tsx:1301`), in milliseconds.
pub const NOTICE_DURATION_MS: u32 = 5000;

const PAGE_NAMES: &str = "home, songs, albums, artists, playlists, genres, queue, lyrics, stats, taste_map, tierlists, settings, song, album, artist, genre, playlist";

/// One resolved answer for an agent request (`id` matches the one passed to [`Agents::ask`]).
#[derive(Debug, Clone, PartialEq)]
pub struct Answer {
    pub id: u64,
    pub result: Result<Value, String>,
}

/// A page navigation requested by `view.open`.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Page {
    pub title: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub data: Option<Value>,
}

/// A user-visible notice requested by an agent action (`App.tsx:1301`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Notice {
    pub text: String,
    pub icon: &'static str,
    pub duration_ms: u32,
}

/// Side effects for the desktop window shell produced by agent requests.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Request {
    Open(Page),
    Notify(Notice),
}

#[derive(Debug, Clone)]
enum Condition {
    Play { wanted: Option<String> },
    Paused(bool),
    Moved { from: Option<String>, at: f64 },
    Sought(f64),
    Volume(f64),
    Muted(bool),
    Repeat(Repeat),
    Shuffle(ShuffleMode),
}

impl Condition {
    fn is_met(&self, playback: &Playback, now: f64) -> bool {
        let player = playback.player();
        let model = playback.model();
        match self {
            Condition::Play { wanted } => {
                if let Some(wanted) = wanted {
                    let playing = song_view_id(model.song()).map(|id| id.split(':').next().unwrap_or(id));
                    playing == Some(wanted.as_str()) && !player.paused()
                } else {
                    !player.paused()
                }
            }
            Condition::Paused(paused) => player.paused() == *paused,
            Condition::Moved { from, at } => {
                song_view_id(model.song()).map(str::to_owned) != *from || player.position(now) < *at - 1.0
            }
            Condition::Sought(seconds) => (player.position(now) - *seconds).abs() < 2.0,
            Condition::Volume(percent) => model.volume().0 == *percent,
            Condition::Muted(muted) => model.volume().1 == *muted,
            Condition::Repeat(mode) => model.repeat() == *mode,
            Condition::Shuffle(mode) => model.shuffle_mode() == *mode,
        }
    }
}

#[derive(Debug, Clone)]
enum SettledStage {
    Polling { checks_done: u8, cond: Condition },
    Cooldown,
}

#[derive(Debug, Clone)]
enum TimerKind {
    Settled(SettledStage),
    WaitChange { from: Option<String> },
}

#[derive(Debug, Clone)]
struct Pending {
    id: u64,
    due: f64,
    /// Monotonic insertion order, matching JavaScript's FIFO `setTimeout` tie-breaking.
    seq: u64,
    kind: TimerKind,
}

fn song_view_id(song: &Json) -> Option<&str> {
    text(song, "songId")
}

fn js_round(value: f64) -> f64 {
    if !value.is_finite() {
        return value;
    }
    let rounded = if value.fract() == -0.5 { value.ceil() } else { value.round() };
    if rounded == 0.0 { 0.0 } else { rounded }
}

fn round_tenth(value: f64) -> f64 {
    let clean = if value.is_finite() && value != 0.0 { value } else { 0.0 };
    let rounded = js_round(clean * 10.0) / 10.0;
    if rounded == 0.0 { 0.0 } else { rounded }
}

/// Emits an integer JSON number when whole so serialized JSON matches JavaScript `JSON.stringify`.
fn json_number(value: f64) -> Value {
    let value = if value == 0.0 { 0.0 } else { value };
    if value.is_finite() && value.fract() == 0.0 && value >= i64::MIN as f64 && value <= i64::MAX as f64 {
        Value::Number(Number::from(value as i64))
    } else {
        Number::from_f64(value).map_or(Value::Null, Value::Number)
    }
}

fn js_number(value: Option<&Value>) -> f64 {
    match value {
        None => f64::NAN,
        Some(Value::Null) => 0.0,
        Some(Value::Bool(b)) => {
            if *b {
                1.0
            } else {
                0.0
            }
        }
        Some(Value::Number(n)) => n.as_f64().unwrap_or(f64::NAN),
        Some(Value::String(s)) => {
            let trimmed = s.trim();
            if trimmed.is_empty() { 0.0 } else { trimmed.parse::<f64>().unwrap_or(f64::NAN) }
        }
        Some(Value::Array(items)) => match items.as_slice() {
            [] => 0.0,
            [one] => js_number(Some(one)),
            _ => f64::NAN,
        },
        Some(Value::Object(_)) => f64::NAN,
    }
}

fn js_string(value: &Value) -> String {
    match value {
        Value::Null => "null".to_owned(),
        Value::Bool(b) => b.to_string(),
        Value::Number(n) => {
            if let Some(i) = n.as_i64() {
                i.to_string()
            } else if let Some(u) = n.as_u64() {
                u.to_string()
            } else {
                n.as_f64().map_or_else(
                    || n.to_string(),
                    |f| if f.fract() == 0.0 { (f as i64).to_string() } else { f.to_string() },
                )
            }
        }
        Value::String(s) => s.clone(),
        Value::Array(items) => items
            .iter()
            .map(|item| if item.is_null() { String::new() } else { js_string(item) })
            .collect::<Vec<_>>()
            .join(","),
        Value::Object(_) => "[object Object]".to_owned(),
    }
}

fn slice_utf16(value: &str, max_units: usize) -> String {
    let mut out = String::new();
    let mut units = 0;
    for ch in value.chars() {
        let len = ch.len_utf16();
        if units + len > max_units {
            break;
        }
        out.push(ch);
        units += len;
    }
    out
}

fn strings(value: Option<&Value>, name: &str) -> Result<Vec<String>, String> {
    let Some(Value::Array(items)) = value else {
        return Err(format!("{name} is a list of song ids"));
    };
    let mut out = Vec::with_capacity(items.len());
    for item in items {
        let Some(text) = item.as_str() else {
            return Err(format!("{name} is a list of song ids"));
        };
        out.push(text.to_owned());
    }
    Ok(out)
}

fn number(value: Option<&Value>, name: &str) -> Result<f64, String> {
    value.and_then(Value::as_f64).filter(|n| n.is_finite()).ok_or_else(|| format!("{name} is a number"))
}

fn f64_key(value: f64) -> u64 {
    if value.is_nan() {
        f64::NAN.to_bits()
    } else if value == 0.0 {
        0.0_f64.to_bits()
    } else {
        value.to_bits()
    }
}

/// Builds the exact 14-field JSON snapshot returned by `view.now` and every settled control command.
pub fn now_playing(playback: &Playback, now: f64) -> Value {
    let model = playback.model();
    let player = playback.player();
    let song = model.song();
    let queue = model.queue();
    let view_id = song_view_id(song);
    let song_id = view_id.filter(|id| !id.is_empty()).map(|id| id.split(':').next().unwrap_or(id));
    let artists: Vec<Value> = song
        .get("artists")
        .and_then(Json::as_array)
        .map(|list| {
            list.iter().map(|a| text(a, "name").map_or(Value::Null, |name| Value::String(name.to_owned()))).collect()
        })
        .unwrap_or_default();
    let album = song.get("album").and_then(|album| text(album, "name"));
    let raw_duration = player
        .duration()
        .filter(|d| d.is_finite() && *d != 0.0)
        .or_else(|| song.get("duration").and_then(Json::as_f64).filter(|d| d.is_finite() && *d != 0.0))
        .unwrap_or(0.0);
    let (volume_percent, muted) = model.volume();
    let repeat = match model.repeat() {
        Repeat::One => "one",
        Repeat::All => "all",
        Repeat::Off => "off",
    };
    let shuffle = match model.shuffle_mode() {
        ShuffleMode::Smart => "smart",
        ShuffleMode::Random => "shuffle",
        ShuffleMode::Off => "off",
    };
    json!({
        "songId": song_id,
        "viewId": view_id,
        "title": text(song, "title"),
        "artists": artists,
        "album": album,
        "positionSeconds": json_number(round_tenth(player.position(now))),
        "durationSeconds": json_number(round_tenth(raw_duration)),
        "playing": !player.paused(),
        "volumePercent": json_number(volume_percent),
        "muted": muted,
        "repeat": repeat,
        "shuffle": shuffle,
        "queueLength": queue.songs.len(),
        "queueIndex": queue.current,
    })
}

fn now_with_changed(playback: &Playback, now: f64, changed: bool) -> Value {
    let mut snapshot = now_playing(playback, now);
    if let Value::Object(map) = &mut snapshot {
        map.insert("changed".to_owned(), Value::Bool(changed));
    }
    snapshot
}

fn open_page(page: &str, id: Option<&str>) -> Result<Page, String> {
    let (title, needs_id): (&'static str, bool) = match page {
        "home" => ("Home", false),
        "songs" => ("Songs", false),
        "albums" => ("Albums", false),
        "artists" => ("Artists", false),
        "playlists" => ("Playlists", false),
        "genres" => ("Genres", false),
        "queue" => ("CurrentQueue", false),
        "lyrics" => ("Lyrics", false),
        "stats" => ("Stats", false),
        "taste_map" => ("TasteMap", false),
        "tierlists" => ("Tierlists", false),
        "settings" => ("Settings", false),
        "song" => ("SongInfo", true),
        "album" => ("AlbumInfo", true),
        "artist" => ("ArtistInfo", true),
        "genre" => ("GenreInfo", true),
        "playlist" => ("PlaylistInfo", true),
        _ => return Err(format!("page is one of {PAGE_NAMES}")),
    };
    if !needs_id {
        return Ok(Page { title, data: None });
    }
    let Some(id) = id.filter(|s| !s.is_empty()) else {
        return Err(format!("page {page} needs an id"));
    };
    let data = match page {
        "song" => json!({ "songId": id }),
        "album" => json!({ "albumId": id }),
        "artist" => json!({ "artistName": id, "artistId": id }),
        "genre" => json!({ "genreId": id }),
        "playlist" => json!({ "playlistId": id }),
        _ => unreachable!(),
    };
    Ok(Page { title, data: Some(data) })
}

/// Runs `view.*` agent requests against [`Playback`] without threads, timers or async.
#[derive(Debug, Default)]
pub struct Agents {
    pending: Vec<Pending>,
    next_seq: u64,
    answers: Vec<Answer>,
    requests: Vec<Request>,
}

impl Agents {
    fn schedule(&mut self, id: u64, due: f64, kind: TimerKind) {
        self.next_seq += 1;
        let seq = self.next_seq;
        self.pending.push(Pending { id, due, seq, kind });
    }

    fn tell(&mut self, agent: &str, what: &str, icon: &'static str) {
        self.requests.push(Request::Notify(Notice {
            text: format!("{agent}: {what}"),
            icon,
            duration_ms: NOTICE_DURATION_MS,
        }));
    }

    fn settle(&mut self, id: u64, cond: Condition, playback: &Playback, now: f64) {
        if cond.is_met(playback, now) {
            self.schedule(id, now + SETTLE_STEP_MS, TimerKind::Settled(SettledStage::Cooldown));
        } else {
            self.schedule(id, now + SETTLE_STEP_MS, TimerKind::Settled(SettledStage::Polling { checks_done: 1, cond }));
        }
    }

    /// Starts one `view.<method>` request (pass `method` without the `view.` prefix).
    ///
    /// Answers that are ready immediately are available right away through [`Agents::take_answers`];
    /// settled controls and `wait_change` waiters resolve via [`Agents::on_step`] and [`Agents::wake`].
    pub fn ask(
        &mut self,
        id: u64,
        method: &str,
        params: &Value,
        agent: &str,
        playback: &mut Playback,
        out: &mut impl Outside,
    ) {
        let empty = Map::new();
        let map = params.as_object().unwrap_or(&empty);
        let now = out.now();

        match self.dispatch(id, method, map, agent, playback, out) {
            Ok(Some(value)) => self.answers.push(Answer { id, result: Ok(value) }),
            Ok(None) => {}
            Err(error) => self.answers.push(Answer { id, result: Err(error) }),
        }
        self.on_step(playback, now);
    }

    fn dispatch(
        &mut self,
        id: u64,
        method: &str,
        params: &Map<String, Value>,
        agent: &str,
        playback: &mut Playback,
        out: &mut impl Outside,
    ) -> Result<Option<Value>, String> {
        let now = out.now();
        match method {
            "now" => Ok(Some(now_playing(playback, now))),
            "queue" => {
                let q = playback.model().queue();
                let song_ids: Vec<&str> = q.songs.iter().map(|s| s.split(':').next().unwrap_or(s)).collect();
                Ok(Some(json!({ "songIds": song_ids, "currentIndex": q.current })))
            }
            "wait_change" => {
                let current = song_view_id(playback.model().song()).map(str::to_owned);
                let from = match params.get("fromSongId").and_then(Value::as_str) {
                    Some(given) => Some(given.to_owned()),
                    None => current.clone(),
                };
                if current != from {
                    return Ok(Some(now_with_changed(playback, now, true)));
                }
                let raw = js_number(params.get("timeoutSeconds"));
                let seconds = if raw.is_nan() || raw == 0.0 { 120.0 } else { raw }.clamp(1.0, 600.0);
                self.schedule(id, now + seconds * 1000.0, TimerKind::WaitChange { from });
                Ok(None)
            }
            "play" => {
                let ids = strings(params.get("songIds"), "songIds")?;
                if ids.is_empty() {
                    return Err("songIds is empty".to_owned());
                }
                let start = params
                    .get("startIndex")
                    .and_then(Value::as_f64)
                    .map_or(0, |n| n.clamp(0.0, (ids.len() - 1) as f64) as usize);
                let shuffle = params.get("shuffle") == Some(&Value::Bool(true));
                let wanted =
                    (!shuffle).then(|| ids[start].split(':').next().unwrap_or("").to_owned()).filter(|s| !s.is_empty());
                let count = ids.len();
                playback.create_queue(ids, "songs", None, Some(shuffle), start == 0, out);
                if start > 0 {
                    playback.go_to(start, out);
                }
                let label = if count == 1 { "playing a song".to_owned() } else { format!("playing {count} songs") };
                self.tell(agent, &label, "play_arrow");
                self.settle(id, Condition::Play { wanted }, playback, now);
                Ok(None)
            }
            "pause" => {
                playback.toggle(Some(false), out);
                self.tell(agent, "paused", "pause");
                self.settle(id, Condition::Paused(true), playback, now);
                Ok(None)
            }
            "resume" => {
                playback.toggle(Some(true), out);
                self.tell(agent, "playing", "play_arrow");
                self.settle(id, Condition::Paused(false), playback, now);
                Ok(None)
            }
            "next" | "previous" => {
                let from = song_view_id(playback.model().song()).map(str::to_owned);
                let at = playback.player().position(now);
                if method == "next" {
                    playback.skip_forward(Skip::User, out);
                } else {
                    playback.skip_back(out);
                }
                self.settle(id, Condition::Moved { from, at }, playback, now);
                Ok(None)
            }
            "seek" => {
                let seconds = number(params.get("seconds"), "seconds")?;
                playback.seek(seconds, out);
                self.settle(id, Condition::Sought(seconds), playback, now);
                Ok(None)
            }
            "volume" => {
                let percent = js_round(number(params.get("percent"), "percent")?.clamp(0.0, 100.0));
                playback.set_volume(percent, out);
                self.tell(agent, &format!("volume {}%", percent as i64), "volume_up");
                self.settle(id, Condition::Volume(percent), playback, now);
                Ok(None)
            }
            "mute" => {
                let muted = params.get("muted") != Some(&Value::Bool(false));
                playback.mute(Some(muted), out);
                self.settle(id, Condition::Muted(muted), playback, now);
                Ok(None)
            }
            "repeat" => {
                let mode = match params.get("mode").and_then(Value::as_str) {
                    Some("one") => Repeat::One,
                    Some("all") => Repeat::All,
                    _ => Repeat::Off,
                };
                playback.toggle_repeat(Some(mode), out);
                self.settle(id, Condition::Repeat(mode), playback, now);
                Ok(None)
            }
            "shuffle" => {
                let mode = params.get("mode").and_then(Value::as_str);
                let wanted = match mode {
                    Some("off") => ShuffleMode::Off,
                    Some("shuffle") => ShuffleMode::Random,
                    Some("smart") => ShuffleMode::Smart,
                    _ => return Err("mode is off, shuffle or smart".to_owned()),
                };
                if wanted == ShuffleMode::Smart {
                    playback.toggle_smart_shuffle(Some(true), out);
                } else {
                    playback.toggle_smart_shuffle(Some(false), out);
                    playback.set_shuffle(wanted == ShuffleMode::Random, out);
                }
                self.tell(agent, &format!("shuffle {}", mode.unwrap_or_default()), "shuffle");
                self.settle(id, Condition::Shuffle(wanted), playback, now);
                Ok(None)
            }
            "queue_add" => {
                let ids = strings(params.get("songIds"), "songIds")?;
                let next = params.get("next") == Some(&Value::Bool(true));
                let q = playback.model().queue();
                let mut list = q.songs;
                let count = ids.len();
                if next {
                    let at = q.current.map_or(0, |i| i + 1).min(list.len());
                    list.splice(at..at, ids);
                } else {
                    list.extend(ids);
                }
                let queue_len = list.len();
                let update = Update { current: Place::Same, songs: Some(list), shuffle: false, restore: false };
                playback.update_queue(update, false, out);
                let label =
                    if next { format!("{count} next in the queue") } else { format!("{count} added to the queue") };
                self.tell(agent, &label, "queue");
                Ok(Some(json!({ "queueLength": queue_len })))
            }
            "queue_remove" => {
                let mut positions: HashSet<u64> = HashSet::new();
                if let Some(Value::Array(items)) = params.get("positions") {
                    for item in items {
                        positions.insert(f64_key(js_number(Some(item))));
                    }
                }
                let q = playback.model().queue();
                let current = q.current.unwrap_or(0);
                if positions.contains(&f64_key(current as f64)) {
                    return Err("the song playing cannot be removed; skip it first".to_owned());
                }
                let orig_len = q.songs.len();
                let list: Vec<String> = q
                    .songs
                    .into_iter()
                    .enumerate()
                    .filter(|(i, _)| !positions.contains(&f64_key(*i as f64)))
                    .map(|(_, song)| song)
                    .collect();
                let before = positions.iter().filter(|&&bits| f64::from_bits(bits) < current as f64).count();
                let removed = orig_len - list.len();
                let queue_len = list.len();
                let update = Update {
                    current: Place::At(current.saturating_sub(before)),
                    songs: Some(list),
                    shuffle: false,
                    restore: false,
                };
                playback.update_queue(update, false, out);
                self.tell(agent, &format!("{removed} removed from the queue"), "remove");
                Ok(Some(json!({ "queueLength": queue_len })))
            }
            "queue_move" => {
                let from = number(params.get("from"), "from")?;
                let to = number(params.get("to"), "to")?;
                let q = playback.model().queue();
                let len = q.songs.len();
                if from < 0.0 || from >= len as f64 || to < 0.0 || to >= len as f64 {
                    return Err("positions are out of the queue".to_owned());
                }
                let playing = q.songs.get(q.current.unwrap_or(0)).cloned();
                let mut list = q.songs;
                let moved = list.remove(from as usize);
                list.insert(to as usize, moved);
                let current = playing
                    .as_deref()
                    .and_then(|song| list.iter().position(|item| item == song))
                    .map_or(Place::Nowhere, Place::At);
                let queue_len = list.len();
                let update = Update { current, songs: Some(list), shuffle: false, restore: false };
                playback.update_queue(update, false, out);
                Ok(Some(json!({ "queueLength": queue_len })))
            }
            "queue_clear" => {
                let q = playback.model().queue();
                let playing = q.songs.get(q.current.unwrap_or(0)).filter(|s| !s.is_empty()).cloned();
                let (current, list, queue_len) = match playing {
                    Some(song) => (Place::At(0), vec![song], 1),
                    None => (Place::Nowhere, Vec::new(), 0),
                };
                let update = Update { current, songs: Some(list), shuffle: false, restore: false };
                playback.update_queue(update, false, out);
                self.tell(agent, "cleared the queue", "clear_all");
                Ok(Some(json!({ "queueLength": queue_len })))
            }
            "open" => {
                let page_name = params.get("page").map_or_else(|| "undefined".to_owned(), js_string);
                let id = params.get("id").and_then(Value::as_str);
                let page = open_page(&page_name, id)?;
                let opened = page.title;
                self.requests.push(Request::Open(page));
                Ok(Some(json!({ "opened": opened })))
            }
            "notify" => {
                let raw = match params.get("text") {
                    None | Some(Value::Null) => String::new(),
                    Some(value) => js_string(value),
                };
                let text = slice_utf16(&raw, 200);
                if text.is_empty() {
                    return Err("text is empty".to_owned());
                }
                self.tell(agent, &text, "chat");
                Ok(Some(json!({ "shown": true })))
            }
            _ => Err(format!("the view knows no {method}")),
        }
    }

    /// Resolves any `wait_change` requests whose song has changed. Call after every step of [`Playback`].
    pub fn on_step(&mut self, playback: &Playback, now: f64) {
        let current = song_view_id(playback.model().song()).map(str::to_owned);
        let mut i = 0;
        while i < self.pending.len() {
            let changed = matches!(&self.pending[i].kind, TimerKind::WaitChange { from } if *from != current);
            if changed {
                let entry = self.pending.remove(i);
                self.answers.push(Answer { id: entry.id, result: Ok(now_with_changed(playback, now, true)) });
            } else {
                i += 1;
            }
        }
    }

    /// Earliest moment [`Agents::wake`] has work to do, on the same millisecond clock as [`Playback`].
    pub fn wakes_at(&self) -> Option<f64> {
        self.pending.iter().map(|entry| entry.due).min_by(f64::total_cmp)
    }

    /// Runs every `settled` poll or `wait_change` timeout due at or before `now`, in chronological FIFO order.
    pub fn wake(&mut self, playback: &Playback, now: f64) {
        loop {
            let next = self
                .pending
                .iter()
                .enumerate()
                .filter(|(_, entry)| entry.due <= now)
                .min_by(|(_, a), (_, b)| a.due.total_cmp(&b.due).then_with(|| a.seq.cmp(&b.seq)))
                .map(|(idx, _)| idx);
            let Some(idx) = next else { break };
            let entry = self.pending.remove(idx);
            let at = entry.due;
            match entry.kind {
                TimerKind::WaitChange { .. } => {
                    self.answers.push(Answer { id: entry.id, result: Ok(now_with_changed(playback, at, false)) });
                }
                TimerKind::Settled(SettledStage::Cooldown) => {
                    self.answers.push(Answer { id: entry.id, result: Ok(now_playing(playback, at)) });
                }
                TimerKind::Settled(SettledStage::Polling { checks_done, cond }) => {
                    if checks_done < SETTLE_MAX_CHECKS && !cond.is_met(playback, at) {
                        self.schedule(
                            entry.id,
                            at + SETTLE_STEP_MS,
                            TimerKind::Settled(SettledStage::Polling { checks_done: checks_done + 1, cond }),
                        );
                    } else {
                        self.schedule(entry.id, at + SETTLE_STEP_MS, TimerKind::Settled(SettledStage::Cooldown));
                    }
                }
            }
        }
    }

    /// Drops a pending request (for example when a client pipe disconnects or times out).
    pub fn cancel(&mut self, id: u64) {
        self.pending.retain(|entry| entry.id != id);
    }

    /// Drains all resolved agent answers in the order they became ready.
    pub fn take_answers(&mut self) -> Vec<Answer> {
        std::mem::take(&mut self.answers)
    }

    /// Drains all page-open and notice requests in the order they occurred.
    pub fn take_requests(&mut self) -> Vec<Request> {
        std::mem::take(&mut self.requests)
    }
}
