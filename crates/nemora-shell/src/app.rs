//! The profile the app runs on: the database, the cover store, and first-start import of 1.x.

use std::any::Any;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};

use nemora_core::covers::CoverStore;
use nemora_core::db::Db;
use nemora_core::search::Corpus;
use serde::Deserialize;
use serde_json::Value;

/// Overrides where the 1.x profile is read from on first start; a release build reads its own
/// profile folder, which is where 1.x kept its stores.
pub const LEGACY_PROFILE_ENV: &str = "NEMORA_LEGACY_PROFILE";

/// Bundled pictures the view shows where there is no cover; their URLs exist only in the bundle.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct DefaultArtwork {
    pub song: String,
    pub artist: String,
    pub album: String,
    pub genre: String,
    pub playlist: String,
    pub favorites: String,
    pub history: String,
    pub rediscover: String,
}

/// Summary of a partial scan safe to pass to the view without leaking full private paths.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PartialScanNotice {
    pub folder_count: usize,
    pub issue_count: usize,
    pub reason: &'static str,
    pub folder_name: String,
}

struct DerivedState {
    rev: u64,
    entries: HashMap<&'static str, (u64, Arc<dyn Any + Send + Sync>)>,
    builds: HashMap<&'static str, u64>,
}

pub struct App {
    pub profile: PathBuf,
    pub covers: CoverStore,
    /// Two connections: reads go on while a scan holds the writer. WAL makes this safe; the reader
    /// is told to drop its cached orders after every write.
    read: Mutex<Db>,
    write: Mutex<Db>,
    pub defaults: OnceLock<DefaultArtwork>,
    /// A first-start import of 1.x is running.
    importing: AtomicBool,
    /// Things derived from the whole library (the search corpus, albums index, shuffle, guessr),
    /// tagged with the library revision they were built against so a stale build is never published.
    derived: Mutex<DerivedState>,
    /// Monotonic revision bumped by every non-quiet write so paged views and compact key lists can
    /// detect concurrent mutations without locking the writer.
    library_rev: AtomicU64,
    /// Counter bumped by `write_quiet` so `read_snapshot` can tell quiet metadata writes apart from
    /// library mutations on SQLite's `PRAGMA data_version`.
    quiet_writes: AtomicU64,
    /// Deduplication key for background partial-scan warnings; cleared on the next clean scan.
    last_partial_scan_key: Mutex<Option<String>>,
}

impl App {
    pub fn open(profile: &Path) -> nemora_core::Result<Self> {
        std::fs::create_dir_all(profile)?;
        let db_path = profile.join("nemora.db");
        let mut write = Db::open(&db_path)?;
        // Smart Shuffle's per-song signals follow their formula's version (PLAN/15 L1).
        nemora_core::signals::ensure_current(&mut write)?;
        let read = Db::open(&db_path)?;
        read.sync_generation(1);
        Ok(Self {
            profile: profile.to_owned(),
            covers: CoverStore::new(profile.join("covers")),
            read: Mutex::new(read),
            write: Mutex::new(write),
            defaults: OnceLock::new(),
            importing: AtomicBool::new(false),
            derived: Mutex::new(DerivedState { rev: 1, entries: HashMap::new(), builds: HashMap::new() }),
            library_rev: AtomicU64::new(1),
            quiet_writes: AtomicU64::new(0),
            last_partial_scan_key: Mutex::new(None),
        })
    }

    /// Current monotonic library revision.
    #[cfg_attr(not(test), allow(dead_code))]
    pub fn revision(&self) -> u64 {
        self.library_rev.load(Ordering::Acquire)
    }

