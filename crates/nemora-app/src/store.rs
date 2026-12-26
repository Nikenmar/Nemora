//! The view's state in the profile's database, where the core keeps it: each slice's text in the
//! device setting `view.<slice>`, and the queue also as the core's own `queue_items`. The Tauri
//! shell's `persist_write`, `persist_queue_full`, `persist_queue_position` and `persist_read`
//! (`apps/desktop/src-tauri/src/persist.rs`) are these functions, for the web view.
//!
//! A slice is kept as the text the view wrote, not parsed: serde_json's float parsing is not exact
//! (2.2199999999999998 came back as 2.22), so a parsed copy would not round-trip. Only the queue is
//! parsed, for `queue_items`, which hold no fractions.
//!
//! Next, Previous, seek and pause write a position checkpoint (`write_position`) instead of the
//! whole queue: the current index and the playback, valid while the stored queue is the one the
//! view has (its revision). Reading puts the checkpoint's index back into the queue slice.

use std::collections::HashMap;

use nemora_core::db::Db;
use nemora_core::queue::{Queue, QueueItem};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::json::{self, Json};
use crate::songs::parse_view_id;
use crate::view_state::{SLICES, ViewState, ViewStateError, defaults};

const PREFIX: &str = "view.";
/// When the view last wrote, in milliseconds since the epoch.
const WRITTEN_AT: &str = "view.writtenAt";
/// What the last full queue write left: [`QueueMeta`].
const QUEUE_META: &str = "view.queueMeta";
/// The last position checkpoint: [`QueueCheckpoint`].
const QUEUE_CHECKPOINT: &str = "view.queueCheckpoint";
/// Who wrote last ([`WEB`], [`NATIVE`]). The web view (3.0.6) takes the core's copy over its blob
/// when someone else wrote it since; 3.0.5 did not record it.
const WRITTEN_BY: &str = "view.writtenBy";
/// The web view's commands (`persist.rs`).
pub const WEB: &str = "web";
/// The native build.
pub const NATIVE: &str = "native";
/// The web view's own `localStorage` keys kept beside the slices (`other/localKeys.ts` of 3.0.6):
/// the playback sound, the headphone correction and the resume point, each as its text in
/// `view.local.<key>`. Song Guessr's saved game is kept there too, by the native build alone until the
/// web view writes it, and what is being heard, which is the native build's own.
pub const LOCAL_KEYS: [&str; 5] = [
    "nemora.sound",
    "nemora.correction",
    "nemora.resumePosition",
    crate::guessr::STORAGE_KEY,
    crate::playback::LISTENING_KEY,
];
const LOCAL_PREFIX: &str = "view.local.";

/// Who writes, when, and the library's revision then.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Stamp<'a> {
    /// Milliseconds since the epoch.
    pub now: f64,
    pub lib_rev: u64,
    /// [`WEB`] or [`NATIVE`].
    pub by: &'a str,
}

/// The last full queue write.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QueueMeta {
    /// The queue's revision, which a position checkpoint must name.
    pub rev: String,
    /// The library's revision then: a queue with songs the library lacked is written whole again
    /// once the library has changed.
    pub lib_rev: u64,
    /// The view's queue length.
    pub len: usize,
    /// How many of its songs `queue_items` holds.
    pub known_total: usize,
    /// The positions left out of `queue_items` (an unknown song or an entry that is not a string),
    /// in order.
    pub skipped: Vec<usize>,
}

/// The last position checkpoint.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct QueueCheckpoint {
    rev: String,
    current_song_index: Option<usize>,
    current_song_id: Option<String>,
}

/// A position checkpoint as the view sends it.
#[derive(Debug, Clone, Copy)]
pub struct PositionCheckpoint<'a> {
    /// The revision of the queue the view has.
    pub queue_rev: &'a str,
    pub current_song_index: Option<usize>,
    pub current_song_id: Option<&'a str>,
    /// The playback slice's text, if it changed.
    pub playback: Option<&'a str>,
    /// Other slices and the view's own keys that changed with it; the queue and the playback here
    /// are ignored.
    pub extra_slices: &'a HashMap<String, String>,
}

