//! PLAN/21 P21.4: one persistence layer for the view's local state, slice by slice, in the core.
//!
//! The view keeps its state in one webview `localStorage` blob. Each slice of it (preferences,
//! playback, the queue, sorting, the equalizer, the lyrics editor, duels, the artist-resolution
//! ignores) is written here as well - a device setting `view.<slice>`, and the queue also as the
//! core's own `queue_items` - and read back by the view to compare (the shadow read). The blob stays
//! the source until the comparison has stayed empty through daily use; the view's flag
//! `nemora.persist.readFromCore` (on) has this copy restore what the blob does not have.
//!
//! A slice is kept as the JSON text the view wrote, not parsed: serde_json's default float parsing
//! is not exact (2.2199999999999998 came back as 2.22, measured on the stand), so a parsed copy
//! would not round-trip. Only the queue is parsed, for `queue_items`, which holds no fractions.
//!
//! Writes are quiet (`App::write_quiet`): nothing the lists or the derived values read changes,
//! so no cache is dropped.

use std::collections::HashMap;

use nemora_core::queue::{Queue, QueueItem};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tauri::State;

use crate::app::App;
use crate::commands::{Res, fail};

const PREFIX: &str = "view.";
/// When the last write came: beside a difference at a start it says how old the core's copy was.
const WRITTEN_AT: &str = "view.writtenAt";
/// Who wrote last: `web` for these commands; the native build writes its own name. A copy written
/// by someone else is newer than the view's blob (`slicesToRestore`). 3.0.5 did not record it.
const WRITTEN_BY: &str = "view.writtenBy";
const WEB: &str = "web";
/// The view's own `localStorage` keys kept beside the slices (`other/localKeys.ts`), each as its
/// text in the device setting `view.local.<key>`.
pub const LOCAL_KEYS: &[&str] = &["nemora.sound", "nemora.correction", "nemora.resumePosition"];
const LOCAL_PREFIX: &str = "view.local.";
/// Compact metadata for the currently stored full queue composition (Q1).
const QUEUE_META: &str = "view.queueMeta";
/// Compact position checkpoint overlay for the matching `queue_rev` (Q1).
const QUEUE_CHECKPOINT: &str = "view.queueCheckpoint";

/// The slices of the view's `LocalStorage`, by its own names.
pub const SLICES: &[&str] = &[
    "preferences",
    "playback",
    "queue",
    "ignoredSeparateArtists",
    "ignoredSongsWithFeatArtists",
    "ignoredDuplicates",
    "sortingStates",
    "equalizerPreset",
    "lyricsEditorSettings",
    "duels",
];

/// The core's own queue, as `queue_items` and the `queue.*` settings hold it.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(specta::Type))]
pub struct CoreQueue {
    pub song_ids: Vec<String>,
    pub index: usize,
    pub position_ms: i64,
}

/// What the core keeps of the view's state: each slice's JSON text as written, and the queue.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(specta::Type))]
pub struct Persisted {
    pub slices: HashMap<String, String>,
    pub core_queue: Option<CoreQueue>,
    /// Milliseconds since the epoch; `None` before the first write that recorded it.
    pub written_at: Option<f64>,
    /// Composition revision of the stored queue, if written by Q1+.
    pub queue_rev: Option<String>,
    /// Who wrote last (`web`, `native`); `None` before the first write that recorded it.
    pub written_by: Option<String>,
    /// Each of [`LOCAL_KEYS`] written so far, as written.
    pub local: HashMap<String, String>,
}

/// Result of a full queue composition write (Q1).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(specta::Type))]
pub struct QueueFullResult {
    pub queue_rev: String,
}

/// Compact position checkpoint sent on Next / Previous / seek / pause without resending the ID list.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(specta::Type))]
pub struct QueuePositionCheckpoint {
    pub queue_rev: String,
    pub current_song_index: Option<usize>,
    pub current_song_id: Option<String>,
    pub playback: Option<String>,
    #[serde(default)]
    pub extra_slices: HashMap<String, String>,
}

