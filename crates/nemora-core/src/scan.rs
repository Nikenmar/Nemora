//! The library scan: music folders on disk -> tracks, variants and locations.
//!
//! Incremental by construction: a file whose size and modification time match its location row is
//! not opened again. New and changed files are identified, read and given cover thumbnails in
//! parallel; the database is then updated in one transaction.
//!
//! Filesystem observation is separated from the missing-location decision: an unreadable root,
//! partially failed directory listing, or failed metadata read protects previously known locations
//! under that scope instead of marking them missing, while confirmed deletions under fully-read
//! directories are still marked missing.

use std::collections::{HashMap, HashSet};
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use rayon::prelude::*;
use rusqlite::{OptionalExtension, Transaction, params};

use crate::covers::{CoverStore, PictureSize, cover_hash};
use crate::db::{Db, now_ms};
use crate::error::Result;
use crate::identity::{Identity, identify_path};
use crate::search::fold::normalize;
use crate::settings;
use crate::tags::{TrackTags, read_tags};

/// The extensions 1.1.9 accepted.
pub const SUPPORTED_EXTENSIONS: &[&str] = &["mp3", "wav", "ogg", "aac", "m4r", "m4a", "opus", "flac"];

/// Where during the filesystem walk an access or I/O problem occurred.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScanIssueStage {
    Root,
    ReadDir,
    Entry,
    FileType,
    Metadata,
    ModifiedTime,
}

/// Coarse classification of a traversal error so callers do not need raw OS error strings.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScanIssueReason {
    NotFound,
    PermissionDenied,
    NotADirectory,
    Io,
}

impl ScanIssueReason {
    pub fn from_io_error(error: &std::io::Error) -> Self {
        match error.kind() {
            ErrorKind::NotFound => Self::NotFound,
            ErrorKind::PermissionDenied => Self::PermissionDenied,
            ErrorKind::NotADirectory => Self::NotADirectory,
            _ => Self::Io,
        }
    }

    pub fn code(self) -> &'static str {
        match self {
            Self::NotFound => "not_found",
            Self::PermissionDenied => "permission_denied",
            Self::NotADirectory => "not_a_directory",
            Self::Io => "io",
        }
    }
}

/// A filesystem traversal issue encountered while scanning a music folder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScanIssue {
    pub root: PathBuf,
    pub path: PathBuf,
    pub stage: ScanIssueStage,
    pub reason: ScanIssueReason,
    pub detail: String,
}

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct ScanReport {
    pub files: usize,
    pub unchanged: usize,
    pub added: usize,
    pub updated: usize,
    /// Files that were missing and are back unchanged.
    pub restored: usize,
    /// Locations whose file is gone since the last scan.
    pub missing: usize,
    pub covers_written: usize,
    /// Imported history re-attached to songs whose files appeared.
    pub reattached: usize,
    pub failed: Vec<(String, String)>,
    /// Traversal and filesystem access issues that prevented proving parts of a root absent.
    pub issues: Vec<ScanIssue>,
}

impl ScanReport {
    /// True when at least one root or directory could not be read completely.
    pub fn is_partial(&self) -> bool {
        !self.issues.is_empty()
    }

    /// Unique root folders that reported traversal issues, preserving first-seen order.
    pub fn affected_roots(&self) -> Vec<&Path> {
        let mut seen = HashSet::new();
        let mut out = Vec::new();
        for issue in &self.issues {
            if seen.insert(path_key(&issue.root)) {
                out.push(issue.root.as_path());
            }
        }
        out
    }
}

/// Normalized comparison key for paths without calling `canonicalize` (which requires the path to exist).
/// Preserves component boundaries (`Music` != `Music2`), drive prefixes, and UNC roots.
pub(crate) fn path_key(path: &Path) -> PathBuf {
    let normalized: PathBuf = path.components().collect();
    #[cfg(windows)]
    {
        PathBuf::from(normalized.to_string_lossy().to_lowercase())
    }
    #[cfg(not(windows))]
    {
        normalized
    }
}