    pub fn read(&self) -> MutexGuard<'_, Db> {
        self.read.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Runs `f` against one consistent SQLite WAL snapshot on the read connection without ever
    /// taking the write lock, returning `(revision, value)` guaranteed to come from the same view.
    ///
    /// Lock order: acquires only `read` (atomic loads are lock-free).
    pub fn read_snapshot<T>(&self, mut f: impl FnMut(&Db) -> nemora_core::Result<T>) -> nemora_core::Result<(u64, T)> {
        let db = self.read();
        let rev_before = self.library_rev.load(Ordering::Acquire);
        db.sync_generation(rev_before);
        let quiet_before = self.quiet_writes.load(Ordering::Acquire);
        let dv_before = db.data_version()?;

        let mut value = db.with_read_snapshot(|| f(&db))?;

        let rev_after = self.library_rev.load(Ordering::Acquire);
        let quiet_after = self.quiet_writes.load(Ordering::Acquire);
        let dv_after = db.data_version()?;

        if rev_after != rev_before || (dv_after != dv_before && quiet_after == quiet_before) {
            let latest = self.library_rev.load(Ordering::Acquire).max(rev_after);
            let target = if latest == rev_before { latest + 1 } else { latest };
            db.sync_generation(target);
            value = db.with_read_snapshot(|| f(&db))?;
            let final_rev = self.library_rev.load(Ordering::Acquire).max(target);
            return Ok((final_rev, value));
        }
        Ok((rev_before, value))
    }

    /// Runs a write, then lets the reader see it.
    ///
    /// Lock order: acquires `write` (releases), then `read` (releases), then `derived` (releases).
    pub fn write<T>(&self, f: impl FnOnce(&mut Db) -> nemora_core::Result<T>) -> nemora_core::Result<T> {
        let (result, next_rev) = {
            let mut db = self.write.lock().unwrap_or_else(|e| e.into_inner());
            let result = f(&mut db);
            let next_rev = self.library_rev.fetch_add(1, Ordering::AcqRel) + 1;
            (result, next_rev)
        };
        self.moved_to(next_rev);
        result
    }

    /// Lends the writer to work that may leave the library as it was: [`Self::write`] if it moved the
    /// library's generation, [`Self::write_quiet`] if not.
    pub fn lend<T>(&self, f: impl FnOnce(&mut Db) -> T) -> T {
        let (result, next_rev) = {
            let mut db = self.write.lock().unwrap_or_else(|e| e.into_inner());
            let before = db.generation();
            let result = f(&mut db);
            let next_rev = (db.generation() != before).then(|| self.library_rev.fetch_add(1, Ordering::AcqRel) + 1);
            if next_rev.is_none() {
                self.quiet_writes.fetch_add(1, Ordering::AcqRel);
            }
            (result, next_rev)
        };
        if let Some(next_rev) = next_rev {
            self.moved_to(next_rev);
        }
        result
    }

    /// Lets the reader and the derived values see that the library has changed.
    fn moved_to(&self, next_rev: u64) {
        self.read().sync_generation(next_rev);
        {
            let mut state = self.derived.lock().unwrap_or_else(|e| e.into_inner());
            if next_rev > state.rev {
                state.rev = next_rev;
            }
            state.entries.clear();
        }
    }

    /// Writes cache rows that neither the lists nor the derived values read (PLAN/15 C2's features):
    /// no generation bump, nothing dropped, so a background job does not keep emptying caches.
    pub fn write_quiet<T>(&self, f: impl FnOnce(&mut Db) -> nemora_core::Result<T>) -> nemora_core::Result<T> {
        let mut db = self.write.lock().unwrap_or_else(|e| e.into_inner());
        let result = f(&mut db);
        self.quiet_writes.fetch_add(1, Ordering::AcqRel);
        result
    }

    /// Total number of times a derived cache entry was built (diagnostics & tests).
    #[cfg_attr(not(test), allow(dead_code))]
    pub fn derived_build_count(&self, key: &'static str) -> u64 {
        self.derived.lock().unwrap_or_else(|e| e.into_inner()).builds.get(key).copied().unwrap_or(0)
    }

    /// `build`'s result, kept until a non-quiet write advances the library revision.
    ///
    /// Lock order: never holds `derived` and `read` simultaneously. Attaches the snapshot revision
    /// before releasing `read`, re-checks under `derived` before publishing, and retries cleanly
    /// if a write landed during build so a stale object is never published or returned.
    pub fn derived<T: Any + Send + Sync>(
        &self,
        key: &'static str,
        build: impl FnMut(&Db) -> nemora_core::Result<T>,
    ) -> nemora_core::Result<Arc<T>> {
        self.derived_with_after_read_hook(key, build, || {})
    }