/// What came of a position checkpoint.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PositionWritten {
    pub ok: bool,
    /// The stored queue is not the view's, or the checkpoint does not fit it: write it whole.
    pub needs_full: bool,
    /// The stored queue's revision, if there is one.
    pub queue_rev: Option<String>,
}

/// The view's state as the profile holds it.
#[derive(Debug, Clone, PartialEq)]
pub struct Stored {
    pub state: ViewState,
    /// Slices whose text could not be read; they are at the defaults in `state`.
    pub unreadable: Vec<(&'static str, ViewStateError)>,
    /// When the view last wrote; `None` before the first write that recorded it.
    pub written_at: Option<f64>,
}

/// The slices' texts as stored, for a view that reads them itself.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct StoredTexts {
    /// Each slice written so far, the queue with the checkpoint's index.
    pub slices: HashMap<String, String>,
    pub written_at: Option<f64>,
    /// The stored queue's revision.
    pub queue_rev: Option<String>,
    /// Who wrote last; `None` before the first write that recorded it.
    pub written_by: Option<String>,
    /// Each of [`LOCAL_KEYS`] written so far, as written.
    pub local: HashMap<String, String>,
}

/// A slice's text as stored: the device setting holds it as a JSON string.
pub fn slice_text(db: &Db, name: &str) -> nemora_core::Result<Option<String>> {
    Ok(nemora_core::settings::device(db, &format!("{PREFIX}{name}"))?.and_then(|value| match value {
        Value::String(text) => Some(text),
        _ => None,
    }))
}

/// The text of one of [`LOCAL_KEYS`], if it was ever written.
pub fn local_text(db: &Db, key: &str) -> nemora_core::Result<Option<String>> {
    Ok(match nemora_core::settings::device(db, &format!("{LOCAL_PREFIX}{key}"))? {
        Some(Value::String(text)) => Some(text),
        _ => None,
    })
}

fn record<T: for<'de> Deserialize<'de>>(db: &Db, key: &str) -> nemora_core::Result<Option<T>> {
    Ok(nemora_core::settings::device(db, key)?.and_then(|value| serde_json::from_value(value).ok()))
}

/// The queue slice with the checkpoint's index in place of its own; `None` if it is not an object.
fn with_index(text: &str, index: Option<usize>) -> Option<String> {
    let mut queue = json::parse(text).ok()?;
    let index = index.map_or(Json::Null, |i| Json::Number(i as f64));
    queue.as_object_mut()?.insert("currentSongIndex", index);
    Some(queue.stringify())
}

/// Every slice written so far, as written, the queue with the index of the last checkpoint when
/// that checkpoint belongs to the stored queue.
pub fn read_texts(db: &Db) -> nemora_core::Result<StoredTexts> {
    let mut slices = HashMap::new();
    for name in SLICES {
        if let Some(text) = slice_text(db, name)? {
            slices.insert((*name).to_owned(), text);
        }
    }
    let meta = record::<QueueMeta>(db, QUEUE_META)?;
    if let (Some(meta), Some(checkpoint)) = (&meta, record::<QueueCheckpoint>(db, QUEUE_CHECKPOINT)?)
        && meta.rev == checkpoint.rev
        && let Some(queue) = slices.get_mut("queue")
        && let Some(patched) = with_index(queue, checkpoint.current_song_index)
    {
        *queue = patched;
    }
    let written_at = nemora_core::settings::device(db, WRITTEN_AT)?.and_then(|value| value.as_f64());
    let written_by = nemora_core::settings::device(db, WRITTEN_BY)?.and_then(|value| match value {
        Value::String(name) => Some(name),
        _ => None,
    });
    let mut local = HashMap::new();
    for key in LOCAL_KEYS {
        if let Some(text) = local_text(db, key)? {
            local.insert(key.to_owned(), text);
        }
    }
    Ok(StoredTexts { slices, written_at, queue_rev: meta.map(|meta| meta.rev), written_by, local })
}

/// The view's state from the profile, each slice filled from the defaults as a start fills it.
pub fn read(db: &Db) -> nemora_core::Result<Stored> {
    let mut texts = read_texts(db)?;
    let (state, unreadable) = ViewState::load(|name| texts.slices.remove(name));
    Ok(Stored { state, unreadable, written_at: texts.written_at })
}

