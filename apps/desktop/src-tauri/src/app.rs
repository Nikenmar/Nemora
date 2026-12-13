//! The profile the app runs on: the database, the cover store, and first-start import of 1.x.

use std::any::Any;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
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
#[cfg_attr(test, derive(specta::Type))]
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
    /// Things derived from the whole library (the search corpus, the Song Guessr index), built on
    /// first use after a write and dropped by the next one.
    derived: Mutex<HashMap<&'static str, Arc<dyn Any + Send + Sync>>>,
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
        Ok(Self {
            profile: profile.to_owned(),
            covers: CoverStore::new(profile.join("covers")),
            read: Mutex::new(read),
            write: Mutex::new(write),
            defaults: OnceLock::new(),
            importing: AtomicBool::new(false),
            derived: Mutex::new(HashMap::new()),
            last_partial_scan_key: Mutex::new(None),
        })
    }

    pub fn read(&self) -> MutexGuard<'_, Db> {
        self.read.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Runs a write, then lets the reader see it.
    pub fn write<T>(&self, f: impl FnOnce(&mut Db) -> nemora_core::Result<T>) -> nemora_core::Result<T> {
        let result = {
            let mut db = self.write.lock().unwrap_or_else(|e| e.into_inner());
            f(&mut db)
        };
        self.read().touch();
        self.derived.lock().unwrap_or_else(|e| e.into_inner()).clear();
        result
    }

    /// Writes cache rows that neither the lists nor the derived values read (PLAN/15 C2's features):
    /// no generation bump, nothing dropped, so a background job does not keep emptying caches.
    pub fn write_quiet<T>(&self, f: impl FnOnce(&mut Db) -> nemora_core::Result<T>) -> nemora_core::Result<T> {
        let mut db = self.write.lock().unwrap_or_else(|e| e.into_inner());
        f(&mut db)
    }

    /// `build`'s result, kept until the next write.
    pub fn derived<T: Any + Send + Sync>(
        &self,
        key: &'static str,
        build: impl FnOnce(&Db) -> nemora_core::Result<T>,
    ) -> nemora_core::Result<Arc<T>> {
        if let Some(found) = self.derived.lock().unwrap_or_else(|e| e.into_inner()).get(key).cloned()
            && let Ok(found) = found.downcast::<T>()
        {
            return Ok(found);
        }
        let built = Arc::new(build(&self.read())?);
        self.derived.lock().unwrap_or_else(|e| e.into_inner()).insert(key, built.clone());
        Ok(built)
    }

    pub fn corpus(&self) -> nemora_core::Result<Arc<Corpus>> {
        self.derived("search", nemora_core::library::search_corpus)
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
}