/// Compact observation collected during the filesystem walk, separated from database decisions.
#[derive(Debug, Default, Clone)]
pub struct WalkObservation {
    /// Normalized keys of every root requested for this scan.
    pub scanned_roots: Vec<PathBuf>,
    /// Normalized keys of every usable audio file seen during the walk.
    pub found_files: HashSet<PathBuf>,
    /// Normalized keys of specific visible files whose metadata/mtime could not be read.
    pub protected_files: HashSet<PathBuf>,
    /// Normalized keys of roots, directories, or unknown-type entries whose subtree could not be proven empty.
    pub incomplete_dirs: HashSet<PathBuf>,
    /// Normalized keys of directories whose `read_dir` completed without entry errors.
    pub verified_dirs: HashSet<PathBuf>,
    /// Normalized keys of user-excluded subfolders (`settings::left_out_folders`).
    pub left_out_dirs: HashSet<PathBuf>,
    /// Structured traversal issues captured during the walk.
    pub issues: Vec<ScanIssue>,
}

/// Classification of a previously known location relative to a [`WalkObservation`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KnownPathDecision {
    /// The location is not under any root scanned in this run.
    OutsideScannedRoots,
    /// The file was seen in this run.
    Present,
    /// Absence could not be proven due to a root, directory, entry, or metadata error.
    Protected,
    /// The path falls under an explicitly excluded subfolder (`left_out_folders`).
    Excluded,
    /// Every covering root chain up to the path was verified without errors and the path is gone.
    ConfirmedMissing,
}

/// Pure classifier deciding what to do with a previously known location path given a walk observation.
///
/// Key guarantees:
/// - Presence beats absence across overlapping roots.
/// - Any unreadable/partial ancestor (including the root itself) protects the subtree.
/// - Conflicting observations across overlapping roots protect the path until the next clean scan.
/// - Component-based prefix checks distinguish `Music` from `Music2`, drives, and UNC shares.
/// - Explicit `left_out` subfolders remain excluded unless separately added as a deeper scanned root.
pub fn classify_known_path(obs: &WalkObservation, known_path: &Path) -> KnownPathDecision {
    let key = path_key(known_path);

    // Presence always wins across overlapping roots.
    if obs.found_files.contains(&key) {
        return KnownPathDecision::Present;
    }

    // Find every scanned root covering this path (by components, never raw string prefixes).
    let mut covering_roots: Vec<&Path> =
        obs.scanned_roots.iter().map(PathBuf::as_path).filter(|root| key.starts_with(root)).collect();
    if covering_roots.is_empty() {
        return KnownPathDecision::OutsideScannedRoots;
    }

    // Visible file whose metadata/mtime failed: preserve last known good row.
    if obs.protected_files.contains(&key) {
        return KnownPathDecision::Protected;
    }

    // Check every ancestor from the path itself up to each covering root. If any ancestor on
    // any covering root's path is incomplete (unreadable root, partial read_dir, failed file_type,
    // or unreadable subdirectory), absence is unproven -> protect.
    // Note: `Path::ancestors()` yields borrowed `&Path` slices without allocating per level.
    let mut deepest_root: Option<&Path> = None;
    let mut deepest_len = 0usize;
    let mut any_verified_root = false;

    for root in &covering_roots {
        let root_len = root.components().count();
        if root_len >= deepest_len {
            deepest_len = root_len;
            deepest_root = Some(root);
        }
        if obs.verified_dirs.contains(*root) {
            any_verified_root = true;
        }
        for ancestor in key.ancestors() {
            if obs.incomplete_dirs.contains(ancestor) {
                return KnownPathDecision::Protected;
            }
            if ancestor == *root {
                break;
            }
        }
    }

    // Sort/inspect user-excluded subfolders relative to the deepest covering root.
    // A separately added nested root overrides an outer root's `left_out` entry.
    if let Some(deepest) = deepest_root {
        for ancestor in key.ancestors() {
            if ancestor == deepest {
                break;
            }
            if obs.left_out_dirs.contains(ancestor) && ancestor.starts_with(deepest) {
                return KnownPathDecision::Excluded;
            }
        }
    }

    // If no covering root was actually verified (defensive against empty observations), protect.
    if !any_verified_root {
        return KnownPathDecision::Protected;
    }

    let _ = &mut covering_roots;
    KnownPathDecision::ConfirmedMissing
}

/// Abstracted filesystem entry returned by [`ScanFs`], allowing deterministic error injection in tests.
pub enum FsEntryKind {
    File,
    Dir,
    Other,
}

pub struct FsFileMeta {
    pub size: u64,
    pub modified: std::io::Result<SystemTime>,
}

