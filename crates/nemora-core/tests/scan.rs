mod common;

use std::path::Path;

use nemora_core::covers::CoverStore;
use nemora_core::db::Db;
use nemora_core::scan::{ScanReport, scan_folders};

fn count(db_path: &Path, sql: &str) -> i64 {
    let conn = rusqlite::Connection::open(db_path).unwrap();
    conn.query_row(sql, [], |r| r.get(0)).unwrap()
}

#[test]
fn scan_follows_the_folder_through_edits_copies_and_missing_files() {
    if !common::ffmpeg_available() {
        eprintln!("SKIPPED: ffmpeg is not on PATH");
        return;
    }
    let root = common::temp_dir("scan");
    let music = root.join("music");
    std::fs::create_dir_all(music.join("sub")).unwrap();
    let a = music.join("a.flac");
    let b = music.join("b.flac");
    let c = music.join("c.flac");
    common::flac(&a, 1, 3);
    common::flac(&b, 2, 3);
    common::flac(&c, 3, 3);
    let album_cover = common::png(7);
    common::set_tags(&a, "Shiniest Sky", "Red X, Habazane", Some("Album"), Some(album_cover.clone()));
    common::set_tags(&b, "Second", "Red X", Some("Album"), Some(album_cover));

    let db_path = root.join("nemora.db");
    let mut db = Db::open(&db_path).unwrap();
    let covers = CoverStore::new(root.join("covers"));
    let roots = vec![music.clone()];
    let mut scan = || scan_folders(&mut db, &covers, &roots).unwrap();

    // First scan: three songs, one shared album cover.
    let r = scan();
    assert_eq!((r.files, r.added, r.covers_written), (3, 3, 1), "{r:?}");
    assert!(r.failed.is_empty(), "{r:?}");
    assert_eq!(count(&db_path, "SELECT count(*) FROM tracks"), 3);
    assert_eq!(count(&db_path, "SELECT count(*) FROM covers"), 1);
    assert_eq!(
        count(
            &db_path,
            "SELECT count(*) FROM variant_artists v JOIN track_variants t USING (variant_id) WHERE t.title = 'Shiniest Sky'"
        ),
        2,
        "artists are split on commas"
    );
    assert_eq!(
        count(&db_path, "SELECT count(*) FROM track_variants WHERE title = 'c'"),
        1,
        "untagged title is the file name"
    );
    assert_eq!(count(&db_path, "SELECT count(*) FROM search_fts WHERE search_fts MATCH 'iniest'"), 1);

    // Nothing changed: nothing is opened again.
    assert_eq!(scan(), ScanReport { files: 3, unchanged: 3, ..Default::default() });

    // Retag: same song, new variant; the superseded variant is dropped.
    common::set_tags(&a, "Shiniest Sky (edit)", "Red X, Habazane", Some("Album"), None);
    let r = scan();
    assert_eq!((r.updated, r.unchanged), (1, 2), "{r:?}");
    assert_eq!(count(&db_path, "SELECT count(*) FROM tracks"), 3);
    assert_eq!(count(&db_path, "SELECT count(*) FROM track_variants"), 3);
    assert_eq!(count(&db_path, "SELECT count(*) FROM search_fts WHERE search_fts MATCH 'edit'"), 1);
    assert_eq!(count(&db_path, "SELECT count(*) FROM search_fts WHERE search_fts MATCH 'iniest'"), 1);

    // An identical copy elsewhere: one more location, same song, same row.
    std::fs::copy(&b, music.join("sub").join("b copy.flac")).unwrap();
    let r = scan();
    assert_eq!(r.added, 1, "{r:?}");
    assert_eq!(count(&db_path, "SELECT count(*) FROM tracks"), 3);
    assert_eq!(count(&db_path, "SELECT count(*) FROM track_variants"), 3);
    assert_eq!(count(&db_path, "SELECT count(*) FROM locations"), 4);

    // The same audio with other tags: same song, a second row (shared statistics, separate display).
    let c2 = music.join("sub").join("c retagged.flac");
    std::fs::copy(&c, &c2).unwrap();
    common::set_tags(&c2, "Other tags", "Somebody", None, None);
    scan();
    assert_eq!(count(&db_path, "SELECT count(*) FROM tracks"), 3);
    assert_eq!(count(&db_path, "SELECT count(*) FROM track_variants"), 4);

    // A file disappears, then comes back unchanged.
    let away = root.join("b.flac");
    std::fs::rename(&b, &away).unwrap();
    let r = scan();
    assert_eq!(r.missing, 1, "{r:?}");
    assert_eq!(count(&db_path, "SELECT count(*) FROM locations WHERE missing_since IS NOT NULL"), 1);
    assert_eq!(count(&db_path, "SELECT count(*) FROM tracks"), 3, "a track never dies with its file");
    std::fs::rename(&away, &b).unwrap();
    let r = scan();
    assert_eq!(r.restored, 1, "{r:?}");
    assert_eq!(count(&db_path, "SELECT count(*) FROM locations WHERE missing_since IS NOT NULL"), 0);

    drop(db);
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn an_invalidated_file_is_read_again_although_it_looks_unchanged() {
    if !common::ffmpeg_available() {
        eprintln!("SKIPPED: ffmpeg is not on PATH");
        return;
    }
    let root = common::temp_dir("scan-invalidate");
    let music = root.join("music");
    std::fs::create_dir_all(&music).unwrap();
    let a = music.join("a.flac");
    common::flac(&a, 1, 3);
    let mut db = Db::open(&root.join("nemora.db")).unwrap();
    let covers = CoverStore::new(root.join("covers"));
    let roots = vec![music.clone()];
    scan_folders(&mut db, &covers, &roots).unwrap();
    assert_eq!(scan_folders(&mut db, &covers, &roots).unwrap().unchanged, 1);

    nemora_core::scan::invalidate(&db, &a.to_string_lossy()).unwrap();
    let r = scan_folders(&mut db, &covers, &roots).unwrap();
    assert_eq!((r.updated, r.unchanged), (1, 0), "{r:?}");
}

#[test]
fn a_left_out_subfolder_leaves_the_library_and_comes_back_when_ticked_again() {
    if !common::ffmpeg_available() {
        eprintln!("SKIPPED: ffmpeg is not on PATH");
        return;
    }
    let root = common::temp_dir("scan-left-out");
    let music = root.join("music");
    let telegram = music.join("Telegram");
    std::fs::create_dir_all(telegram.join("Voice")).unwrap();
    common::flac(&music.join("a.flac"), 1, 3);
    common::flac(&telegram.join("b.flac"), 2, 3);
    common::flac(&telegram.join("Voice").join("c.flac"), 3, 3);
    let db_path = root.join("nemora.db");
    let mut db = Db::open(&db_path).unwrap();
    let covers = CoverStore::new(root.join("covers"));
    let roots = vec![music.clone()];
    let present = "SELECT count(*) FROM track_variants WHERE present = 1";

    let seen = std::sync::Mutex::new(Vec::new());
    let r = nemora_core::scan::scan_folders_with_progress(&mut db, &covers, &roots, &|done, total| {
        seen.lock().unwrap().push((done, total))
    })
    .unwrap();
    assert_eq!(r.added, 3);
    let seen = seen.into_inner().unwrap();
    assert_eq!(seen.first(), Some(&(0, 3)));
    assert!(seen.contains(&(3, 3)), "{seen:?}");

    // Leaving Telegram out takes it and everything below it out at the next scan.
    nemora_core::settings::set_left_out_folders(&db, &music, std::slice::from_ref(&telegram)).unwrap();
    assert_eq!(nemora_core::settings::left_out_folders(&db).unwrap(), vec![telegram.clone()]);
    let r = scan_folders(&mut db, &covers, &roots).unwrap();
    assert_eq!((r.files, r.missing), (1, 2), "{r:?}");
    assert_eq!(count(&db_path, present), 1);

    // Ticked again, its files are back as they were.
    nemora_core::settings::set_left_out_folders(&db, &music, &[]).unwrap();
    let r = scan_folders(&mut db, &covers, &roots).unwrap();
    assert_eq!(r.restored, 2, "{r:?}");
    assert_eq!(count(&db_path, present), 3);

    // Removing the music folder forgets what was left out of it.
    nemora_core::settings::set_left_out_folders(&db, &music, std::slice::from_ref(&telegram)).unwrap();
    nemora_core::settings::remove_music_folder(&mut db, &music).unwrap();
    assert!(nemora_core::settings::left_out_folders(&db).unwrap().is_empty());
}

#[test]
fn s5_missing_root_preserves_library_state_and_restores_cleanly() {
    if !common::ffmpeg_available() {
        eprintln!("SKIPPED: ffmpeg is not on PATH");
        return;
    }
    use nemora_core::library::{self, SongScope, SongSort};
    use nemora_core::playlists;
    use nemora_core::scan::{ScanIssueReason, ScanIssueStage};

    let root = common::temp_dir("s5-offline-root");
    let music = root.join("music");
    let offline = root.join("offline");
    let album = music.join("album");
    std::fs::create_dir_all(&album).unwrap();
    let flac = album.join("test.flac");
    common::flac(&flac, 42, 2);
    common::set_tags(&flac, "Offline Safe", "Tester", Some("Album One"), None);

    let mut db = Db::open_in_memory().unwrap();
    let covers = CoverStore::new(root.join("covers"));
    let roots = vec![music.clone()];

    // Scan 1: baseline 1 song + favorite + playlist membership + play history
    let r1 = scan_folders(&mut db, &covers, &roots).unwrap();
    assert_eq!((r1.files, r1.added, r1.missing), (1, 1, 0), "{r1:?}");
    assert!(!r1.is_partial());

    let p1 = library::songs(&db, &SongScope::All, &SongSort::TitleAsc, 0, 20).unwrap();
    assert_eq!(p1.total, 1);
    let song = p1.rows[0].clone();
    playlists::set_favorite(&db, &song.song_id, true).unwrap();
    let pl_id = playlists::create(&db, "Keep Me").unwrap();
    playlists::add(&mut db, &pl_id, &[(song.song_id.clone(), None)], None).unwrap();
    nemora_core::plays::record(
        &mut db,
        &nemora_core::plays::Session {
            song_id: song.song_id.clone(),
            started_at: 1_700_000_000_000,
            utc_offset_min: 0,
            duration_ms: 2_000,
            source_kind: Some("songs".into()),
            source_id: None,
            facts: vec![
                nemora_core::plays::Fact::Play { at_ms: 1_700_000_000_000, position_ms: 0 },
                nemora_core::plays::Fact::End {
                    at_ms: 1_700_000_002_000,
                    position_ms: 2_000,
                    reason: nemora_core::plays::EndReason::Finished,
                },
            ],
        },
    )
    .unwrap();

    // Scan 2: rename root to offline -> 1 -> 1 (not 0!), missing == 0, explicit Root/NotFound issue
    std::fs::rename(&music, &offline).unwrap();
    let r2 = scan_folders(&mut db, &covers, &roots).unwrap();
    assert_eq!((r2.files, r2.added, r2.missing, r2.restored), (0, 0, 0, 0), "{r2:?}");
    assert!(r2.is_partial(), "missing root must produce a traversal issue");
    assert_eq!(r2.issues.len(), 1);
    assert_eq!(r2.issues[0].stage, ScanIssueStage::Root);
    assert_eq!(r2.issues[0].reason, ScanIssueReason::NotFound);

    let p2 = library::songs(&db, &SongScope::All, &SongSort::TitleAsc, 0, 20).unwrap();
    assert_eq!(p2.total, 1);
    assert_eq!(p2.rows[0].song_id, song.song_id);
    assert_eq!(p2.rows[0].variant_id, song.variant_id);
    assert_eq!(p2.rows[0].path, song.path);
    assert!(p2.rows[0].is_favorite);
    assert_eq!(playlists::items(&db, &pl_id, false).unwrap().len(), 1);
    assert_eq!(nemora_core::stats::song_totals(&db, &song.song_id).unwrap().plays, 1);

    // Scan 3: rename back -> unchanged == 1, no spurious re-add, no issues, single linkage
    std::fs::rename(&offline, &music).unwrap();
    let r3 = scan_folders(&mut db, &covers, &roots).unwrap();
    assert_eq!((r3.files, r3.unchanged, r3.added, r3.missing, r3.restored), (1, 1, 0, 0, 0), "{r3:?}");
    assert!(!r3.is_partial());

    let p3 = library::songs(&db, &SongScope::All, &SongSort::TitleAsc, 0, 20).unwrap();
    assert_eq!(p3.total, 1);
    assert_eq!(p3.rows[0].song_id, song.song_id);
    assert_eq!(p3.rows[0].variant_id, song.variant_id);

    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn s5_two_roots_one_offline_one_modified_and_shared_song_stays_present() {
    if !common::ffmpeg_available() {
        eprintln!("SKIPPED: ffmpeg is not on PATH");
        return;
    }
    use nemora_core::library::{self, SongScope, SongSort};

    let root = common::temp_dir("s5-two-roots");
    let r_a = root.join("root_a");
    let r_a_off = root.join("root_a_offline");
    let r_b = root.join("root_b");
    std::fs::create_dir_all(&r_a).unwrap();
    std::fs::create_dir_all(&r_b).unwrap();

    let only_a = r_a.join("only_a.flac");
    let shared_a = r_a.join("shared.flac");
    let shared_b = r_b.join("shared.flac");
    let to_delete_b = r_b.join("delete_me.flac");
    common::flac(&only_a, 10, 2);
    common::flac(&shared_a, 11, 2);
    std::fs::copy(&shared_a, &shared_b).unwrap();
    common::flac(&to_delete_b, 12, 2);

    let mut db = Db::open_in_memory().unwrap();
    let covers = CoverStore::new(root.join("covers"));
    let roots = vec![r_a.clone(), r_b.clone()];
    let initial = scan_folders(&mut db, &covers, &roots).unwrap();
    assert_eq!((initial.files, initial.added), (4, 4));
    assert_eq!(library::songs(&db, &SongScope::All, &SongSort::TitleAsc, 0, 20).unwrap().total, 3);

    // Take root A offline; in root B delete `delete_me.flac` and `shared.flac` and add `new_b.flac`
    std::fs::rename(&r_a, &r_a_off).unwrap();
    std::fs::remove_file(&to_delete_b).unwrap();
    std::fs::remove_file(&shared_b).unwrap();
    let new_b = r_b.join("new_b.flac");
    common::flac(&new_b, 13, 2);

    let r = scan_folders(&mut db, &covers, &roots).unwrap();
    assert!(r.is_partial());
    assert_eq!(r.issues.len(), 1);
    assert_eq!(r.added, 1, "{r:?}");
    assert_eq!(r.missing, 2, "both deleted files in root B should be marked missing: {r:?}");
    // Total visible songs: only_a (protected) + shared (protected via root A location) + new_b (added) = 3!
    // delete_me is gone (its only location was in verified root B).
    let visible = library::songs(&db, &SongScope::All, &SongSort::TitleAsc, 0, 20).unwrap();
    assert_eq!(visible.total, 3);

    std::fs::rename(&r_a_off, &r_a).unwrap();
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn s5_deleted_subdir_empty_root_corrupt_tags_and_sibling_names() {
    if !common::ffmpeg_available() {
        eprintln!("SKIPPED: ffmpeg is not on PATH");
        return;
    }
    use nemora_core::library::{self, SongScope, SongSort};

    let root = common::temp_dir("s5-edge-cases");
    let music = root.join("Music");
    let music2 = root.join("Music2");
    let sub = music.join("AlbumSub");
    std::fs::create_dir_all(&sub).unwrap();
    std::fs::create_dir_all(&music2).unwrap();

    let f_sub = sub.join("sub.flac");
    let f_top = music.join("top.flac");
    let f_m2 = music2.join("other.flac");
    common::flac(&f_sub, 20, 2);
    common::flac(&f_top, 21, 2);
    common::flac(&f_m2, 22, 2);
    common::set_tags(&f_top, "Good Title", "Good Artist", None, None);

    let mut db = Db::open_in_memory().unwrap();
    let covers = CoverStore::new(root.join("covers"));
    scan_folders(&mut db, &covers, &[music.clone(), music2.clone()]).unwrap();
    assert_eq!(library::songs(&db, &SongScope::All, &SongSort::TitleAsc, 0, 20).unwrap().total, 3);

    // 1) Scanning ONLY `Music` must never touch `Music2` (no raw prefix bug).
    let only_m = scan_folders(&mut db, &covers, std::slice::from_ref(&music)).unwrap();
    assert_eq!(only_m.missing, 0);
    assert_eq!(library::songs(&db, &SongScope::All, &SongSort::TitleAsc, 0, 20).unwrap().total, 3);

    // 2) Corrupting a visible file's tags/audio fails to process, keeps previous valid DB row, and retries later.
    let backup_top = root.join("top_backup.flac");
    std::fs::copy(&f_top, &backup_top).unwrap();
    std::fs::write(&f_top, b"not valid flac data at all").unwrap();
    let r_corrupt = scan_folders(&mut db, &covers, std::slice::from_ref(&music)).unwrap();
    assert_eq!(r_corrupt.failed.len(), 1);
    assert_eq!(r_corrupt.missing, 0);
    let rows = library::songs(&db, &SongScope::All, &SongSort::TitleAsc, 0, 20).unwrap().rows;
    assert!(rows.iter().any(|r| r.title == "Good Title"));

    // Restore valid file with edited tags -> re-read succeeds and updates title.
    std::fs::copy(&backup_top, &f_top).unwrap();
    common::set_tags(&f_top, "Recovered Title", "Good Artist", None, None);
    let r_recover = scan_folders(&mut db, &covers, std::slice::from_ref(&music)).unwrap();
    assert_eq!(r_recover.failed.len(), 0);
    assert_eq!(r_recover.updated, 1);

    // 3) Deleting an entire subdirectory under a readable parent marks its children missing.
    std::fs::remove_dir_all(&sub).unwrap();
    let r_del_sub = scan_folders(&mut db, &covers, std::slice::from_ref(&music)).unwrap();
    assert_eq!(r_del_sub.missing, 1);
    assert!(!r_del_sub.is_partial());

    // 4) Emptying a readable root marks remaining files under it missing.
    std::fs::remove_file(&f_top).unwrap();
    let r_empty = scan_folders(&mut db, &covers, std::slice::from_ref(&music)).unwrap();
    assert_eq!(r_empty.missing, 1);
    assert!(!r_empty.is_partial());
    // `Music2` song is still untouched.
    assert_eq!(library::songs(&db, &SongScope::All, &SongSort::TitleAsc, 0, 20).unwrap().total, 1);

    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn s5_classifier_and_mock_fs_cover_partial_errors_overlaps_and_scale() {
    use std::collections::HashMap;
    use std::io::{Error, ErrorKind};
    use std::path::PathBuf;
    use std::time::UNIX_EPOCH;

    use nemora_core::scan::{
        FsDirEntry, FsEntryKind, FsFileMeta, KnownPathDecision, ScanFs, ScanIssueStage, classify_known_path,
        walk_with_fs_observation,
    };

    type DirReader = Box<dyn Fn() -> std::io::Result<Vec<std::io::Result<FsDirEntry>>> + Send + Sync>;

    struct MockFs {
        dirs: HashMap<PathBuf, DirReader>,
    }

    impl ScanFs for MockFs {
        fn read_dir(&self, dir: &Path) -> std::io::Result<Vec<std::io::Result<FsDirEntry>>> {
            let key: PathBuf = dir.components().collect();
            match self.dirs.get(&key) {
                Some(f) => f(),
                None => Err(Error::new(ErrorKind::NotFound, "missing dir")),
            }
        }
        fn metadata(&self, _path: &Path) -> std::io::Result<FsFileMeta> {
            Err(Error::new(ErrorKind::NotFound, "missing file"))
        }
    }

    let ok_file = |p: PathBuf| -> std::io::Result<FsDirEntry> {
        Ok(FsDirEntry {
            path: p,
            file_type: Ok(FsEntryKind::File),
            metadata: Some(Ok(FsFileMeta { size: 123, modified: Ok(UNIX_EPOCH) })),
        })
    };
    let ok_dir = |p: PathBuf| -> std::io::Result<FsDirEntry> {
        Ok(FsDirEntry { path: p, file_type: Ok(FsEntryKind::Dir), metadata: None })
    };

    let root = PathBuf::from(r"E:\Music");
    let partial_dir = root.join("Partial");
    let locked_dir = root.join("Locked");
    let clean_dir = root.join("Clean");
    let excluded_dir = root.join("LeftOut");

    let mut dirs: HashMap<PathBuf, DirReader> = HashMap::new();
    let root_c = root.clone();
    let partial_c = partial_dir.clone();
    let locked_c = locked_dir.clone();
    let clean_c = clean_dir.clone();
    let excluded_c = excluded_dir.clone();
    dirs.insert(
        root.clone(),
        Box::new(move || {
            Ok(vec![
                ok_dir(partial_c.clone()),
                ok_dir(locked_c.clone()),
                ok_dir(clean_c.clone()),
                ok_dir(excluded_c.clone()),
                // File whose file_type fails
                Ok(FsDirEntry {
                    path: root_c.join("mystery"),
                    file_type: Err(Error::new(ErrorKind::PermissionDenied, "ft denied")),
                    metadata: None,
                }),
                // File that disappears between read_dir and metadata
                Ok(FsDirEntry {
                    path: root_c.join("vanished.flac"),
                    file_type: Ok(FsEntryKind::File),
                    metadata: Some(Err(Error::new(ErrorKind::NotFound, "gone mid-walk"))),
                }),
                // File whose modified() timestamp fails
                Ok(FsDirEntry {
                    path: root_c.join("bad_mtime.flac"),
                    file_type: Ok(FsEntryKind::File),
                    metadata: Some(Ok(FsFileMeta { size: 500, modified: Err(Error::other("mtime unsupported")) })),
                }),
            ])
        }),
    );
    // Partial dir yields 1 valid file then an entry error
    let partial_keep = partial_dir.join("seen.flac");
    dirs.insert(
        partial_dir.clone(),
        Box::new(move || {
            Ok(vec![ok_file(partial_keep.clone()), Err(Error::new(ErrorKind::PermissionDenied, "mid-dir error"))])
        }),
    );
    // Locked subdir cannot be read at all
    dirs.insert(locked_dir.clone(), Box::new(|| Err(Error::new(ErrorKind::PermissionDenied, "denied"))));
    // Clean subdir read cleanly with one file present
    let clean_keep = clean_dir.join("present.flac");
    dirs.insert(clean_dir.clone(), Box::new(move || Ok(vec![ok_file(clean_keep.clone())])));

    let fs = MockFs { dirs };
    let obs = walk_with_fs_observation(&fs, std::slice::from_ref(&root), std::slice::from_ref(&excluded_dir));

    // Verify all 5 stages of errors were recorded distinctly
    let stages: Vec<ScanIssueStage> = obs.issues.iter().map(|i| i.stage).collect();
    assert!(stages.contains(&ScanIssueStage::Entry));
    assert!(stages.contains(&ScanIssueStage::ReadDir));
    assert!(stages.contains(&ScanIssueStage::FileType));
    assert!(stages.contains(&ScanIssueStage::Metadata));
    assert!(stages.contains(&ScanIssueStage::ModifiedTime));

    // Decisions match the S5 specification matrix:
    assert_eq!(classify_known_path(&obs, &partial_dir.join("seen.flac")), KnownPathDecision::Present);
    assert_eq!(classify_known_path(&obs, &partial_dir.join("unseen.flac")), KnownPathDecision::Protected);
    assert_eq!(classify_known_path(&obs, &locked_dir.join("deep/a.flac")), KnownPathDecision::Protected);
    assert_eq!(classify_known_path(&obs, &root.join("mystery")), KnownPathDecision::Protected);
    assert_eq!(classify_known_path(&obs, &root.join("mystery/inside.flac")), KnownPathDecision::Protected);
    assert_eq!(classify_known_path(&obs, &root.join("vanished.flac")), KnownPathDecision::Protected);
    assert_eq!(classify_known_path(&obs, &root.join("bad_mtime.flac")), KnownPathDecision::Protected);
    assert_eq!(classify_known_path(&obs, &clean_dir.join("present.flac")), KnownPathDecision::Present);
    assert_eq!(classify_known_path(&obs, &clean_dir.join("deleted.flac")), KnownPathDecision::ConfirmedMissing);
    assert_eq!(classify_known_path(&obs, &excluded_dir.join("voice.flac")), KnownPathDecision::Excluded);
    assert_eq!(
        classify_known_path(&obs, Path::new(r"E:\Music2\neighbor.flac")),
        KnownPathDecision::OutsideScannedRoots
    );
    // Forward slash spelling matches backslash root cleanly
    assert_eq!(
        classify_known_path(&obs, Path::new("E:/Music/Clean/deleted.flac")),
        KnownPathDecision::ConfirmedMissing
    );

    // Overlapping roots: separately added nested root overrides outer left_out, and conflicting
    // observation (one root fails while parent saw it, or vice versa) stays safe.
    let nested_file = excluded_dir.join("kept.flac");
    let mut overlap_dirs: HashMap<PathBuf, DirReader> = HashMap::new();
    let ex_c = excluded_dir.clone();
    overlap_dirs.insert(root.clone(), Box::new(move || Ok(vec![ok_dir(ex_c.clone())])));
    let nf_c = nested_file.clone();
    overlap_dirs.insert(excluded_dir.clone(), Box::new(move || Ok(vec![ok_file(nf_c.clone())])));
    let overlap_fs = MockFs { dirs: overlap_dirs };
    let overlap_obs = walk_with_fs_observation(
        &overlap_fs,
        &[root.clone(), excluded_dir.clone()],
        std::slice::from_ref(&excluded_dir),
    );
    assert_eq!(classify_known_path(&overlap_obs, &nested_file), KnownPathDecision::Present);
    assert_eq!(
        classify_known_path(&overlap_obs, &excluded_dir.join("really_deleted.flac")),
        KnownPathDecision::ConfirmedMissing
    );

    // Scale sanity check: classifying 20,000 paths against the observation completes quickly with O(dirs) state.
    for i in 0..20_000 {
        let p = clean_dir.join(format!("track_{i}.flac"));
        assert_eq!(classify_known_path(&obs, &p), KnownPathDecision::ConfirmedMissing);
    }
}

#[test]
fn a_folder_taken_out_of_the_blacklist_is_no_music_folder() {
    use nemora_core::settings::{add_music_folder, excluded_folders, music_folders, set_folder_excluded};
    let root = common::temp_dir("blacklisted-folder");
    let music = root.join("music");
    let live = music.join("Live").to_string_lossy().into_owned();
    let db = Db::open(&root.join("nemora.db")).unwrap();
    add_music_folder(&db, &music).unwrap();
    let roots = || music_folders(&db).unwrap().into_iter().map(|folder| folder.path).collect::<Vec<_>>();

    set_folder_excluded(&db, &live, true).unwrap();
    assert_eq!(excluded_folders(&db).unwrap(), std::slice::from_ref(&live));
    set_folder_excluded(&db, &live, false).unwrap();
    assert!(excluded_folders(&db).unwrap().is_empty());
    assert_eq!(roots(), std::slice::from_ref(&music));
    // Nor does taking out what was never in it make one, or lose one.
    set_folder_excluded(&db, &live, false).unwrap();
    set_folder_excluded(&db, &music.to_string_lossy(), false).unwrap();
    assert_eq!(roots(), std::slice::from_ref(&music));
}