/// The playback's position, in milliseconds.
fn playback_position_ms(playback: Option<&Value>) -> i64 {
    let seconds =
        playback.and_then(|p| p.pointer("/currentSong/stoppedPosition")).and_then(Value::as_f64).unwrap_or(0.0);
    (seconds * 1000.0).round() as i64
}

/// The view's queue slice as the core's queue, the positions left out (songs `known` does not
/// have, entries that are not strings) and the view's length. The index follows the current song,
/// or the next known one when it is left out.
pub fn core_queue(queue: &Value, playback: Option<&Value>, known: impl Fn(&str) -> bool) -> (Queue, Vec<usize>, usize) {
    let songs = queue.get("queue").and_then(Value::as_array).cloned().unwrap_or_default();
    let total_len = songs.len();
    let source_kind = queue.get("queueType").and_then(Value::as_str).map(str::to_owned);
    let source_id = queue.get("queueId").and_then(Value::as_str).map(str::to_owned);
    let current = queue.get("currentSongIndex").and_then(Value::as_u64).unwrap_or(0) as usize;
    let mut items = Vec::with_capacity(total_len);
    let mut skipped = Vec::new();
    let mut index = 0;
    for (position, id) in songs.iter().enumerate() {
        let Some(id) = id.as_str() else {
            skipped.push(position);
            continue;
        };
        let song_id = parse_view_id(id).0;
        if !known(song_id) {
            skipped.push(position);
            continue;
        }
        if position < current {
            index = items.len() + 1;
        } else if position == current {
            index = items.len();
        }
        items.push(QueueItem {
            song_id: song_id.to_owned(),
            variant_hint: None,
            source_kind: source_kind.clone(),
            source_id: source_id.clone(),
        });
    }
    let index = index.min(items.len().saturating_sub(1));
    (Queue { items, index, position_ms: playback_position_ms(playback) }, skipped, total_len)
}

/// The core index [`core_queue`] would give for the view's index, from the last full write alone.
pub fn core_index(meta: &QueueMeta, current_song_index: Option<usize>) -> usize {
    if meta.known_total == 0 {
        return 0;
    }
    let current = current_song_index.unwrap_or(0).min(meta.len);
    let skipped_before = meta.skipped.partition_point(|&pos| pos < current);
    let known_before = current.saturating_sub(skipped_before);
    known_before.min(meta.known_total - 1)
}

/// The time and the writer of a write, and the view's own keys among `texts`.
fn write_stamp_and_local(db: &Db, stamp: &Stamp<'_>, texts: &HashMap<String, String>) -> nemora_core::Result<()> {
    nemora_core::settings::set_device(db, WRITTEN_AT, &Value::from(stamp.now))?;
    nemora_core::settings::set_device(db, WRITTEN_BY, &Value::from(stamp.by))?;
    for key in LOCAL_KEYS {
        if let Some(text) = texts.get(key) {
            nemora_core::settings::set_device(db, &format!("{LOCAL_PREFIX}{key}"), &Value::String(text.clone()))?;
        }
    }
    Ok(())
}