/// Result of a compact position checkpoint write (Q1).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(specta::Type))]
pub struct QueuePositionResult {
    pub ok: bool,
    pub needs_full: bool,
    pub queue_rev: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct QueueMeta {
    rev: String,
    lib_rev: u64,
    len: usize,
    known_total: usize,
    /// Sorted original positions omitted from `queue_items` (unknown track or non-string entry).
    skipped: Vec<usize>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct QueueCheckpointRecord {
    rev: String,
    current_song_index: Option<usize>,
    current_song_id: Option<String>,
}

fn playback_position_ms(playback: Option<&Value>) -> i64 {
    let seconds =
        playback.and_then(|p| p.pointer("/currentSong/stoppedPosition")).and_then(Value::as_f64).unwrap_or(0.0);
    (seconds * 1000.0).round() as i64
}

/// The view's queue slice as the core's queue plus the sorted list of skipped original indices.
fn core_queue_with_meta(
    queue: &Value,
    playback: Option<&Value>,
    known: impl Fn(&str) -> bool,
) -> (Queue, Vec<usize>, usize) {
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
        let song_id = crate::view::parse_view_id(id).0;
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

#[cfg(test)]
fn core_queue(queue: &Value, playback: Option<&Value>, known: impl Fn(&str) -> bool) -> Queue {
    core_queue_with_meta(queue, playback, known).0
}

/// Exact algebraic equivalent of `core_queue`'s index projection using the compact `skipped` list.
fn core_index_from_meta(meta: &QueueMeta, current_song_index: Option<usize>) -> usize {
    if meta.known_total == 0 {
        return 0;
    }
    let current = current_song_index.unwrap_or(0).min(meta.len);
    let skipped_before = meta.skipped.partition_point(|&pos| pos < current);
    let known_before = current.saturating_sub(skipped_before);
    known_before.min(meta.known_total - 1)
}

fn now_ms_f64() -> f64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0.0, |d| d.as_millis() as f64)
}

fn stored_text(db: &nemora_core::db::Db, name: &str) -> nemora_core::Result<Option<String>> {
    Ok(nemora_core::settings::device(db, &format!("{PREFIX}{name}"))?.and_then(|v| match v {
        Value::String(text) => Some(text),
        _ => None,
    }))
}

fn read_meta(db: &nemora_core::db::Db) -> nemora_core::Result<Option<QueueMeta>> {
    Ok(nemora_core::settings::device(db, QUEUE_META)?.and_then(|v| serde_json::from_value(v).ok()))
}

fn read_checkpoint(db: &nemora_core::db::Db) -> nemora_core::Result<Option<QueueCheckpointRecord>> {
    Ok(nemora_core::settings::device(db, QUEUE_CHECKPOINT)?.and_then(|v| serde_json::from_value(v).ok()))
}

/// Overlays `currentSongIndex` from a matching Q1 checkpoint onto the stored `view.queue` JSON.
/// `Queue` holds only strings and integers (no floats), so round-tripping preserves exact values.
fn apply_queue_index_patch(raw_queue: &str, index: Option<usize>) -> Option<String> {
    let mut parsed: Value = serde_json::from_str(raw_queue).ok()?;
    let obj = parsed.as_object_mut()?;
    obj.insert(
        "currentSongIndex".to_owned(),
        match index {
            Some(i) => json!(i),
            None => Value::Null,
        },
    );
    serde_json::to_string(&parsed).ok()
}

/// Writes the slices given (any of [`SLICES`], each as its JSON text; other names are ignored),
/// beside the view's blob, atomically in one transaction.
#[tauri::command]
#[cfg_attr(test, specta::specta)]
pub fn persist_write(app: State<'_, App>, slices: HashMap<String, String>) -> Res<()> {
    write(&app, &slices).map_err(fail)?;
    Ok(())
}

/// Writes a full queue composition (and any co-changed slices) atomically in one transaction and
/// returns the new `queue_rev` token for subsequent compact position checkpoints (Q1).
#[tauri::command]
#[cfg_attr(test, specta::specta)]
pub fn persist_queue_full(app: State<'_, App>, slices: HashMap<String, String>) -> Res<QueueFullResult> {
    let queue_rev = write(&app, &slices).map_err(fail)?.unwrap_or_else(nemora_core::ids::random);
    Ok(QueueFullResult { queue_rev })
}

/// Writes a lightweight position checkpoint (current index + playback + non-queue slices) in one
/// transaction when `queue_rev` still matches, without rewriting `queue_items` or `view.queue` (Q1).
#[tauri::command]
#[cfg_attr(test, specta::specta)]
pub fn persist_queue_position(app: State<'_, App>, checkpoint: QueuePositionCheckpoint) -> Res<QueuePositionResult> {
    write_position(&app, &checkpoint).map_err(fail)
}

/// The view's own keys among `texts`; other names are left to the caller.
fn write_local(db: &nemora_core::db::Db, texts: &HashMap<String, String>) -> nemora_core::Result<()> {
    for key in LOCAL_KEYS {
        if let Some(text) = texts.get(*key) {
            nemora_core::settings::set_device(db, &format!("{LOCAL_PREFIX}{key}"), &Value::String(text.clone()))?;
        }
    }
    Ok(())
}

fn write(app: &App, slices: &HashMap<String, String>) -> nemora_core::Result<Option<String>> {
    let now = now_ms_f64();
    let lib_rev = app.revision();
    app.write_quiet(|db| {
        db.with_write_tx(|db| {
            nemora_core::settings::set_device(db, WRITTEN_AT, &Value::from(now))?;
            nemora_core::settings::set_device(db, WRITTEN_BY, &Value::from(WEB))?;
            write_local(db, slices)?;
            for name in SLICES {
                if let Some(text) = slices.get(*name) {
                    nemora_core::settings::set_device(db, &format!("{PREFIX}{name}"), &Value::String(text.clone()))?;
                }
            }
            if let Some(queue) = slices.get("queue").and_then(|text| serde_json::from_str::<Value>(text).ok()) {
                let playback = match slices.get("playback") {
                    Some(text) => Some(text.clone()),
                    None => stored_text(db, "playback")?,
                }
                .and_then(|text| serde_json::from_str::<Value>(&text).ok());
                // `queue_items` refers to `tracks`: a song the library does not have is left out.
                let ids = queue.get("queue").and_then(Value::as_array).cloned().unwrap_or_default();
                let known = nemora_core::queue::known_songs(
                    db,
                    ids.iter().filter_map(Value::as_str).map(|id| crate::view::parse_view_id(id).0),
                )?;
                let (core, skipped, total_len) =
                    core_queue_with_meta(&queue, playback.as_ref(), |id| known.contains(id));
                nemora_core::queue::save(db, &core)?;
                let rev = nemora_core::ids::random();
                let meta =
                    QueueMeta { rev: rev.clone(), lib_rev, len: total_len, known_total: core.items.len(), skipped };
                nemora_core::settings::set_device(db, QUEUE_META, &serde_json::to_value(&meta).unwrap_or(Value::Null))?;
                nemora_core::settings::set_device(db, QUEUE_CHECKPOINT, &Value::Null)?;
                return Ok(Some(rev));
            }
            // Playback-only update through legacy `persist_write`: keep `queue.position` in sync too.
            if let Some(playback_val) = slices.get("playback").and_then(|text| serde_json::from_str::<Value>(text).ok())
            {
                let position_ms = playback_position_ms(Some(&playback_val));
                nemora_core::queue::save_playback_ms(db, position_ms)?;
            }
            Ok(None)
        })
    })
}

fn write_position(app: &App, cp: &QueuePositionCheckpoint) -> nemora_core::Result<QueuePositionResult> {
    write_position_with_hook(app, cp, || Ok(()))
}

fn write_position_with_hook(
    app: &App,
    cp: &QueuePositionCheckpoint,
    after_index_hook: impl FnOnce() -> nemora_core::Result<()>,
) -> nemora_core::Result<QueuePositionResult> {
    let now = now_ms_f64();
    let live_lib_rev = app.revision();
    let mut hook = Some(after_index_hook);
    app.write_quiet(|db| {
        db.with_write_tx(|db| {
            let Some(meta) = read_meta(db)? else {
                return Ok(QueuePositionResult { ok: false, needs_full: true, queue_rev: None });
            };
            if meta.rev != cp.queue_rev {
                return Ok(QueuePositionResult { ok: false, needs_full: true, queue_rev: Some(meta.rev) });
            }
            // If the saved queue contained unknown IDs and the library changed since, require a full
            // rebuild so newly discovered or removed songs stay aligned with `queue_items`.
            if !meta.skipped.is_empty() && meta.lib_rev != live_lib_rev {
                return Ok(QueuePositionResult { ok: false, needs_full: true, queue_rev: Some(meta.rev) });
            }
            if let Some(idx) = cp.current_song_index
                && idx >= meta.len
            {
                return Ok(QueuePositionResult { ok: false, needs_full: true, queue_rev: Some(meta.rev) });
            }

            nemora_core::settings::set_device(db, WRITTEN_AT, &Value::from(now))?;
            nemora_core::settings::set_device(db, WRITTEN_BY, &Value::from(WEB))?;
            write_local(db, &cp.extra_slices)?;
            for name in SLICES {
                if *name == "queue" || *name == "playback" {
                    continue;
                }
                if let Some(text) = cp.extra_slices.get(*name) {
                    nemora_core::settings::set_device(db, &format!("{PREFIX}{name}"), &Value::String(text.clone()))?;
                }
            }
            if let Some(playback_text) = cp.playback.as_ref() {
                nemora_core::settings::set_device(
                    db,
                    &format!("{PREFIX}playback"),
                    &Value::String(playback_text.clone()),
                )?;
            }
            let playback_val = match cp.playback.as_deref() {
                Some(text) => serde_json::from_str::<Value>(text).ok(),
                None => stored_text(db, "playback")?.and_then(|text| serde_json::from_str::<Value>(&text).ok()),
            };
            let core_index = core_index_from_meta(&meta, cp.current_song_index);
            let position_ms = playback_position_ms(playback_val.as_ref());

            // Write index and position inside this single transaction, never touching `queue_items`.
            nemora_core::settings::set_device(db, "queue.index", &json!(core_index))?;
            if let Some(f) = hook.take() {
                f()?;
            }
            nemora_core::queue::save_playback_ms(db, position_ms)?;
            let record = QueueCheckpointRecord {
                rev: meta.rev.clone(),
                current_song_index: cp.current_song_index,
                current_song_id: cp.current_song_id.clone(),
            };
            nemora_core::settings::set_device(
                db,
                QUEUE_CHECKPOINT,
                &serde_json::to_value(&record).unwrap_or(Value::Null),
            )?;
            Ok(QueuePositionResult { ok: true, needs_full: false, queue_rev: Some(meta.rev) })
        })
    })
}

/// Every slice written so far, as written, and the core's queue, for the view to compare.
#[tauri::command]
#[cfg_attr(test, specta::specta)]
pub fn persist_read(app: State<'_, App>) -> Res<Persisted> {
    read(&app).map_err(fail)
}

fn read(app: &App) -> nemora_core::Result<Persisted> {
    let (_, persisted) = app.read_snapshot(|db| {
        let mut slices = HashMap::new();
        for name in SLICES {
            if let Some(text) = stored_text(db, name)? {
                slices.insert((*name).to_owned(), text);
            }
        }
        let meta = read_meta(db)?;
        let checkpoint = read_checkpoint(db)?;
        if let (Some(m), Some(cp)) = (meta.as_ref(), checkpoint.as_ref())
            && m.rev == cp.rev
            && let Some(raw_queue) = slices.get("queue")
            && let Some(patched) = apply_queue_index_patch(raw_queue, cp.current_song_index)
        {
            slices.insert("queue".to_owned(), patched);
        }
        let core_queue = nemora_core::queue::load(db)?.map(|queue| CoreQueue {
            song_ids: queue.items.iter().map(|item| item.song_id.clone()).collect(),
            index: queue.index,
            position_ms: queue.position_ms,
        });
        let written_at = nemora_core::settings::device(db, WRITTEN_AT)?.and_then(|value| value.as_f64());
        let written_by = nemora_core::settings::device(db, WRITTEN_BY)?.and_then(|value| match value {
            Value::String(name) => Some(name),
            _ => None,
        });
        let mut local = HashMap::new();
        for key in LOCAL_KEYS {
            if let Some(Value::String(text)) = nemora_core::settings::device(db, &format!("{LOCAL_PREFIX}{key}"))? {
                local.insert((*key).to_owned(), text);
            }
        }
        Ok(Persisted { slices, core_queue, written_at, queue_rev: meta.map(|m| m.rev), written_by, local })
    })?;
    Ok(persisted)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn the_queue_slice_becomes_the_core_queue() {
        let queue =
            json!({ "currentSongIndex": 1, "queue": ["a", "b", "c"], "queueType": "playlist", "queueId": "p1" });
        let playback = json!({ "currentSong": { "songId": "b", "stoppedPosition": 12.3456 } });
        let core = core_queue(&queue, Some(&playback), |_| true);
        assert_eq!(core.items.iter().map(|i| i.song_id.as_str()).collect::<Vec<_>>(), ["a", "b", "c"]);
        assert_eq!(core.items[0].source_kind.as_deref(), Some("playlist"));
        assert_eq!(core.items[0].source_id.as_deref(), Some("p1"));
        assert_eq!(core.index, 1);
        assert_eq!(core.position_ms, 12346);
        // No current song, no playback: the start.
        let empty = core_queue(&json!({ "currentSongIndex": null, "queue": [] }), None, |_| true);
        assert!(empty.items.is_empty());
        assert_eq!((empty.index, empty.position_ms), (0, 0));
    }

    #[test]
    fn unknown_songs_leave_the_core_queue_and_the_index_follows() {
        let queue = json!({ "currentSongIndex": 3, "queue": ["x", "a:7", "y", "b", "c"], "queueType": "songs" });
        let core = core_queue(&queue, None, |id| id != "x" && id != "y");
        // A version's view id is its song.
        assert_eq!(core.items.iter().map(|i| i.song_id.as_str()).collect::<Vec<_>>(), ["a", "b", "c"]);
        assert_eq!(core.index, 1, "b was at 3 and is at 1");
        // The current song itself unknown: the next known one.
        let core = core_queue(&json!({ "currentSongIndex": 2, "queue": ["a", "b", "y", "c"] }), None, |id| id != "y");
        assert_eq!(core.index, 2);
        // Nothing known: empty.
        assert!(core_queue(&json!({ "currentSongIndex": 0, "queue": ["y"] }), None, |_| false).items.is_empty());
    }

    #[test]
    fn every_slice_comes_back_as_written() {
        let dir = std::env::temp_dir().join(format!("nemora-persist-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let app = App::open(&dir).unwrap();
        let mut slices = HashMap::new();
        for name in SLICES {
            // Text as the view writes it, with a float serde_json would not parse back exactly.
            slices.insert(
                (*name).to_owned(),
                format!(r#"{{"slice":"{name}","at":2.2199999999999998,"list":[1,"x",null]}}"#),
            );
        }
        // Songs an empty library does not have: the slice comes back whole, the core queue stays empty.
        slices
            .insert("queue".to_owned(), r#"{"currentSongIndex":0,"queue":["s1","s2"],"queueType":"songs"}"#.to_owned());
        slices.insert("unknown".to_owned(), "1".to_owned());
        // The view's own keys come back as their text too.
        slices.insert("nemora.sound".to_owned(), r#"{"semitones":-2.5,"keepPitch":false}"#.to_owned());
        slices.insert("nemora.resumePosition".to_owned(), r#"{"songId":"s1","position":12.25}"#.to_owned());
        let before = read(&app).unwrap();
        assert_eq!((before.written_at, before.written_by), (None, None));
        write(&app, &slices).unwrap();
        let back = read(&app).unwrap();
        assert!(back.written_at.is_some_and(|at| at > 1e12), "when the write came is kept");
        for name in SLICES {
            assert_eq!(back.slices.get(*name), slices.get(*name), "{name}");
        }
        assert!(!back.slices.contains_key("unknown"));
        assert_eq!(back.core_queue, None);
        assert_eq!(back.written_by.as_deref(), Some("web"));
        assert_eq!(back.local.len(), 2);
        for key in ["nemora.sound", "nemora.resumePosition"] {
            assert_eq!(back.local.get(key), slices.get(key), "{key}");
        }
        assert!(!back.slices.contains_key("nemora.sound"), "a key of the view is not a slice");
        drop(app);
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn write_test_wav(path: &std::path::Path, half_period: usize) {
        let samples = 4410usize;
        let data_bytes = (samples * 4) as u32;
        let mut buf = Vec::with_capacity(44 + data_bytes as usize);
        buf.extend_from_slice(b"RIFF");
        buf.extend_from_slice(&(36 + data_bytes).to_le_bytes());
        buf.extend_from_slice(b"WAVEfmt ");
        buf.extend_from_slice(&16u32.to_le_bytes());
        buf.extend_from_slice(&1u16.to_le_bytes());
        buf.extend_from_slice(&2u16.to_le_bytes());
        buf.extend_from_slice(&44100u32.to_le_bytes());
        buf.extend_from_slice(&(44100u32 * 4).to_le_bytes());
        buf.extend_from_slice(&4u16.to_le_bytes());
        buf.extend_from_slice(&16u16.to_le_bytes());
        buf.extend_from_slice(b"data");
        buf.extend_from_slice(&data_bytes.to_le_bytes());
        let period = half_period.max(2);
        for i in 0..samples {
            let v: i16 = if (i / period).is_multiple_of(2) { 16000 } else { -16000 };
            buf.extend_from_slice(&v.to_le_bytes());
            buf.extend_from_slice(&v.to_le_bytes());
        }
        std::fs::write(path, buf).unwrap();
    }

    #[test]
    fn q1_core_index_from_meta_matches_core_queue_on_duplicates_versions_unknowns_and_bounds() {
        let queue_ids = vec!["A", "B", "A", "A:v1", "A:42", "unknown1", "C", "unknown2"];
        let known = |id: &str| matches!(id, "A" | "B" | "C");
        let base_q = json!({ "currentSongIndex": 0, "queue": queue_ids, "queueType": "songs" });
        let (core0, skipped, len) = core_queue_with_meta(&base_q, None, known);
        let meta = QueueMeta { rev: "r1".into(), lib_rev: 1, len, known_total: core0.items.len(), skipped };

        for idx in [None, Some(0), Some(1), Some(2), Some(3), Some(4), Some(5), Some(6), Some(7), Some(8), Some(99)] {
            let q = json!({ "currentSongIndex": idx, "queue": queue_ids, "queueType": "songs" });
            let expected = core_queue(&q, None, known).index;
            let got = core_index_from_meta(&meta, idx);
            assert_eq!(got, expected, "core index mismatch for view index {idx:?}");
        }

        // Empty and all-unknown queues
        let empty_meta = QueueMeta { rev: "e".into(), lib_rev: 1, len: 0, known_total: 0, skipped: vec![] };
        assert_eq!(core_index_from_meta(&empty_meta, None), 0);
        assert_eq!(core_index_from_meta(&empty_meta, Some(0)), 0);
    }

    #[test]
    fn q1_checkpoint_updates_index_and_playback_atomically_and_rejects_stale_or_invalid_revs() {
        let dir = std::env::temp_dir().join(format!("nemora-q1-persist-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let music = dir.join("music");
        std::fs::create_dir_all(&music).unwrap();
        write_test_wav(&music.join("a.wav"), 7);
        write_test_wav(&music.join("b.wav"), 13);
        write_test_wav(&music.join("c.wav"), 19);

        let app = App::open(&dir).unwrap();
        let (a, b, c, a_ver, a_var) = app
            .write(|db| {
                nemora_core::scan::scan_folders(db, &app.covers, std::slice::from_ref(&music))?;
                let page = nemora_core::library::songs(
                    db,
                    &nemora_core::library::SongScope::All,
                    &nemora_core::library::SongSort::TitleAsc,
                    0,
                    10,
                )?;
                let a = page.rows[0].song_id.clone();
                let b = page.rows[1].song_id.clone();
                let c = page.rows[2].song_id.clone();
                let a_var = format!("{}:{}", a, page.rows[0].variant_id);
                let vid = nemora_core::versions::create(
                    db,
                    &a,
                    &nemora_core::versions::Version {
                        id: 0,
                        song_id: a.clone(),
                        name: "V1".into(),
                        semitones: -1.0,
                        keep_pitch: false,
                        reverb: 0.0,
                        size: "room".into(),
                    },
                )?;
                Ok((a.clone(), b, c, format!("{a}:v{vid}"), a_var))
            })
            .unwrap();

        // Queue with duplicates, version, variant, unknown, and C:
        // ["A", "B", "A", "A:v1", "A:variant", "unknown-id", "C"]
        let view_ids =
            vec![a.clone(), b.clone(), a.clone(), a_ver.clone(), a_var.clone(), "unknown-id".into(), c.clone()];
        let initial_queue_json =
            serde_json::to_string(&json!({ "currentSongIndex": 0, "queue": view_ids, "queueType": "songs" })).unwrap();
        let exact_float_playback_0 =
            format!(r#"{{"currentSong":{{"songId":"{a}","stoppedPosition":2.2199999999999998}}}}"#);
        let mut slices = HashMap::new();
        slices.insert("queue".into(), initial_queue_json.clone());
        slices.insert("playback".into(), exact_float_playback_0);

        let rev = write(&app, &slices).unwrap().expect("full write returns queue_rev");
        let after_full = read(&app).unwrap();
        assert_eq!(after_full.queue_rev.as_deref(), Some(rev.as_str()));
        assert_eq!(
            after_full.core_queue.as_ref().unwrap().song_ids,
            vec![a.clone(), b.clone(), a.clone(), a.clone(), a.clone(), c.clone()]
        );
        assert_eq!(after_full.core_queue.as_ref().unwrap().index, 0);

        // Compact checkpoint 1: jump to "C" (view index 6 -> core index 5 because "unknown-id" at 5 is skipped)
        let exact_float_playback_1 =
            format!(r#"{{"currentSong":{{"songId":"{c}","stoppedPosition":42.219999999999998}}}}"#);
        let res1 = write_position(
            &app,
            &QueuePositionCheckpoint {
                queue_rev: rev.clone(),
                current_song_index: Some(6),
                current_song_id: Some(c.clone()),
                playback: Some(exact_float_playback_1.clone()),
                extra_slices: HashMap::from([(
                    "nemora.resumePosition".to_owned(),
                    format!(r#"{{"songId":"{c}","position":42.22}}"#),
                )]),
            },
        )
        .unwrap();
        assert_eq!(res1, QueuePositionResult { ok: true, needs_full: false, queue_rev: Some(rev.clone()) });

        let after_cp1 = read(&app).unwrap();
        // Raw `view.queue` in DB was NOT rewritten, yet `persist_read` reconstructs logical currentSongIndex = 6!
        assert_eq!(stored_text(&app.read(), "queue").unwrap().as_deref(), Some(initial_queue_json.as_str()));
        let logical_q: Value = serde_json::from_str(after_cp1.slices.get("queue").unwrap()).unwrap();
        assert_eq!(logical_q["currentSongIndex"], json!(6));
        assert_eq!(logical_q["queue"], json!(view_ids));
        // Exact float text preserved byte-for-byte
        assert_eq!(after_cp1.slices.get("playback").unwrap(), &exact_float_playback_1);
        assert_eq!(after_cp1.core_queue.as_ref().unwrap().index, 5);
        assert_eq!(after_cp1.core_queue.as_ref().unwrap().position_ms, 42220);
        // The view's own keys ride on a checkpoint too.
        assert_eq!(
            after_cp1.local.get("nemora.resumePosition"),
            Some(&format!(r#"{{"songId":"{c}","position":42.22}}"#))
        );

        // Stale revision rejected without modifying DB
        let stale = write_position(
            &app,
            &QueuePositionCheckpoint {
                queue_rev: "stale-rev".into(),
                current_song_index: Some(1),
                current_song_id: Some(b.clone()),
                playback: None,
                extra_slices: HashMap::new(),
            },
        )
        .unwrap();
        assert_eq!(stale, QueuePositionResult { ok: false, needs_full: true, queue_rev: Some(rev.clone()) });
        assert_eq!(read(&app).unwrap().core_queue.as_ref().unwrap().index, 5);

        // Out-of-bounds index rejected cleanly
        let oob = write_position(
            &app,
            &QueuePositionCheckpoint {
                queue_rev: rev.clone(),
                current_song_index: Some(99),
                current_song_id: None,
                playback: None,
                extra_slices: HashMap::new(),
            },
        )
        .unwrap();
        assert_eq!(oob, QueuePositionResult { ok: false, needs_full: true, queue_rev: Some(rev.clone()) });

        // Atomicity: injected failure AFTER queue.index write and BEFORE queue.position + checkpoint rolls back ALL!
        let err = write_position_with_hook(
            &app,
            &QueuePositionCheckpoint {
                queue_rev: rev.clone(),
                current_song_index: Some(2),
                current_song_id: Some(a.clone()),
                playback: Some(format!(r#"{{"currentSong":{{"songId":"{a}","stoppedPosition":99.0}}}}"#)),
                extra_slices: HashMap::new(),
            },
            || Err(nemora_core::Error::Tags("injected failure after index".into())),
        );
        assert!(err.is_err());
        let after_rollback = read(&app).unwrap();
        assert_eq!(after_rollback.core_queue.as_ref().unwrap().index, 5, "index must roll back with time");
        assert_eq!(after_rollback.core_queue.as_ref().unwrap().position_ms, 42220, "position must stay intact");
        assert_eq!(after_rollback.slices.get("playback").unwrap(), &exact_float_playback_1);

        // Library mutation when queue had unknown IDs triggers `needs_full: true`
        app.write(|db| nemora_core::playlists::set_favorite(db, &a, true)).unwrap();
        let after_lib_change = write_position(
            &app,
            &QueuePositionCheckpoint {
                queue_rev: rev.clone(),
                current_song_index: Some(1),
                current_song_id: Some(b),
                playback: None,
                extra_slices: HashMap::new(),
            },
        )
        .unwrap();
        assert_eq!(after_lib_change, QueuePositionResult { ok: false, needs_full: true, queue_rev: Some(rev) });

        drop(app);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn q1_legacy_profile_and_playback_only_write_work_cleanly() {
        let dir = std::env::temp_dir().join(format!("nemora-q1-legacy-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let music = dir.join("music");
        std::fs::create_dir_all(&music).unwrap();
        write_test_wav(&music.join("only.wav"), 11);

        let app = App::open(&dir).unwrap();
        let song_id = app
            .write(|db| {
                nemora_core::scan::scan_folders(db, &app.covers, std::slice::from_ref(&music))?;
                let page = nemora_core::library::songs(
                    db,
                    &nemora_core::library::SongScope::All,
                    &nemora_core::library::SongSort::TitleAsc,
                    0,
                    10,
                )?;
                let song_id = page.rows[0].song_id.clone();
                // Simulate a legacy profile: view.queue + queue_items exist, no view.queueMeta or checkpoint.
                nemora_core::settings::set_device(
                    db,
                    "view.queue",
                    &Value::String(format!(r#"{{"currentSongIndex":0,"queue":["{song_id}"],"queueType":"songs"}}"#)),
                )?;
                nemora_core::queue::save(
                    db,
                    &Queue {
                        items: vec![QueueItem {
                            song_id: song_id.clone(),
                            variant_hint: None,
                            source_kind: Some("songs".into()),
                            source_id: None,
                        }],
                        index: 0,
                        position_ms: 1000,
                    },
                )?;
                Ok(song_id)
            })
            .unwrap();

        let legacy = read(&app).unwrap();
        assert_eq!(legacy.queue_rev, None);
        assert_eq!(legacy.core_queue.as_ref().unwrap().position_ms, 1000);

        // Playback-only legacy write updates core queue position_ms without rewriting queue_items.
        let mut pb_only = HashMap::new();
        pb_only
            .insert("playback".into(), format!(r#"{{"currentSong":{{"songId":"{song_id}","stoppedPosition":7.5}}}}"#));
        write(&app, &pb_only).unwrap();
        assert_eq!(read(&app).unwrap().core_queue.as_ref().unwrap().position_ms, 7500);

        drop(app);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
