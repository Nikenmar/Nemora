//! PLAN/21 P21.4: one persistence layer for the view's local state, slice by slice, in the core.
//!
//! The view keeps its state in one webview `localStorage` blob. Each slice of it (preferences,
//! playback, the queue, sorting, the equalizer, the lyrics editor, duels, the artist-resolution
//! ignores) is written here as well - a device setting `view.<slice>`, and the queue also as the
//! core's own `queue_items` - and read back by the view to compare (the shadow read). The blob stays
//! the source until the comparison has stayed empty through daily use; the view's flag
//! `nemora.persist.readFromCore` (on) has this copy restore what the blob does not have.
//!
//! The reading and writing are `nemora_app::store`, which the native build shares; these are its
//! commands for the web view. Writes are quiet (`App::write_quiet`): nothing the lists or the
//! derived values read changes, so no cache is dropped.

use std::collections::HashMap;

#[cfg(doc)]
use nemora_app::store::LOCAL_KEYS;
use nemora_app::store::{self, PositionCheckpoint, Stamp};
use serde::{Deserialize, Serialize};
use tauri::State;

use crate::app::App;
use crate::commands::{Res, fail};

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

fn now_ms_f64() -> f64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0.0, |d| d.as_millis() as f64)
}

/// Writes the slices given (any of the view's slices, each as its JSON text; other names are
/// ignored), beside the view's blob, atomically in one transaction.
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

fn write(app: &App, slices: &HashMap<String, String>) -> nemora_core::Result<Option<String>> {
    let stamp = Stamp { now: now_ms_f64(), lib_rev: app.revision(), by: store::WEB };
    app.write_quiet(|db| store::write(db, slices, stamp))
}

fn write_position(app: &App, cp: &QueuePositionCheckpoint) -> nemora_core::Result<QueuePositionResult> {
    write_position_with_hook(app, cp, || Ok(()))
}

fn write_position_with_hook(
    app: &App,
    cp: &QueuePositionCheckpoint,
    after_index_hook: impl FnOnce() -> nemora_core::Result<()>,
) -> nemora_core::Result<QueuePositionResult> {
    let stamp = Stamp { now: now_ms_f64(), lib_rev: app.revision(), by: store::WEB };
    let checkpoint = PositionCheckpoint {
        queue_rev: &cp.queue_rev,
        current_song_index: cp.current_song_index,
        current_song_id: cp.current_song_id.as_deref(),
        playback: cp.playback.as_deref(),
        extra_slices: &cp.extra_slices,
    };
    let written = app.write_quiet(|db| store::write_position_with_hook(db, &checkpoint, stamp, after_index_hook))?;
    Ok(QueuePositionResult { ok: written.ok, needs_full: written.needs_full, queue_rev: written.queue_rev })
}

/// Every slice written so far, as written, and the core's queue, for the view to compare.
#[tauri::command]
#[cfg_attr(test, specta::specta)]
pub fn persist_read(app: State<'_, App>) -> Res<Persisted> {
    read(&app).map_err(fail)
}

fn read(app: &App) -> nemora_core::Result<Persisted> {
    let (_, persisted) = app.read_snapshot(|db| {
        let texts = store::read_texts(db)?;
        let core_queue = nemora_core::queue::load(db)?.map(|queue| CoreQueue {
            song_ids: queue.items.iter().map(|item| item.song_id.clone()).collect(),
            index: queue.index,
            position_ms: queue.position_ms,
        });
        Ok(Persisted {
            slices: texts.slices,
            core_queue,
            written_at: texts.written_at,
            queue_rev: texts.queue_rev,
            written_by: texts.written_by,
            local: texts.local,
        })
    })?;
    Ok(persisted)
}

#[cfg(test)]
mod tests {
    use super::*;
    use nemora_core::queue::{Queue, QueueItem};
    use serde_json::{Value, json};

    #[test]
    fn every_slice_comes_back_as_written() {
        let dir = std::env::temp_dir().join(format!("nemora-persist-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let app = App::open(&dir).unwrap();
        let mut slices = HashMap::new();
        for name in nemora_app::view_state::SLICES {
            // Text as the view writes it, with a float serde_json would not parse back exactly.
            slices.insert(
                name.to_owned(),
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
        for name in nemora_app::view_state::SLICES {
            assert_eq!(back.slices.get(name), slices.get(name), "{name}");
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
        assert_eq!(store::slice_text(&app.read(), "queue").unwrap().as_deref(), Some(initial_queue_json.as_str()));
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