/// Writes the slices given (any of [`SLICES`] and [`LOCAL_KEYS`], each as its JSON text; other
/// names are ignored) in one transaction, stamped. A queue is written whole, to `queue_items` too,
/// under a new revision, which is returned; the library's revision is kept with it. Playback
/// without a queue moves the core queue's position.
pub fn write(db: &mut Db, slices: &HashMap<String, String>, stamp: Stamp<'_>) -> nemora_core::Result<Option<String>> {
    let lib_rev = stamp.lib_rev;
    db.with_write_tx(|db| {
        write_stamp_and_local(db, &stamp, slices)?;
        for name in SLICES {
            if let Some(text) = slices.get(name) {
                nemora_core::settings::set_device(db, &format!("{PREFIX}{name}"), &Value::String(text.clone()))?;
            }
        }
        if let Some(queue) = slices.get("queue").and_then(|text| serde_json::from_str::<Value>(text).ok()) {
            let playback = match slices.get("playback") {
                Some(text) => Some(text.clone()),
                None => slice_text(db, "playback")?,
            }
            .and_then(|text| serde_json::from_str::<Value>(&text).ok());
            // `queue_items` refers to `tracks`: a song the library does not have is left out.
            let ids = queue.get("queue").and_then(Value::as_array).cloned().unwrap_or_default();
            let known = nemora_core::queue::known_songs(
                db,
                ids.iter().filter_map(Value::as_str).map(|id| parse_view_id(id).0),
            )?;
            let (core, skipped, len) = core_queue(&queue, playback.as_ref(), |id| known.contains(id));
            nemora_core::queue::save(db, &core)?;
            let rev = nemora_core::ids::random();
            let meta = QueueMeta { rev: rev.clone(), lib_rev, len, known_total: core.items.len(), skipped };
            nemora_core::settings::set_device(db, QUEUE_META, &serde_json::to_value(&meta).unwrap_or(Value::Null))?;
            nemora_core::settings::set_device(db, QUEUE_CHECKPOINT, &Value::Null)?;
            return Ok(Some(rev));
        }
        if let Some(playback) = slices.get("playback").and_then(|text| serde_json::from_str::<Value>(text).ok()) {
            nemora_core::queue::save_playback_ms(db, playback_position_ms(Some(&playback)))?;
        }
        Ok(None)
    })
}

/// Puts every slice back to the defaults and forgets the view's own keys, as the web view's
/// `resetLocalStorage` does.
pub fn reset(db: &mut Db, stamp: Stamp<'_>) -> nemora_core::Result<()> {
    let fresh = |name: &&str| ((*name).to_owned(), defaults().get(name).map(Json::stringify).unwrap_or_default());
    write(db, &SLICES.iter().map(fresh).collect(), stamp)?;
    for key in LOCAL_KEYS {
        nemora_core::settings::set_device(db, &format!("{LOCAL_PREFIX}{key}"), &Value::Null)?;
    }
    Ok(())
}

/// Writes a position checkpoint in one transaction, stamped, when it belongs to the stored queue:
/// the slices besides the queue and the view's own keys, the core queue's index and position,
/// never `queue_items` or the queue slice.
pub fn write_position(
    db: &mut Db,
    checkpoint: &PositionCheckpoint<'_>,
    stamp: Stamp<'_>,
) -> nemora_core::Result<PositionWritten> {
    write_position_with_hook(db, checkpoint, stamp, || Ok(()))
}