pub struct FsDirEntry {
    pub path: PathBuf,
    pub file_type: std::io::Result<FsEntryKind>,
    pub metadata: Option<std::io::Result<FsFileMeta>>,
}

/// Filesystem adapter for the scanner walk; production uses [`StdScanFs`].
pub trait ScanFs {
    fn read_dir(&self, dir: &Path) -> std::io::Result<Vec<std::io::Result<FsDirEntry>>>;
    fn metadata(&self, path: &Path) -> std::io::Result<FsFileMeta>;
}

/// Standard filesystem implementation backed by `std::fs`.
pub struct StdScanFs;

impl ScanFs for StdScanFs {
    fn read_dir(&self, dir: &Path) -> std::io::Result<Vec<std::io::Result<FsDirEntry>>> {
        let iter = std::fs::read_dir(dir)?;
        let mut out = Vec::new();
        for entry in iter {
            match entry {
                Ok(entry) => {
                    let path = entry.path();
                    let file_type = entry.file_type().map(|ft| {
                        if ft.is_dir() {
                            FsEntryKind::Dir
                        } else if ft.is_file() {
                            FsEntryKind::File
                        } else {
                            FsEntryKind::Other
                        }
                    });
                    let metadata = match &file_type {
                        Ok(FsEntryKind::File) if is_supported(&path) => {
                            Some(entry.metadata().map(|m| FsFileMeta { size: m.len(), modified: m.modified() }))
                        }
                        _ => None,
                    };
                    out.push(Ok(FsDirEntry { path, file_type, metadata }));
                }
                Err(err) => out.push(Err(err)),
            }
        }
        Ok(out)
    }

    fn metadata(&self, path: &Path) -> std::io::Result<FsFileMeta> {
        let meta = std::fs::metadata(path)?;
        Ok(FsFileMeta { size: meta.len(), modified: meta.modified() })
    }
}

struct FoundFile {
    uri: String,
    path: PathBuf,
    size: i64,
    mtime: i64,
    folder_id: i64,
}

struct Processed {
    file: FoundFile,
    identity: Identity,
    tags: TrackTags,
    cover: Option<NewCover>,
    /// Switch version's sound in the file's own field (`song_sound`), if it has one.
    sound: Option<String>,
}

struct NewCover {
    hash: String,
    mime: Option<String>,
    /// Present when this scan wrote the thumbnails (the picture was new to the store).
    size: Option<PictureSize>,
}

/// Pictures shared by many tracks (an album cover) are processed in parallel: the first thread to
/// claim a hash writes its thumbnails, the others only reference it.
#[derive(Default)]
struct CoverClaims {
    claimed: Mutex<HashSet<String>>,
    /// Claimed pictures that did not decode: nobody may reference them.
    failed: Mutex<HashSet<String>>,
}

struct KnownLocation {
    size: i64,
    mtime: i64,
    missing: bool,
}

/// Scans `roots` (music folders) and brings the database in line with them.
pub fn scan_folders(db: &mut Db, covers: &CoverStore, roots: &[PathBuf]) -> Result<ScanReport> {
    scan_folders_with_progress(db, covers, roots, &|_, _| {})
}

/// [`scan_folders`], telling `progress` how many of the files to read are read (done, total) as it
/// goes; called from the reading threads. Subfolders left out ([`settings::left_out_folders`]) are
/// not walked, so their files leave the library as if deleted.
pub fn scan_folders_with_progress(
    db: &mut Db,
    covers: &CoverStore,
    roots: &[PathBuf],
    progress: &(dyn Fn(usize, usize) + Sync),
) -> Result<ScanReport> {
    scan_folders_with_fs(db, covers, roots, &StdScanFs, progress)
}

