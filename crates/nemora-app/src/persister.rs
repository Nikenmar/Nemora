//! When the view's state is written, and how: the web view's `writeSinglePass` and `writeNow`
//! (`other/persistShadow.ts`), over [`crate::store`] instead of IPC.
//!
//! The persister remembers what the store last confirmed: each slice's text, and the queue's
//! revision, composition and index. A pass compares the state with it and writes one of three ways:
//!
//! - the queue's composition changed (its songs, their order, the source, the order before a
//!   shuffle, any other property but the index): the whole queue, with the playback and every
//!   other changed slice ([`store::write`], `persist_queue_full`);
//! - only the index or the playback changed: a position checkpoint, with the other changed slices
//!   ([`store::write_position`], `persist_queue_position`);
//! - otherwise the changed slices alone ([`store::write`], `persist_write`).
//!
//! A checkpoint the store refuses (its queue is not the one confirmed) forgets the confirmed queue,
//! and [`Persister::write_now`] writes it whole at once.

use std::collections::HashMap;

use nemora_core::db::Db;

use crate::json::{Json, Object};
use crate::store::{self, PositionCheckpoint, Stamp};
use crate::view_state::SLICES;

/// The queue's properties besides its songs that the view knows.
const KNOWN_QUEUE_KEYS: [&str; 5] = ["currentSongIndex", "queue", "queueType", "queueId", "queueBeforeShuffle"];

/// What a pass did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    /// Nothing had changed.
    Idle,
    Written,
    /// The store's queue is not the confirmed one: the next pass writes the queue whole.
    NeedsFull,
    /// The store refused the write; nothing is taken as confirmed.
    Failed(String),
}

/// The queue's composition: everything in it but the index (`snapshotQueueComposition`).
#[derive(Debug, Clone, PartialEq)]
struct Composition {
    ids: Vec<Json>,
    queue_type: Json,
    queue_id: Json,
    before_shuffle: Option<Vec<Json>>,
    /// The other properties, as `canonical` writes them; empty when there are none.
    extra: String,
}

#[derive(Debug, Clone, PartialEq)]
struct ConfirmedQueue {
    rev: String,
    composition: Composition,
    index: Json,
}

/// `value[key]`, `undefined` where it is not there or `value` is not an object.
fn prop(value: &Json, key: &str) -> Json {
    value.get(key).cloned().unwrap_or(Json::Undefined)
}

/// `JSON.stringify(value) ?? 'null'`.
fn text(value: &Json) -> String {
    match value {
        Json::Undefined => "null".to_owned(),
        value => value.stringify(),
    }
}

/// `canonical` of persistShadow.ts: JSON with object keys sorted by UTF-16 code units.
fn canonical(value: &Json) -> String {
    fn sorted(value: &Json) -> Json {
        match value {
            Json::Object(object) => {
                let mut entries: Vec<(String, Json)> = object.iter().map(|(k, v)| (k.to_owned(), sorted(v))).collect();
                entries.sort_by(|(a, _), (b, _)| a.encode_utf16().cmp(b.encode_utf16()));
                Json::Object(entries.into_iter().collect::<Object>())
            }
            Json::Array(items) => Json::Array(items.iter().map(sorted).collect()),
            value => value.clone(),
        }
    }
    text(&sorted(value))
}

fn composition(queue: &Json) -> Composition {
    let ids = prop(queue, "queue").as_array().map(<[Json]>::to_vec).unwrap_or_default();
    let before_shuffle = prop(queue, "queueBeforeShuffle").as_array().map(<[Json]>::to_vec);
    let mut extra: Vec<(String, Json)> = match queue {
        Json::Object(object) => object
            .iter()
            .filter(|(key, value)| !KNOWN_QUEUE_KEYS.contains(key) && !matches!(value, Json::Undefined))
            .map(|(key, value)| (key.to_owned(), value.clone()))
            .collect(),
        _ => Vec::new(),
    };
    extra.sort_by(|(a, _), (b, _)| a.encode_utf16().cmp(b.encode_utf16()));
    let extra = if extra.is_empty() { String::new() } else { canonical(&Json::Object(extra.into_iter().collect())) };
    Composition { ids, queue_type: prop(queue, "queueType"), queue_id: prop(queue, "queueId"), before_shuffle, extra }
}

