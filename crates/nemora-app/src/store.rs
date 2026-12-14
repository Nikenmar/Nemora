//! The view's state in the profile's database, where the core keeps it: each slice's text in the
//! device setting `view.<slice>`, as `apps/desktop/src-tauri/src/persist.rs` writes it for the web
//! view (`persist_write`, `persist_queue_full`, `persist_queue_position`).
//!
//! Reading here gives what `persist_read` gives the web view: the slices as written, with the queue's
//! current index taken from the last position checkpoint when that checkpoint belongs to the stored
//! queue (the web view writes the index alone on Next, Previous, seek and pause).

use nemora_core::db::Db;
use serde::Deserialize;
use serde_json::Value;

use crate::json::{self, Json};
use crate::view_state::{SLICES, ViewState, ViewStateError};

const PREFIX: &str = "view.";
/// When the web view last wrote, in milliseconds since the epoch.
const WRITTEN_AT: &str = "view.writtenAt";
/// The stored queue's revision (`QueueMeta.rev` in persist.rs).
const QUEUE_META: &str = "view.queueMeta";
/// The last position checkpoint: the queue revision it belongs to and the current index.
const QUEUE_CHECKPOINT: &str = "view.queueCheckpoint";

/// The view's state as the profile holds it.
#[derive(Debug, Clone, PartialEq)]
pub struct Stored {
    pub state: ViewState,
    /// Slices whose text could not be read; they are at the defaults in `state`.
    pub unreadable: Vec<(&'static str, ViewStateError)>,
    /// When the web view last wrote; `None` before the first write that recorded it.
    pub written_at: Option<f64>,
}

/// A slice's text as stored: the device setting holds it as a JSON string.
fn stored_text(db: &Db, name: &str) -> nemora_core::Result<Option<String>> {
    Ok(nemora_core::settings::device(db, &format!("{PREFIX}{name}"))?.and_then(|value| match value {
        Value::String(text) => Some(text),
        _ => None,
    }))
}

/// `QueueMeta` of persist.rs, as far as reading needs it; the record is ignored unless it has the
/// whole shape persist.rs writes, as persist.rs ignores it.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
#[allow(dead_code)]
struct QueueMeta {
    rev: String,
    lib_rev: u64,
    len: usize,
    known_total: usize,
    skipped: Vec<usize>,
}

/// `QueueCheckpointRecord` of persist.rs.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
#[allow(dead_code)]
struct QueueCheckpoint {
    rev: String,
    current_song_index: Option<usize>,
    current_song_id: Option<String>,
}

/// The current index of the last position checkpoint, when it belongs to the stored queue.
fn checkpoint_index(db: &Db) -> nemora_core::Result<Option<Option<usize>>> {
    let record = |key| -> nemora_core::Result<Option<Value>> { nemora_core::settings::device(db, key) };
    let meta = record(QUEUE_META)?.and_then(|value| serde_json::from_value::<QueueMeta>(value).ok());
    let checkpoint = record(QUEUE_CHECKPOINT)?.and_then(|value| serde_json::from_value::<QueueCheckpoint>(value).ok());
    Ok(match (meta, checkpoint) {
        (Some(meta), Some(checkpoint)) if meta.rev == checkpoint.rev => Some(checkpoint.current_song_index),
        _ => None,
    })
}

/// The queue slice with the checkpoint's index in place of its own; `None` if it is not an object.
fn with_index(text: &str, index: Option<usize>) -> Option<String> {
    let mut queue = json::parse(text).ok()?;
    let index = index.map_or(Json::Null, |i| Json::Number(i as f64));
    queue.as_object_mut()?.insert("currentSongIndex", index);
    Some(queue.stringify())
}

/// The view's state from the profile, each slice filled from the defaults as a start fills it.
pub fn read(db: &Db) -> nemora_core::Result<Stored> {
    let mut texts = Vec::with_capacity(SLICES.len());
    for name in SLICES {
        texts.push((name, stored_text(db, name)?));
    }
    if let Some(index) = checkpoint_index(db)?
        && let Some((_, Some(queue))) = texts.iter_mut().find(|(name, _)| *name == "queue")
        && let Some(patched) = with_index(queue, index)
    {
        *queue = patched;
    }
    let (state, unreadable) =
        ViewState::load(|name| texts.iter().find(|(slice, _)| *slice == name).and_then(|(_, text)| text.clone()));
    let written_at = nemora_core::settings::device(db, WRITTEN_AT)?.and_then(|value| value.as_f64());
    Ok(Stored { state, unreadable, written_at })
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
    fn an_unreadable_slice_is_reported() {
        let stored = read(&db_with(&[("view.duels", json!("{not json"))])).unwrap();
        assert_eq!(stored.unreadable.len(), 1);
        assert_eq!(stored.unreadable[0].0, "duels");
    }
}