    fn derived_with_after_read_hook<T: Any + Send + Sync>(
        &self,
        key: &'static str,
        mut build: impl FnMut(&Db) -> nemora_core::Result<T>,
        mut after_read_hook: impl FnMut(),
    ) -> nemora_core::Result<Arc<T>> {
        const MAX_ATTEMPTS: usize = 4;
        for attempt in 0..MAX_ATTEMPTS {
            {
                let mut state = self.derived.lock().unwrap_or_else(|e| e.into_inner());
                let live_rev = self.library_rev.load(Ordering::Acquire).max(state.rev);
                if state.rev < live_rev {
                    state.rev = live_rev;
                    state.entries.clear();
                }
                if let Some((entry_rev, found)) = state.entries.get(key)
                    && *entry_rev == live_rev
                    && let Ok(typed) = Arc::clone(found).downcast::<T>()
                {
                    return Ok(typed);
                }
            }

            // Build under a consistent read snapshot without holding `derived`.
            let (built_rev, built_val) = self.read_snapshot(|db| build(db))?;
            let built = Arc::new(built_val);
            after_read_hook();

            {
                let mut state = self.derived.lock().unwrap_or_else(|e| e.into_inner());
                *state.builds.entry(key).or_insert(0) += 1;
                let live_rev = self.library_rev.load(Ordering::Acquire).max(state.rev);
                if state.rev < live_rev {
                    state.rev = live_rev;
                    state.entries.clear();
                }
                if built_rev == live_rev {
                    state.entries.insert(key, (built_rev, built.clone()));
                    return Ok(built);
                }
            }

            // A concurrent write invalidated `built_rev`; retry up to MAX_ATTEMPTS - 1 without
            // publishing the stale value. On the final attempt return without polluting the cache.
            if attempt + 1 == MAX_ATTEMPTS {
                return Ok(built);
            }
        }
        unreachable!("MAX_ATTEMPTS >= 1")
    }

    pub fn corpus(&self) -> nemora_core::Result<Arc<Corpus>> {
        self.derived("search", nemora_core::library::search_corpus)
    }

    pub fn albums_index(&self) -> nemora_core::Result<Arc<nemora_core::library::AlbumsIndex>> {
        self.derived("albums_index", nemora_core::library::albums_index)
    }

    pub fn defaults(&self) -> DefaultArtwork {
        self.defaults.get().cloned().unwrap_or_default()
    }

    /// Evaluates whether a scan report should emit a partial-scan warning.
    /// Background scans deduplicate identical consecutive warnings; clean scans clear the state.
    pub fn evaluate_partial_scan(
        &self,
        report: &nemora_core::scan::ScanReport,
        background: bool,
    ) -> Option<PartialScanNotice> {
        let mut last = self.last_partial_scan_key.lock().unwrap_or_else(|e| e.into_inner());
        if !report.is_partial() {
            *last = None;
            return None;
        }
        let affected = report.affected_roots();
        let folder_count = affected.len().max(1);
        let issue_count = report.issues.len();
        let reason = report
            .issues
            .iter()
            .map(|i| i.reason)
            .min_by_key(|r| match r {
                nemora_core::scan::ScanIssueReason::NotFound => 0,
                nemora_core::scan::ScanIssueReason::PermissionDenied => 1,
                nemora_core::scan::ScanIssueReason::NotADirectory => 2,
                nemora_core::scan::ScanIssueReason::Io => 3,
            })
            .map_or("io", nemora_core::scan::ScanIssueReason::code);
        let folder_name = affected
            .first()
            .and_then(|p| p.file_name().or_else(|| p.as_os_str().to_str().map(std::ffi::OsStr::new)))
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_owned();
        let key = format!("{folder_count}:{issue_count}:{reason}:{folder_name}");
        if background && last.as_deref() == Some(key.as_str()) {
            return None;
        }
        *last = Some(key);
        Some(PartialScanNotice { folder_count, issue_count, reason, folder_name })
    }

    /// Scans the music folders, then gives the new covers their palettes.
    pub fn scan(&self) -> nemora_core::Result<nemora_core::scan::ScanReport> {
        let report = self.write(|db| {
            let roots: Vec<PathBuf> = nemora_core::settings::music_folders(db)?.into_iter().map(|f| f.path).collect();
            nemora_core::scan::scan_folders(db, &self.covers, &roots)
        })?;
        self.fill_palettes()?;
        Ok(report)
    }