/// [`scan_folders_with_progress`] using a custom [`ScanFs`] adapter (for deterministic traversal tests).
pub fn scan_folders_with_fs<F: ScanFs>(
    db: &mut Db,
    covers: &CoverStore,
    roots: &[PathBuf],
    fs: &F,
    progress: &(dyn Fn(usize, usize) + Sync),
) -> Result<ScanReport> {
    let mut report = ScanReport::default();
    let now = now_ms();
    // One spelling per folder: `E:/Music` and `E:\Music` must give the same location uris, or a
    // rescan with the other spelling would see every file as new and every old row as missing.
    let roots: Vec<PathBuf> = roots.iter().map(|r| r.components().collect()).collect();
    let roots = roots.as_slice();

    let left_out_raw = settings::left_out_folders(db)?;
    let mut obs = WalkObservation {
        scanned_roots: roots.iter().map(|r| path_key(r)).collect(),
        left_out_dirs: left_out_raw.iter().map(|p| path_key(p)).collect(),
        ..Default::default()
    };

    let mut found = Vec::new();
    for root in roots {
        let folder_id = ensure_folder(db, root)?;
        walk_with_fs(fs, root, root, folder_id, &mut obs, &mut found, true);
    }
    report.files = found.len();
    report.issues = obs.issues.clone();

    let known = known_locations(db)?;
    let mut to_process = Vec::new();
    let mut to_restore = Vec::new();
    for file in found {
        match known.get(&file.uri) {
            Some(k) if k.size == file.size && k.mtime == file.mtime => {
                if k.missing {
                    to_restore.push(file.uri);
                } else {
                    report.unchanged += 1;
                }
            }
            Some(_) => to_process.push((file, true)),
            None => to_process.push((file, false)),
        }
    }

    let claims = CoverClaims::default();
    let total = to_process.len();
    let done = AtomicUsize::new(0);
    progress(0, total);
    let results: Vec<_> = crate::workers::run(total, || {
        to_process
            .into_par_iter()
            .map(|(file, existed)| {
                let result = (process(file, covers, &claims), existed);
                progress(done.fetch_add(1, Ordering::Relaxed) + 1, total);
                result
            })
            .collect()
    });
    let failed_covers = claims.failed.into_inner().unwrap_or_default();

    let tx = db.conn_mut().transaction()?;
    for (result, existed) in results {
        match result {
            Ok(mut processed) => {
                if processed.cover.as_ref().is_some_and(|c| failed_covers.contains(&c.hash)) {
                    processed.cover = None;
                }
                if processed.cover.as_ref().is_some_and(|c| c.size.is_some()) {
                    report.covers_written += 1;
                }
                write_processed(&tx, &processed, now)?;
                if existed { report.updated += 1 } else { report.added += 1 }
            }
            Err((uri, reason)) => report.failed.push((uri, reason)),
        }
    }
    for uri in &to_restore {
        tx.execute("UPDATE locations SET missing_since = NULL, scanned_at = ?2 WHERE uri = ?1", params![uri, now])?;
    }
    report.restored = to_restore.len();
    report.missing = mark_missing(&tx, &obs, now)?;
    drop_superseded_variants(&tx)?;
    let changed = report.added + report.updated + report.restored + report.missing > 0;
    if changed {
        tx.execute(
            "UPDATE track_variants SET present = EXISTS (SELECT 1 FROM locations l
               WHERE l.variant_id = track_variants.variant_id AND l.missing_since IS NULL)",
            [],
        )?;
    }
    tx.commit()?;
    if changed {
        db.touch();
    }
    if report.added + report.updated + report.restored > 0 {
        report.reattached = crate::import::reattach_pending(db)?;
    }
    Ok(report)
}

/// Makes the next scan read `uri` again even if its size and time are unchanged: "Re-parse song".
pub fn invalidate(db: &Db, uri: &str) -> Result<()> {
    db.conn().execute("UPDATE locations SET size = -1 WHERE uri = ?1", [uri])?;
    Ok(())
}

fn ensure_folder(db: &Db, root: &Path) -> Result<i64> {
    let uri = root.to_string_lossy();
    db.conn().execute("INSERT INTO folders (uri) VALUES (?1) ON CONFLICT(uri) DO NOTHING", [uri.as_ref()])?;
    Ok(db.conn().query_row("SELECT folder_id FROM folders WHERE uri = ?1", [uri.as_ref()], |r| r.get(0))?)
}

/// Walks a directory through [`ScanFs`], recording every traversal error in [`WalkObservation`]
/// rather than silently dropping unreadable roots, entries, types, metadata, or timestamps.
pub fn walk_with_fs_observation<F: ScanFs>(fs: &F, roots: &[PathBuf], left_out: &[PathBuf]) -> WalkObservation {
    let normalized_roots: Vec<PathBuf> = roots.iter().map(|r| r.components().collect()).collect();
    let mut obs = WalkObservation {
        scanned_roots: normalized_roots.iter().map(|r| path_key(r)).collect(),
        left_out_dirs: left_out.iter().map(|p| path_key(p)).collect(),
        ..Default::default()
    };
    let mut found = Vec::new();
    for root in &normalized_roots {
        walk_with_fs(fs, root, root, 0, &mut obs, &mut found, true);
    }
    obs
}