/// [`write_position`] with `after_index` run between the index and the position writes, for a test
/// of the transaction.
#[doc(hidden)]
pub fn write_position_with_hook(
    db: &mut Db,
    checkpoint: &PositionCheckpoint<'_>,
    stamp: Stamp<'_>,
    after_index: impl FnOnce() -> nemora_core::Result<()>,
) -> nemora_core::Result<PositionWritten> {
    let lib_rev = stamp.lib_rev;
    let refused = |rev: Option<String>| PositionWritten { ok: false, needs_full: true, queue_rev: rev };
    db.with_write_tx(|db| {
        let Some(meta) = record::<QueueMeta>(db, QUEUE_META)? else {
            return Ok(refused(None));
        };
        if meta.rev != checkpoint.queue_rev {
            return Ok(refused(Some(meta.rev)));
        }
        // A queue with songs the library lacked is written whole once the library has changed, so
        // that songs found or removed since line up with `queue_items`.
        if !meta.skipped.is_empty() && meta.lib_rev != lib_rev {
            return Ok(refused(Some(meta.rev)));
        }
        if checkpoint.current_song_index.is_some_and(|index| index >= meta.len) {
            return Ok(refused(Some(meta.rev)));
        }
        write_stamp_and_local(db, &stamp, checkpoint.extra_slices)?;
        for name in SLICES.iter().filter(|name| !matches!(**name, "queue" | "playback")) {
            if let Some(text) = checkpoint.extra_slices.get(*name) {
                nemora_core::settings::set_device(db, &format!("{PREFIX}{name}"), &Value::String(text.clone()))?;
            }
        }
        if let Some(text) = checkpoint.playback {
            nemora_core::settings::set_device(db, &format!("{PREFIX}playback"), &Value::String(text.to_owned()))?;
        }
        let playback = match checkpoint.playback {
            Some(text) => serde_json::from_str::<Value>(text).ok(),
            None => slice_text(db, "playback")?.and_then(|text| serde_json::from_str::<Value>(&text).ok()),
        };
        nemora_core::settings::set_device(db, "queue.index", &json!(core_index(&meta, checkpoint.current_song_index)))?;
        after_index()?;
        nemora_core::queue::save_playback_ms(db, playback_position_ms(playback.as_ref()))?;
        let record = QueueCheckpoint {
            rev: meta.rev.clone(),
            current_song_index: checkpoint.current_song_index,
            current_song_id: checkpoint.current_song_id.map(str::to_owned),
        };
        nemora_core::settings::set_device(db, QUEUE_CHECKPOINT, &serde_json::to_value(&record).unwrap_or(Value::Null))?;
        Ok(PositionWritten { ok: true, needs_full: false, queue_rev: Some(meta.rev) })
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn db_with(settings: &[(&str, Value)]) -> Db {
        let db = Db::open_in_memory().unwrap();
        for (key, value) in settings {
            nemora_core::settings::set_device(&db, key, value).unwrap();
        }
        db
    }

    fn meta(rev: &str) -> Value {
        json!({ "rev": rev, "libRev": 3, "len": 3, "knownTotal": 3, "skipped": [] })
    }

    #[test]
    fn an_empty_profile_reads_as_the_defaults() {
        let stored = read(&Db::open_in_memory().unwrap()).unwrap();
        assert_eq!(stored.state, ViewState::default());
        assert!(stored.unreadable.is_empty());
        assert_eq!(stored.written_at, None);
    }

    #[test]
    fn slices_are_read_as_written_and_filled() {
        let db = db_with(&[
            ("view.sortingStates", json!(r#"{"songsPage":"dateAddedAscending"}"#)),
            ("view.playback", json!(r#"{"volume":{"isMuted":false,"value":40},"isRepeating":"repeat-1"}"#)),
            ("view.writtenAt", json!(1797196196859.0)),
        ]);
        let stored = read(&db).unwrap();
        let sorting = stored.state.text("sortingStates").unwrap();
        assert!(sorting.starts_with(r#"{"songsPage":"dateAddedAscending","albumsPage":"aToZ""#), "{sorting}");
        assert_eq!(
            stored.state.slice("playback").unwrap().get("volume").unwrap().get("value"),
            Some(&Json::Number(40.0))
        );
        assert_eq!(stored.written_at, Some(1797196196859.0));
    }

    #[test]
    fn the_checkpoint_of_the_stored_queue_sets_its_index() {
        let queue = json!(r#"{"currentSongIndex":0,"queue":["a","b","c"],"queueType":"songs"}"#);
        let checkpoint = json!({ "rev": "r1", "currentSongIndex": 2, "currentSongId": "c" });
        let stored = read(&db_with(&[
            ("view.queue", queue.clone()),
            ("view.queueMeta", meta("r1")),
            ("view.queueCheckpoint", checkpoint.clone()),
        ]))
        .unwrap();
        assert_eq!(
            stored.state.text("queue").unwrap(),
            r#"{"currentSongIndex":2,"queue":["a","b","c"],"queueType":"songs"}"#
        );
        // A checkpoint of another queue is not this one's.
        let stored = read(&db_with(&[
            ("view.queue", queue),
            ("view.queueMeta", meta("r2")),
            ("view.queueCheckpoint", checkpoint),
        ]))
        .unwrap();
        assert_eq!(stored.state.slice("queue").unwrap().get("currentSongIndex"), Some(&Json::Number(0.0)));
    }

    #[test]
    fn the_queue_slice_becomes_the_core_queue() {
        let queue =
            json!({ "currentSongIndex": 1, "queue": ["a", "b", "c"], "queueType": "playlist", "queueId": "p1" });
        let playback = json!({ "currentSong": { "songId": "b", "stoppedPosition": 12.3456 } });
        let core = core_queue(&queue, Some(&playback), |_| true).0;
        assert_eq!(core.items.iter().map(|i| i.song_id.as_str()).collect::<Vec<_>>(), ["a", "b", "c"]);
        assert_eq!(core.items[0].source_kind.as_deref(), Some("playlist"));
        assert_eq!(core.items[0].source_id.as_deref(), Some("p1"));
        assert_eq!(core.index, 1);
        assert_eq!(core.position_ms, 12346);
        // No current song, no playback: the start.
        let empty = core_queue(&json!({ "currentSongIndex": null, "queue": [] }), None, |_| true).0;
        assert!(empty.items.is_empty());
        assert_eq!((empty.index, empty.position_ms), (0, 0));
    }

    #[test]
    fn unknown_songs_leave_the_core_queue_and_the_index_follows() {
        let queue = json!({ "currentSongIndex": 3, "queue": ["x", "a:7", "y", "b", "c"], "queueType": "songs" });
        let core = core_queue(&queue, None, |id| id != "x" && id != "y").0;
        // A version's view id is its song.
        assert_eq!(core.items.iter().map(|i| i.song_id.as_str()).collect::<Vec<_>>(), ["a", "b", "c"]);
        assert_eq!(core.index, 1, "b was at 3 and is at 1");
        // The current song itself unknown: the next known one.
        let core = core_queue(&json!({ "currentSongIndex": 2, "queue": ["a", "b", "y", "c"] }), None, |id| id != "y").0;
        assert_eq!(core.index, 2);
        // Nothing known: empty.
        assert!(core_queue(&json!({ "currentSongIndex": 0, "queue": ["y"] }), None, |_| false).0.items.is_empty());
    }

    #[test]
    fn the_index_from_the_last_full_write_matches_the_core_queue() {
        let queue_ids = vec!["A", "B", "A", "A:v1", "A:42", "unknown1", "C", "unknown2"];
        let known = |id: &str| matches!(id, "A" | "B" | "C");
        let base = json!({ "currentSongIndex": 0, "queue": queue_ids, "queueType": "songs" });
        let (core0, skipped, len) = core_queue(&base, None, known);
        let meta = QueueMeta { rev: "r1".into(), lib_rev: 1, len, known_total: core0.items.len(), skipped };
        for index in [None, Some(0), Some(1), Some(2), Some(3), Some(4), Some(5), Some(6), Some(7), Some(8), Some(99)] {
            let queue = json!({ "currentSongIndex": index, "queue": queue_ids, "queueType": "songs" });
            assert_eq!(core_index(&meta, index), core_queue(&queue, None, known).0.index, "view index {index:?}");
        }
        // Empty and all-unknown queues.
        let empty = QueueMeta { rev: "e".into(), lib_rev: 1, len: 0, known_total: 0, skipped: vec![] };
        assert_eq!(core_index(&empty, None), 0);
        assert_eq!(core_index(&empty, Some(0)), 0);
    }

    #[test]
    fn a_write_names_its_writer_and_keeps_the_views_own_keys() {
        let mut db = Db::open_in_memory().unwrap();
        assert_eq!(read_texts(&db).unwrap().written_by, None);
        let texts = HashMap::from([
            ("sortingStates".to_owned(), r#"{"songsPage":"zToA"}"#.to_owned()),
            ("nemora.sound".to_owned(), r#"{"semitones":-3}"#.to_owned()),
            ("nemora.other".to_owned(), "1".to_owned()),
        ]);
        write(&mut db, &texts, Stamp { now: 5.0, lib_rev: 1, by: NATIVE }).unwrap();
        let back = read_texts(&db).unwrap();
        assert_eq!((back.written_by.as_deref(), back.written_at), (Some(NATIVE), Some(5.0)));
        assert_eq!(back.local, HashMap::from([("nemora.sound".to_owned(), r#"{"semitones":-3}"#.to_owned())]));
        assert!(!back.slices.contains_key("nemora.sound"));
        write(&mut db, &HashMap::new(), Stamp { now: 6.0, lib_rev: 1, by: WEB }).unwrap();
        assert_eq!(read_texts(&db).unwrap().written_by.as_deref(), Some(WEB));
    }

    #[test]
    fn an_unreadable_slice_is_reported() {
        let stored = read(&db_with(&[("view.duels", json!("{not json"))])).unwrap();
        assert_eq!(stored.unreadable.len(), 1);
        assert_eq!(stored.unreadable[0].0, "duels");
    }
}