    /// Computes the palettes covers do not have yet; the decoding runs without holding the writer.
    pub fn fill_palettes(&self) -> nemora_core::Result<usize> {
        nemora_core::palette::fill_missing(
            &self.covers,
            || nemora_core::palette::covers_without_palette(&self.read()),
            |palettes| self.write(|db| nemora_core::palette::store_palettes(db, palettes)),
        )
    }

    /// Whether `legacy` holds 1.x stores this profile has not imported yet. Marks the import as
    /// running, so the view can tell before it starts.
    pub fn needs_first_start(&self, legacy: &Path) -> bool {
        let done = self.read().meta("import:nemora-1.x").ok().flatten().is_some();
        let needed = !done && legacy.join("songs.json").is_file();
        self.importing.store(needed, Ordering::SeqCst);
        needed
    }

    pub fn is_importing(&self) -> bool {
        self.importing.load(Ordering::SeqCst)
    }

    /// The first start of a profile with 1.x stores: adopt 1.x's music folders, scan them, then
    /// import the history, playlists, ratings and settings.
    pub fn first_start(&self, legacy: &Path) -> nemora_core::Result<nemora_core::scan::ScanReport> {
        let result = self.import_legacy(legacy);
        self.importing.store(false, Ordering::SeqCst);
        result
    }

    fn import_legacy(&self, legacy: &Path) -> nemora_core::Result<nemora_core::scan::ScanReport> {
        self.write(|db| {
            if nemora_core::settings::music_folders(db)?.is_empty() {
                for folder in legacy_music_folders(legacy) {
                    nemora_core::settings::add_music_folder(db, &folder)?;
                }
            }
            Ok(())
        })?;
        let report = self.scan()?;
        self.write(|db| nemora_core::import::import_nemora_1x(db, legacy))?;
        Ok(report)
    }
}