fn walk_with_fs<F: ScanFs>(
    fs: &F,
    root: &Path,
    dir: &Path,
    folder_id: i64,
    obs: &mut WalkObservation,
    out: &mut Vec<FoundFile>,
    is_root: bool,
) {
    let dir_key = path_key(dir);
    let entries = match fs.read_dir(dir) {
        Ok(entries) => entries,
        Err(err) => {
            obs.incomplete_dirs.insert(dir_key);
            obs.issues.push(ScanIssue {
                root: root.to_path_buf(),
                path: dir.to_path_buf(),
                stage: if is_root { ScanIssueStage::Root } else { ScanIssueStage::ReadDir },
                reason: ScanIssueReason::from_io_error(&err),
                detail: err.to_string(),
            });
            return;
        }
    };

    let mut had_entry_error = false;
    for entry in entries {
        let entry = match entry {
            Ok(entry) => entry,
            Err(err) => {
                had_entry_error = true;
                obs.incomplete_dirs.insert(dir_key.clone());
                obs.issues.push(ScanIssue {
                    root: root.to_path_buf(),
                    path: dir.to_path_buf(),
                    stage: ScanIssueStage::Entry,
                    reason: ScanIssueReason::from_io_error(&err),
                    detail: err.to_string(),
                });
                continue;
            }
        };

        let path: PathBuf = entry.path.components().collect();
        let entry_key = path_key(&path);
        let file_type = match entry.file_type {
            Ok(ft) => ft,
            Err(err) => {
                // We do not know whether this entry was a file or a directory -> protect both itself and any subtree.
                obs.incomplete_dirs.insert(entry_key);
                obs.issues.push(ScanIssue {
                    root: root.to_path_buf(),
                    path,
                    stage: ScanIssueStage::FileType,
                    reason: ScanIssueReason::from_io_error(&err),
                    detail: err.to_string(),
                });
                continue;
            }
        };

        match file_type {
            FsEntryKind::Dir => {
                // Skip explicitly left-out subfolders unless they are separately scanned as their own root.
                if !obs.left_out_dirs.contains(&entry_key) {
                    walk_with_fs(fs, root, &path, folder_id, obs, out, false);
                }
            }
            FsEntryKind::File => {
                if !is_supported(&path) {
                    continue;
                }
                let meta_res = match entry.metadata {
                    Some(res) => res,
                    None => fs.metadata(&path),
                };
                let meta = match meta_res {
                    Ok(m) => m,
                    Err(err) => {
                        obs.protected_files.insert(entry_key);
                        obs.issues.push(ScanIssue {
                            root: root.to_path_buf(),
                            path,
                            stage: ScanIssueStage::Metadata,
                            reason: ScanIssueReason::from_io_error(&err),
                            detail: err.to_string(),
                        });
                        continue;
                    }
                };
                let modified = match meta.modified {
                    Ok(t) => t,
                    Err(err) => {
                        obs.protected_files.insert(entry_key);
                        obs.issues.push(ScanIssue {
                            root: root.to_path_buf(),
                            path,
                            stage: ScanIssueStage::ModifiedTime,
                            reason: ScanIssueReason::from_io_error(&err),
                            detail: err.to_string(),
                        });
                        continue;
                    }
                };
                let mtime = modified.duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64);
                // Deduplicate across overlapping roots while preserving first-seen folder binding.
                if obs.found_files.insert(entry_key) {
                    out.push(FoundFile {
                        uri: path.to_string_lossy().into_owned(),
                        path,
                        size: meta.size as i64,
                        mtime,
                        folder_id,
                    });
                }
            }
            FsEntryKind::Other => {
                // Preserve existing symlink/special-file policy: ignore.
            }
        }
    }

    if !had_entry_error {
        obs.verified_dirs.insert(dir_key);
    }
}

pub(crate) fn is_supported(path: &Path) -> bool {
    if path.file_name().is_some_and(|name| name.as_encoded_bytes().starts_with(crate::safe_file::SUFFIX.as_bytes())) {
        // A song on its way ([`crate::sync::music::PlainFolder::hidden`]).
        return false;
    }
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| SUPPORTED_EXTENSIONS.iter().any(|s| s.eq_ignore_ascii_case(e)))
}