/// The view's index as the checkpoint command takes it: `None` for `null`; an index that is not a
/// whole number from 0 is refused, as the command's arguments refuse it.
fn checkpoint_index(index: &Json) -> Result<Option<usize>, String> {
    match index {
        Json::Null => Ok(None),
        Json::Number(n) if *n >= 0.0 && n.fract() == 0.0 && *n <= usize::MAX as f64 => Ok(Some(*n as usize)),
        other => Err(format!("currentSongIndex {} is not an index", text(other))),
    }
}

/// What the store last confirmed of the view's state.
#[derive(Debug, Clone, Default)]
pub struct Persister {
    slices: HashMap<&'static str, String>,
    queue: Option<ConfirmedQueue>,
}

impl Persister {
    pub fn new() -> Self {
        Self::default()
    }

    /// One pass over `storage` (the view's `localStorage` object), stamped. A database error is
    /// returned as [`Outcome::Failed`].
    pub fn write_pass(&mut self, db: &mut Db, storage: &Json, stamp: Stamp<'_>) -> Outcome {
        let mut changed: Vec<(&'static str, String)> = Vec::new();
        for name in SLICES.into_iter().filter(|name| *name != "queue") {
            let text = text(&prop(storage, name));
            if self.slices.get(name) != Some(&text) {
                changed.push((name, text));
            }
        }
        let queue = prop(storage, "queue");
        let current = composition(&queue);
        let index = match prop(&queue, "currentSongIndex") {
            Json::Undefined => Json::Null,
            index => index,
        };
        let playback_changed = changed.iter().any(|(name, _)| *name == "playback");

        let confirmed = match &self.queue {
            Some(confirmed) if confirmed.composition == current => confirmed.clone(),
            _ => {
                let mut slices: HashMap<String, String> =
                    changed.iter().map(|(name, text)| ((*name).to_owned(), text.clone())).collect();
                slices.insert("queue".to_owned(), text(&queue));
                slices.entry("playback".to_owned()).or_insert_with(|| text(&prop(storage, "playback")));
                return match store::write(db, &slices, stamp) {
                    Ok(rev) => {
                        let rev = rev.unwrap_or_else(nemora_core::ids::random);
                        self.queue = Some(ConfirmedQueue { rev, composition: current, index });
                        for name in SLICES.into_iter().filter(|name| *name != "queue") {
                            if let Some(text) = slices.remove(name) {
                                self.slices.insert(name, text);
                            }
                        }
                        Outcome::Written
                    }
                    Err(error) => Outcome::Failed(error.to_string()),
                };
            }
        };

        if confirmed.index != index || playback_changed {
            let current_song_index = match checkpoint_index(&index) {
                Ok(i) => i,
                Err(error) => return Outcome::Failed(error),
            };
            let song_id = current_song_index.and_then(|i| current.ids.get(i)).and_then(Json::as_str);
            let extra: HashMap<String, String> = changed
                .iter()
                .filter(|(name, _)| *name != "playback")
                .map(|(name, text)| ((*name).to_owned(), text.clone()))
                .collect();
            let playback = changed.iter().find(|(name, _)| *name == "playback").map(|(_, text)| text.as_str());
            let checkpoint = PositionCheckpoint {
                queue_rev: &confirmed.rev,
                current_song_index,
                current_song_id: song_id,
                playback,
                extra_slices: &extra,
            };
            return match store::write_position(db, &checkpoint, stamp) {
                Ok(written) if written.ok => {
                    self.queue = Some(ConfirmedQueue { index, ..confirmed });
                    self.slices.extend(changed);
                    Outcome::Written
                }
                Ok(written) if written.needs_full => {
                    self.queue = None;
                    Outcome::NeedsFull
                }
                Ok(_) => Outcome::Failed("the checkpoint was refused".to_owned()),
                Err(error) => Outcome::Failed(error.to_string()),
            };
        }

        if changed.is_empty() {
            return Outcome::Idle;
        }
        let slices: HashMap<String, String> =
            changed.iter().map(|(name, text)| ((*name).to_owned(), text.clone())).collect();
        match store::write(db, &slices, stamp) {
            Ok(_) => {
                self.slices.extend(changed);
                Outcome::Written
            }
            Err(error) => Outcome::Failed(error.to_string()),
        }
    }

    /// Writes `storage` now: a pass, and one more when the store asked for the whole queue.
    pub fn write_now(&mut self, db: &mut Db, storage: &Json, stamp: Stamp<'_>) -> Outcome {
        match self.write_pass(db, storage, stamp) {
            Outcome::NeedsFull => self.write_pass(db, storage, stamp),
            outcome => outcome,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::json;

    fn storage(queue: &str, playback: &str) -> Json {
        let defaults = crate::view_state::ViewState::default();
        let mut object: Object =
            SLICES.into_iter().map(|name| (name.to_owned(), defaults.slice(name).unwrap().clone())).collect();
        object.insert("queue", json::parse(queue).unwrap());
        object.insert("playback", json::parse(playback).unwrap());
        Json::Object(object)
    }

    fn at(now: f64, lib_rev: u64) -> Stamp<'static> {
        Stamp { now, lib_rev, by: store::NATIVE }
    }

    fn ids(n: usize) -> String {
        (0..n).map(|i| format!("\"song-{i}\"")).collect::<Vec<_>>().join(",")
    }

    fn queue(index: &str, rest: &str) -> String {
        format!(r#"{{"currentSongIndex":{index},"queue":[{}],"queueType":"songs"{rest}}}"#, ids(50))
    }

    fn playback(at: f64) -> String {
        format!(
            r#"{{"currentSong":{{"songId":"song-0","stoppedPosition":{at}}},"volume":{{"isMuted":false,"value":50}}}}"#
        )
    }

    fn setting(db: &Db, key: &str) -> Option<serde_json::Value> {
        nemora_core::settings::device(db, key).unwrap()
    }

    #[test]
    fn the_index_and_the_playback_go_as_a_checkpoint_and_the_composition_whole() {
        let mut db = Db::open_in_memory().unwrap();
        let mut persister = Persister::new();
        assert_eq!(
            persister.write_now(&mut db, &storage(&queue("0", ""), &playback(0.0)), at(1.0, 1)),
            Outcome::Written
        );
        let rev = setting(&db, "view.queueMeta").unwrap()["rev"].as_str().unwrap().to_owned();
        let queue_text = store::slice_text(&db, "queue").unwrap().unwrap();

        // A seek before any Next: the playback goes as a checkpoint of the index it is at.
        assert_eq!(setting(&db, "view.queueCheckpoint"), Some(serde_json::Value::Null));
        assert_eq!(
            persister.write_now(&mut db, &storage(&queue("0", ""), &playback(0.5)), at(1.5, 1)),
            Outcome::Written
        );
        assert_eq!(setting(&db, "view.queueCheckpoint").unwrap()["currentSongIndex"], 0);

        // Next: a checkpoint, the queue slice untouched.
        assert_eq!(
            persister.write_now(&mut db, &storage(&queue("1", ""), &playback(1.25)), at(2.0, 1)),
            Outcome::Written
        );
        let checkpoint = setting(&db, "view.queueCheckpoint").unwrap();
        assert_eq!(checkpoint["rev"], rev.as_str());
        assert_eq!(
            (checkpoint["currentSongIndex"].as_u64(), checkpoint["currentSongId"].as_str()),
            (Some(1), Some("song-1"))
        );
        assert_eq!(store::slice_text(&db, "queue").unwrap().unwrap(), queue_text);
        assert!(store::slice_text(&db, "playback").unwrap().unwrap().contains("1.25"));

        // Seek at the same index: the playback alone.
        assert_eq!(
            persister.write_now(&mut db, &storage(&queue("1", ""), &playback(33.75)), at(3.0, 1)),
            Outcome::Written
        );
        assert!(store::slice_text(&db, "playback").unwrap().unwrap().contains("33.75"));
        assert_eq!(setting(&db, "view.writtenAt"), Some(serde_json::json!(3.0)));

        // Nothing changed: nothing written.
        assert_eq!(
            persister.write_now(&mut db, &storage(&queue("1", ""), &playback(33.75)), at(4.0, 1)),
            Outcome::Idle
        );
        assert_eq!(setting(&db, "view.writtenAt"), Some(serde_json::json!(3.0)));

        // Every change of composition writes the queue whole, under a new revision.
        let reordered = format!(
            r#"{{"currentSongIndex":1,"queue":["song-1","song-0",{}],"queueType":"songs""#,
            ids(50).splitn(3, ',').nth(2).unwrap()
        );
        let changes = [
            format!("{reordered}}}"),
            format!(r#"{reordered},"queueBeforeShuffle":[1,0]}}"#),
            format!(r#"{reordered},"queueBeforeShuffle":[1,0],"queueId":"pl-1"}}"#),
            format!(r#"{reordered},"queueBeforeShuffle":[1,0],"queueId":"pl-1","customFlag":true}}"#),
            r#"{"currentSongIndex":null,"queue":[],"queueType":"songs"}"#.to_owned(),
        ];
        let mut revs = vec![rev];
        for (i, queue) in changes.iter().enumerate() {
            assert_eq!(
                persister.write_now(&mut db, &storage(queue, &playback(0.0)), at(10.0 + i as f64, 1)),
                Outcome::Written
            );
            assert_eq!(store::slice_text(&db, "queue").unwrap().as_ref(), Some(queue), "{i}");
            let rev = setting(&db, "view.queueMeta").unwrap()["rev"].as_str().unwrap().to_owned();
            assert!(!revs.contains(&rev), "{i}: a new revision");
            assert_eq!(setting(&db, "view.queueCheckpoint"), Some(serde_json::Value::Null));
            revs.push(rev);
        }
    }

    #[test]
    fn a_slice_without_the_queue_is_written_alone() {
        let mut db = Db::open_in_memory().unwrap();
        let mut persister = Persister::new();
        let mut state = storage(&queue("0", ""), &playback(0.0));
        persister.write_now(&mut db, &state, at(1.0, 1));
        let meta = setting(&db, "view.queueMeta");
        state.as_object_mut().unwrap().insert("sortingStates", json::parse(r#"{"songsPage":"zToA"}"#).unwrap());
        assert_eq!(persister.write_now(&mut db, &state, at(2.0, 1)), Outcome::Written);
        assert_eq!(store::slice_text(&db, "sortingStates").unwrap().as_deref(), Some(r#"{"songsPage":"zToA"}"#));
        assert_eq!(setting(&db, "view.queueMeta"), meta, "the queue was not written again");
        assert_eq!(setting(&db, "view.queueCheckpoint"), Some(serde_json::Value::Null));
    }

    #[test]
    fn a_store_whose_queue_moved_on_gets_the_queue_whole() {
        let mut db = Db::open_in_memory().unwrap();
        let mut persister = Persister::new();
        persister.write_now(&mut db, &storage(&queue("0", ""), &playback(0.0)), at(1.0, 1));
        // Another writer (the other view) wrote its queue since.
        let mut other = Persister::new();
        other.write_now(
            &mut db,
            &storage(r#"{"currentSongIndex":0,"queue":["x"],"queueType":"songs"}"#, &playback(0.0)),
            Stamp { now: 2.0, lib_rev: 1, by: store::WEB },
        );
        let state = storage(&queue("2", ""), &playback(5.0));
        assert_eq!(persister.write_pass(&mut db, &state, at(3.0, 1)), Outcome::NeedsFull);
        assert_eq!(persister.write_now(&mut db, &state, at(3.0, 1)), Outcome::Written);
        assert_eq!(store::slice_text(&db, "queue").unwrap().unwrap(), queue("2", ""));
        // A library changed under a queue with songs it lacked: written whole too.
        assert_eq!(
            persister.write_now(&mut db, &storage(&queue("3", ""), &playback(5.0)), at(4.0, 2)),
            Outcome::Written
        );
        assert_eq!(store::slice_text(&db, "queue").unwrap().unwrap(), queue("3", ""));
    }

    #[test]
    fn extra_queue_keys_compare_in_any_order() {
        let a = composition(&json::parse(r#"{"queue":[],"b":{"y":1,"x":2},"a":1}"#).unwrap());
        let b = composition(&json::parse(r#"{"a":1,"b":{"x":2,"y":1},"queue":[]}"#).unwrap());
        assert_eq!(a, b);
        assert_eq!(a.extra, r#"{"a":1,"b":{"x":2,"y":1}}"#);
        assert_eq!(text(&Json::Undefined), "null");
    }
}