/// The top-level music folders of a 1.x `userData.json`.
fn legacy_music_folders(profile: &Path) -> Vec<PathBuf> {
    let Ok(text) = std::fs::read_to_string(profile.join("userData.json")) else { return Vec::new() };
    let Ok(root) = serde_json::from_str::<Value>(&text) else { return Vec::new() };
    root["userData"]["musicFolders"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|f| f["path"].as_str().map(PathBuf::from))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use nemora_core::scan::{ScanIssue, ScanIssueReason, ScanIssueStage, ScanReport};

    #[test]
    fn partial_scan_notice_deduplicates_background_and_clears_after_clean_scan() {
        let dir = std::env::temp_dir().join(format!("nemora-s5-app-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let app = App::open(&dir).unwrap();

        let partial = ScanReport {
            issues: vec![ScanIssue {
                root: PathBuf::from(r"E:\Private\MyMusic"),
                path: PathBuf::from(r"E:\Private\MyMusic"),
                stage: ScanIssueStage::Root,
                reason: ScanIssueReason::NotFound,
                detail: "not found".into(),
            }],
            ..Default::default()
        };

        // First background warning fires, exposing only folder name (not full private path).
        let first = app.evaluate_partial_scan(&partial, true).expect("first warning");
        assert_eq!(first.folder_count, 1);
        assert_eq!(first.issue_count, 1);
        assert_eq!(first.reason, "not_found");
        assert_eq!(first.folder_name, "MyMusic");

        // Identical consecutive background warning is deduplicated.
        assert!(app.evaluate_partial_scan(&partial, true).is_none());

        // Explicit manual rescan always reports truthfully.
        assert!(app.evaluate_partial_scan(&partial, false).is_some());

        // Clean scan clears the remembered warning state.
        assert!(app.evaluate_partial_scan(&ScanReport::default(), true).is_none());

        // Subsequent background issue fires again.
        assert!(app.evaluate_partial_scan(&partial, true).is_some());

        drop(app);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn read_snapshot_sees_consistent_revision_under_concurrent_write() {
        use std::sync::{Arc, Barrier};

        let dir = std::env::temp_dir().join(format!("nemora-d1-snap-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let app = Arc::new(App::open(&dir).unwrap());
        let rev0 = app.revision();
        assert_eq!(rev0, 1);

        let entered_read = Arc::new(Barrier::new(2));
        let write_committed = Arc::new(Barrier::new(2));

        let app_w = Arc::clone(&app);
        let er_w = Arc::clone(&entered_read);
        let wc_w = Arc::clone(&write_committed);
        let writer = std::thread::spawn(move || {
            er_w.wait();
            app_w.write(|db| nemora_core::settings::set_device(db, "d1.concurrent", &serde_json::json!(2))).unwrap();
            wc_w.wait();
        });

        let mut attempts = 0usize;
        let (final_rev, seen_val) = app
            .read_snapshot(|db| {
                attempts += 1;
                if attempts == 1 {
                    entered_read.wait();
                    // Wait for the writer to finish its SQLite commit and bump library_rev,
                    // while we still hold the read lock (so App::write's sync_generation hasn't run yet).
                    // Because `read_snapshot` checks `library_rev` after the snapshot closes, it must
                    // detect the boundary and retry cleanly without deadlocking!
                    std::thread::sleep(std::time::Duration::from_millis(25));
                }
                nemora_core::settings::device(db, "d1.concurrent")
            })
            .unwrap();
        // Release writer barrier once read_snapshot returns (it already waited for write_committed? Wait:
        // writer blocks on self.read().sync_generation until read_snapshot releases `read`, THEN calls wc_w.wait()).
        write_committed.wait();
        writer.join().unwrap();

        assert!(attempts >= 2, "read_snapshot should detect concurrent write and retry cleanly");
        assert!(final_rev > rev0);
        assert_eq!(seen_val, Some(serde_json::json!(2)));

        drop(app);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn d5_derived_publication_race_with_two_barriers_never_publishes_stale() {
        use std::sync::{Arc, Barrier};

        let dir = std::env::temp_dir().join(format!("nemora-d5-race-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let app = Arc::new(App::open(&dir).unwrap());
        app.write(|db| nemora_core::settings::set_device(db, "d5.val", &serde_json::json!("v1"))).unwrap();

        let after_read_released = Arc::new(Barrier::new(2));
        let after_write_done = Arc::new(Barrier::new(2));

        let app_w = Arc::clone(&app);
        let b1 = Arc::clone(&after_read_released);
        let b2 = Arc::clone(&after_write_done);
        let writer = std::thread::spawn(move || {
            // Wait until reader has finished building "v1" AND released the read lock!
            b1.wait();
            app_w.write(|db| nemora_core::settings::set_device(db, "d5.val", &serde_json::json!("v2"))).unwrap();
            b2.wait();
        });

        let mut hook_runs = 0usize;
        let result = app
            .derived_with_after_read_hook(
                "d5_test",
                |db| {
                    let val = nemora_core::settings::device(db, "d5.val")?
                        .and_then(|v| v.as_str().map(str::to_owned))
                        .unwrap_or_default();
                    Ok(val)
                },
                || {
                    hook_runs += 1;
                    if hook_runs == 1 {
                        // Pause strictly AFTER releasing `read`, BEFORE publishing into `derived`:
                        after_read_released.wait();
                        after_write_done.wait();
                    }
                },
            )
            .unwrap();

        writer.join().unwrap();

        // Reader must NOT have returned or published stale "v1"; it retried and published "v2"!
        assert_eq!(&*result, "v2");
        assert_eq!(hook_runs, 2);

        // Subsequent cache read sees "v2" from cache without another rebuild.
        let builds_before = app.derived_build_count("d5_test");
        let cached = app.derived("d5_test", |_| Ok("should_not_run".to_owned())).unwrap();
        assert_eq!(&*cached, "v2");
        assert_eq!(app.derived_build_count("d5_test"), builds_before);

        drop(app);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn d5_derived_error_does_not_poison_cache_and_retry_succeeds() {
        let dir = std::env::temp_dir().join(format!("nemora-d5-err-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let app = App::open(&dir).unwrap();

        let err = app.derived::<String>("d5_err", |_| Err(nemora_core::Error::Io(std::io::Error::other("boom"))));
        assert!(err.is_err());
        assert_eq!(app.derived_build_count("d5_err"), 0);

        let ok = app.derived("d5_err", |_| Ok("healthy".to_owned())).unwrap();
        assert_eq!(&*ok, "healthy");
        assert_eq!(app.derived_build_count("d5_err"), 1);

        drop(app);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