fn known_locations(db: &Db) -> Result<HashMap<String, KnownLocation>> {
    let mut stmt = db.conn().prepare("SELECT uri, size, mtime, missing_since IS NOT NULL FROM locations")?;
    let rows = stmt.query_map([], |r| {
        Ok((r.get::<_, String>(0)?, KnownLocation { size: r.get(1)?, mtime: r.get(2)?, missing: r.get(3)? }))
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

fn process(
    file: FoundFile,
    covers: &CoverStore,
    claims: &CoverClaims,
) -> std::result::Result<Processed, (String, String)> {
    let fail = |e: &dyn std::fmt::Display| (file.uri.clone(), e.to_string());
    let identity = identify_path(&file.path).map_err(|e| fail(&e))?;
    let mut tags = read_tags(&file.path).map_err(|e| fail(&e))?;
    let cover = tags.cover.take().and_then(|picture| {
        let hash = cover_hash(&picture.data);
        let first = claims.claimed.lock().unwrap().insert(hash.clone());
        let size = if first && !covers.has_thumbnails(&hash) {
            match covers.write_thumbnails(&hash, &picture.data) {
                Ok(size) => Some(size),
                // A picture that does not decode is not worth losing the song over.
                Err(_) => {
                    claims.failed.lock().unwrap().insert(hash);
                    return None;
                }
            }
        } else {
            None
        };
        Some(NewCover { hash, mime: picture.mime, size })
    });
    // A field that cannot be read costs nothing but the sound: the song is scanned all the same.
    let sound = crate::song_sound::read_field(&file.path)
        .ok()
        .flatten()
        .filter(|text| crate::song_sound::decode(text).is_some());
    Ok(Processed { file, identity, tags, cover, sound })
}

fn write_processed(tx: &Transaction<'_>, p: &Processed, now: i64) -> Result<()> {
    let song_id = p.identity.song_id.to_string();
    tx.execute(
        "INSERT INTO tracks (song_id, codec, sample_rate, bit_depth, channels, duration_ms, bitrate, first_seen_at, last_seen_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?8)
         ON CONFLICT(song_id) DO UPDATE SET last_seen_at = excluded.last_seen_at",
        params![
            song_id,
            p.identity.codec,
            p.tags.sample_rate.unwrap_or(p.identity.sample_rate),
            p.tags.bit_depth,
            p.tags.channels.unwrap_or(p.identity.channels),
            p.tags.duration_ms as i64,
            p.tags.bitrate_kbps.map(|k| i64::from(k) * 1000),
            now,
        ],
    )?;

    if let Some(cover) = &p.cover {
        tx.execute(
            "INSERT INTO covers (cover_hash, width, height, mime, origin, created_at)
             VALUES (?1, ?2, ?3, ?4, 'embedded', ?5)
             ON CONFLICT(cover_hash) DO UPDATE SET width = coalesce(covers.width, excluded.width),
               height = coalesce(covers.height, excluded.height), mime = coalesce(covers.mime, excluded.mime)",
            params![cover.hash, cover.size.map(|s| s.width), cover.size.map(|s| s.height), cover.mime, now],
        )?;
    }
    let cover_hash = p.cover.as_ref().map(|c| c.hash.as_str());
    // The file carries the song's sound (another PC or a reinstall set it): the library takes it.
    // A file without the field changes nothing: only Back to original removes one.
    if let Some(text) = &p.sound {
        tx.execute(
            "INSERT INTO settings_device (key, value) VALUES (?1, ?2) ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params![format!("sound.{song_id}"), serde_json::to_string(&serde_json::Value::String(text.clone()))?],
        )?;
    }

    let signature = p.tags.signature();
    let existing: Option<i64> = tx
        .query_row(
            "SELECT variant_id FROM track_variants WHERE song_id = ?1 AND tag_signature = ?2",
            params![song_id, signature],
            |r| r.get(0),
        )
        .optional()?;
    let variant_id = match existing {
        Some(id) => {
            tx.execute(
                "UPDATE track_variants SET last_seen_at = ?2, cover_hash = ?3 WHERE variant_id = ?1",
                params![id, now, cover_hash],
            )?;
            id
        }
        None => insert_variant(tx, &song_id, &signature, &p.tags, cover_hash, now)?,
    };

    tx.execute(
        "INSERT INTO locations (variant_id, uri, folder_id, size, mtime, scanned_at, missing_since)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, NULL)
         ON CONFLICT(uri) DO UPDATE SET variant_id = excluded.variant_id, folder_id = excluded.folder_id,
           size = excluded.size, mtime = excluded.mtime, scanned_at = excluded.scanned_at, missing_since = NULL",
        params![variant_id, p.file.uri, p.file.folder_id, p.file.size, p.file.mtime, now],
    )?;
    Ok(())
}

/// A library row for a song with these tags: from a file just read, or told by another device.
pub(crate) fn insert_variant(
    tx: &rusqlite::Connection,
    song_id: &str,
    signature: &str,
    tags: &TrackTags,
    cover_hash: Option<&str>,
    now: i64,
) -> Result<i64> {
    tx.execute(
        "INSERT INTO track_variants (song_id, tag_signature, title, title_sort, artist_sort, album, album_sort, year,
           track_no, disc_no, cover_hash, last_seen_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
        params![
            song_id,
            signature,
            tags.title,
            normalize(&tags.title),
            normalize(&tags.artists.join(", ")),
            tags.album,
            tags.album.as_deref().map(normalize),
            tags.year,
            tags.track_no,
            tags.disc_no,
            cover_hash,
            now
        ],
    )?;
    let variant_id = tx.last_insert_rowid();
    let mut artist =
        tx.prepare_cached("INSERT INTO variant_artists (variant_id, role, position, name) VALUES (?1, ?2, ?3, ?4)")?;
    for (position, name) in tags.artists.iter().enumerate() {
        artist.execute(params![variant_id, "artist", position as i64, name])?;
    }
    for (position, name) in tags.album_artists.iter().enumerate() {
        artist.execute(params![variant_id, "album_artist", position as i64, name])?;
    }
    let mut genre = tx.prepare_cached("INSERT INTO variant_genres (variant_id, position, name) VALUES (?1, ?2, ?3)")?;
    for (position, name) in tags.genres.iter().enumerate() {
        genre.execute(params![variant_id, position as i64, name])?;
    }
    let mut people = tags.artists.clone();
    people.extend(tags.album_artists.iter().filter(|a| !tags.artists.contains(a)).cloned());
    tx.execute(
        "INSERT INTO search_fts (rowid, title, artists, album) VALUES (?1, ?2, ?3, ?4)",
        params![variant_id, tags.title, people.join(", "), tags.album.as_deref().unwrap_or("")],
    )?;
    Ok(variant_id)
}

/// Marks only locations whose absence is proven (or explicitly excluded) under the walked roots.
fn mark_missing(tx: &Transaction<'_>, obs: &WalkObservation, now: i64) -> Result<usize> {
    let mut stmt = tx.prepare("SELECT location_id, uri FROM locations WHERE missing_since IS NULL")?;
    let rows: Vec<(i64, String)> =
        stmt.query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)))?.collect::<rusqlite::Result<_>>()?;
    let gone: Vec<i64> = rows
        .into_iter()
        .filter(|(_, uri)| {
            matches!(
                classify_known_path(obs, Path::new(uri)),
                KnownPathDecision::ConfirmedMissing | KnownPathDecision::Excluded
            )
        })
        .map(|(id, _)| id)
        .collect();
    for id in &gone {
        tx.execute("UPDATE locations SET missing_since = ?2 WHERE location_id = ?1", params![id, now])?;
    }
    Ok(gone.len())
}

/// A retag moves a file to a new variant and leaves the old one without locations. It is dropped
/// when its song still has another variant; the last variant of a song stays as its last known tags.
fn drop_superseded_variants(tx: &Transaction<'_>) -> Result<()> {
    let orphans: Vec<i64> = tx
        .prepare(
            "SELECT v.variant_id FROM track_variants v
             WHERE NOT EXISTS (SELECT 1 FROM locations l WHERE l.variant_id = v.variant_id)
               AND EXISTS (SELECT 1 FROM track_variants o WHERE o.song_id = v.song_id AND o.variant_id <> v.variant_id
                           AND EXISTS (SELECT 1 FROM locations l2 WHERE l2.variant_id = o.variant_id))",
        )?
        .query_map([], |r| r.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    for id in orphans {
        tx.execute("DELETE FROM search_fts WHERE rowid = ?1", [id])?;
        tx.execute("DELETE FROM track_variants WHERE variant_id = ?1", [id])?;
    }
    Ok(())
}
