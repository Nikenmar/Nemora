mod common;

use nemora_core::covers::CoverStore;
use nemora_core::db::Db;
use nemora_core::library::{self, SongKeyRow, SongRow, SongScope, SongSort};
use nemora_core::playlists;
use nemora_core::plays::{self, EndReason, Fact, Session};
use nemora_core::scan::scan_folders;
use nemora_core::settings;
use nemora_core::versions::{self, Version};

fn key_of_row(r: &SongRow) -> (String, bool) {
    let id = match &r.version {
        Some(v) => format!("{}:v{}", r.song_id, v.id),
        None if r.is_primary => r.song_id.clone(),
        None => format!("{}:{}", r.song_id, r.variant_id),
    };
    (id, r.is_blacklisted)
}

fn key_of_compact(k: &SongKeyRow) -> (String, bool) {
    let id = match k.version_id {
        Some(v) => format!("{}:v{}", k.song_id, v),
        None if k.is_primary => k.song_id.clone(),
        None => format!("{}:{}", k.song_id, k.variant_id),
    };
    (id, k.is_blacklisted)
}

fn record_play(db: &mut Db, song_id: &str, started_at: i64) {
    plays::record(
        db,
        &Session {
            song_id: song_id.to_owned(),
            started_at,
            utc_offset_min: 0,
            duration_ms: 2_000,
            source_kind: Some("songs".into()),
            source_id: None,
            facts: vec![
                Fact::Play { at_ms: started_at, position_ms: 0 },
                Fact::End { at_ms: started_at + 2_000, position_ms: 2_000, reason: EndReason::Finished },
            ],
        },
    )
    .unwrap();
}

#[test]
fn d1_order_contract_parity_golden_sequences_and_primary_promotion() {
    if !common::ffmpeg_available() {
        eprintln!("SKIPPED: ffmpeg is not on PATH");
        return;
    }
    let root = common::temp_dir("d1-order");
    let music = root.join("music");
    let excluded = music.join("ExcludedDir");
    std::fs::create_dir_all(&excluded).unwrap();

    // Rich fixture per D1 spec:
    // - identical titles & artists (tie-break stability across pages)
    // - different years + missing year
    // - disc/track numbers
    // - favorite, song-blacklisted, folder-blacklisted
    // - same audio with two tag variants (duplicate variant_id) and two file locations
    // - custom user version
    // - plays on both sides of month boundary (2026-11-28 vs 2026-12-05, month start = 2026-12-01)
    let f_tie1 = music.join("01_tie1.flac");
    let f_tie2 = music.join("02_tie2.flac");
    let f_alpha = music.join("03_alpha.flac");
    let f_alpha_dup_tags = music.join("04_alpha_retagged.flac");
    let f_alpha_copy = music.join("05_alpha_copy.flac");
    let f_excluded = excluded.join("06_folder_blocked.flac");
    let f_song_blocked = music.join("07_song_blocked.flac");

    common::flac(&f_tie1, 101, 2);
    common::flac(&f_tie2, 102, 2);
    common::flac(&f_alpha, 103, 2);
    std::fs::copy(&f_alpha, &f_alpha_dup_tags).unwrap();
    common::flac(&f_excluded, 104, 2);
    common::flac(&f_song_blocked, 105, 2);

    common::set_full_tags(
        &f_tie1,
        common::Tags {
            title: "Echo",
            artist: "Same Artist",
            album: Some("Beta Album"),
            year: Some("2020"),
            track: Some(2),
            ..Default::default()
        },
    );
    common::set_full_tags(
        &f_tie2,
        common::Tags {
            title: "Echo",
            artist: "Same Artist",
            album: Some("Beta Album"),
            year: None,
            track: Some(1),
            ..Default::default()
        },
    );
    common::set_full_tags(
        &f_alpha,
        common::Tags {
            title: "Alpha",
            artist: "A Artist",
            album: Some("Alpha Album"),
            year: Some("2018"),
            track: Some(1),
            ..Default::default()
        },
    );
    // Identical audio + identical tags: second location of the same primary variant.
    std::fs::copy(&f_alpha, &f_alpha_copy).unwrap();
    common::set_full_tags(
        &f_alpha_dup_tags,
        common::Tags {
            title: "Alpha (Live)",
            artist: "A Artist",
            album: Some("Live Album"),
            year: Some("2024"),
            track: Some(3),
            ..Default::default()
        },
    );
    common::set_full_tags(
        &f_excluded,
        common::Tags {
            title: "Hidden Folder Track",
            artist: "Folder Artist",
            album: Some("Folder Album"),
            year: Some("2022"),
            track: Some(1),
            ..Default::default()
        },
    );
    common::set_full_tags(
        &f_song_blocked,
        common::Tags {
            title: "Zeta Blocked",
            artist: "Z Artist",
            album: None,
            year: Some("2019"),
            track: None,
            ..Default::default()
        },
    );

    let db_path = root.join("nemora.db");
    let mut db = Db::open(&db_path).unwrap();
    let covers = CoverStore::new(root.join("covers"));
    scan_folders(&mut db, &covers, std::slice::from_ref(&music)).unwrap();

    // Find songs by title to wire favorites, blacklists, plays, and a custom version.
    let initial = library::songs(&db, &SongScope::All, &SongSort::TitleAsc, 0, 100).unwrap();
    assert_eq!(initial.total, 6, "5 songs + 1 retagged duplicate variant");
    let by_title = |title: &str| initial.rows.iter().find(|r| r.title == title).unwrap().clone();
    let alpha = by_title("Alpha");
    let alpha_live = by_title("Alpha (Live)");
    let blocked = by_title("Zeta Blocked");
    let folder_blocked = by_title("Hidden Folder Track");
    let tie_2020 = initial.rows.iter().find(|r| r.title == "Echo" && r.year == Some(2020)).unwrap().clone();
    let tie_noyear = initial.rows.iter().find(|r| r.title == "Echo" && r.year.is_none()).unwrap().clone();

    assert_eq!(alpha.song_id, alpha_live.song_id);
    assert!(alpha.is_primary);
    assert!(!alpha_live.is_primary);

    playlists::set_favorite(&db, &alpha.song_id, true).unwrap();
    playlists::set_blacklisted(&db, &blocked.song_id, true).unwrap();
    settings::set_folder_excluded(&db, &excluded.to_string_lossy(), true).unwrap();

    // Create a user version for Alpha -> should appear right after Alpha on non-added sorts,
    // and as newest on AddedDesc.
    let ver_id = versions::create(
        &db,
        &alpha.song_id,
        &Version {
            id: 0,
            song_id: alpha.song_id.clone(),
            name: "Slowed".into(),
            semitones: -2.0,
            keep_pitch: false,
            reverb: 0.25,
            size: "hall".into(),
        },
    )
    .unwrap();
    let alpha_ver_view_id = format!("{}:v{ver_id}", alpha.song_id);
    let alpha_live_view_id = format!("{}:{}", alpha_live.song_id, alpha_live.variant_id);

    // Plays across the month boundary:
    // 2026-11-28T12:00:00Z = 1_795_867_200_000 ms (previous month)
    // 2026-12-05T12:00:00Z = 1_796_472_000_000 ms (current month >= 2026-12-01)
    let nov = 1_795_867_200_000;
    let dec = 1_796_472_000_000;
    record_play(&mut db, &tie_2020.song_id, nov);
    record_play(&mut db, &tie_2020.song_id, nov + 10_000);
    record_play(&mut db, &tie_2020.song_id, nov + 20_000); // 3 total, 0 monthly
    record_play(&mut db, &tie_noyear.song_id, dec);
    record_play(&mut db, &tie_noyear.song_id, dec + 10_000); // 2 total, 2 monthly
    record_play(&mut db, &alpha.song_id, dec + 20_000); // 1 total, 1 monthly

    // 1) Explicit golden sequences (independent of shared helper):
    // TitleAsc: Alpha, Alpha:v{ver}, Alpha (Live), Echo (tie lower variant), Echo (tie higher variant), Hidden Folder Track, Zeta Blocked
    let title_asc = library::songs(&db, &SongScope::All, &SongSort::TitleAsc, 0, 100).unwrap();
    let title_asc_keys: Vec<(String, bool)> = title_asc.rows.iter().map(key_of_row).collect();
    let (tie_first, tie_second) = if tie_2020.variant_id < tie_noyear.variant_id {
        (tie_2020.song_id.clone(), tie_noyear.song_id.clone())
    } else {
        (tie_noyear.song_id.clone(), tie_2020.song_id.clone())
    };
    let expected_title_asc = vec![
        (alpha.song_id.clone(), false),
        (alpha_ver_view_id.clone(), false),
        (alpha_live_view_id.clone(), false),
        (tie_first, false),
        (tie_second, false),
        (folder_blocked.song_id.clone(), true),
        (blocked.song_id.clone(), true),
    ];
    assert_eq!(title_asc_keys, expected_title_asc, "golden TitleAsc order + flags");

    // Monthly PlaysSinceDesc("2026-12-01"): tie_noyear (2) comes BEFORE tie_2020 (0 monthly, despite 3 all-time)!
    let monthly = library::songs(&db, &SongScope::All, &SongSort::PlaysSinceDesc("2026-12-01".into()), 0, 100).unwrap();
    assert_eq!(monthly.rows[0].song_id, tie_noyear.song_id);
    assert_eq!(monthly.rows[1].song_id, alpha.song_id);
    assert_eq!(key_of_row(&monthly.rows[2]).0, alpha_ver_view_id);

    // All-time PlaysDesc: tie_2020 (3) comes first!
    let all_time = library::songs(&db, &SongScope::All, &SongSort::PlaysDesc, 0, 100).unwrap();
    assert_eq!(all_time.rows[0].song_id, tie_2020.song_id);
    assert_eq!(all_time.rows[1].song_id, tie_noyear.song_id);

    // YearAsc: NULL year goes last!
    let year_asc = library::songs(&db, &SongScope::All, &SongSort::YearAsc, 0, 100).unwrap();
    assert_eq!(year_asc.rows[0].song_id, alpha.song_id); // 2018
    assert_eq!(year_asc.rows.last().unwrap().song_id, tie_noyear.song_id); // NULL year last

    // Blacklisted scope includes BOTH song-blacklisted and folder-blacklisted!
    let bl = library::songs(&db, &SongScope::Blacklisted, &SongSort::TitleAsc, 0, 100).unwrap();
    assert_eq!(
        bl.rows.iter().map(key_of_row).collect::<Vec<_>>(),
        vec![(folder_blocked.song_id.clone(), true), (blocked.song_id.clone(), true)]
    );

    // 2) Full matrix parity across EVERY sort x filter, page sizes 1, 7, 50, 128, and song_keys:
    let month = "2026-12-01".to_owned();
    let sorts = vec![
        SongSort::TitleAsc,
        SongSort::TitleDesc,
        SongSort::ArtistAsc,
        SongSort::ArtistDesc,
        SongSort::AlbumAsc,
        SongSort::AlbumDesc,
        SongSort::YearAsc,
        SongSort::YearDesc,
        SongSort::TrackAsc,
        SongSort::TrackDesc,
        SongSort::AddedAsc,
        SongSort::AddedDesc,
        SongSort::PlaysAsc,
        SongSort::PlaysDesc,
        SongSort::PlaysSinceDesc(month.clone()),
        SongSort::PlaysSinceAsc(month),
    ];
    let scopes = vec![SongScope::All, SongScope::Blacklisted, SongScope::NotBlacklisted];

    for scope in &scopes {
        for sort in &sorts {
            let full = library::songs(&db, scope, sort, 0, i64::MAX).unwrap();
            let full_keys: Vec<(String, bool)> = full.rows.iter().map(key_of_row).collect();

            // Compact keys must match full songs 100% (total, ids, order, blacklist flags)
            let compact = library::song_keys(&db, scope, sort, 0, i64::MAX).unwrap();
            assert_eq!(compact.total, full.total, "total mismatch for {scope:?} {sort:?}");
            let compact_keys: Vec<(String, bool)> = compact.rows.iter().map(key_of_compact).collect();
            assert_eq!(compact_keys, full_keys, "keys mismatch for {scope:?} {sort:?}");

            // Every page size (1, 7, 50, 128) assembled sequentially must match full 100%
            for page_size in [1i64, 7, 50, 128] {
                let mut assembled_rows = Vec::new();
                let mut assembled_keys = Vec::new();
                let mut offset = 0i64;
                while offset < full.total {
                    let p = library::songs(&db, scope, sort, offset, page_size).unwrap();
                    assert_eq!(p.total, full.total);
                    assembled_rows.extend(p.rows.iter().map(key_of_row));

                    let kp = library::song_keys(&db, scope, sort, offset, page_size).unwrap();
                    assert_eq!(kp.total, full.total);
                    assembled_keys.extend(kp.rows.iter().map(key_of_compact));

                    offset += page_size;
                }
                assert_eq!(assembled_rows, full_keys, "paged songs mismatch size={page_size} {scope:?} {sort:?}");
                assert_eq!(assembled_keys, full_keys, "paged keys mismatch size={page_size} {scope:?} {sort:?}");
            }
        }
    }

    // 3) Boundary normalization checks (negative, reversed, past-end, overflow-safe)
    assert_eq!(library::normalize_slice(-10, 5, 7), (0, 5));
    assert_eq!(library::normalize_slice(100, 50, 7), (7, 7));
    assert_eq!(library::normalize_slice(3, -5, 7), (3, 3));
    assert_eq!(library::normalize_slice(3, i64::MAX, 7), (3, 7));
    assert_eq!(library::normalize_slice(0, 50, 0), (0, 0));

    // 4) Primary location disappears: remove BOTH files of primary variant `Alpha`, leaving `Alpha (Live)`.
    // `Alpha (Live)` must now become primary (bare song_id) in BOTH `songs` and `song_keys`!
    std::fs::remove_file(&f_alpha).unwrap();
    std::fs::remove_file(&f_alpha_copy).unwrap();
    let r = scan_folders(&mut db, &covers, std::slice::from_ref(&music)).unwrap();
    assert_eq!(r.missing, 2);

    let after_songs = library::songs(&db, &SongScope::All, &SongSort::TitleAsc, 0, 100).unwrap();
    let after_keys = library::song_keys(&db, &SongScope::All, &SongSort::TitleAsc, 0, 100).unwrap();
    let promoted = after_songs.rows.iter().find(|r| r.title == "Alpha (Live)").unwrap();
    assert!(promoted.is_primary, "remaining variant must be promoted to primary");
    assert_eq!(key_of_row(promoted).0, alpha.song_id);
    assert_eq!(
        after_songs.rows.iter().map(key_of_row).collect::<Vec<_>>(),
        after_keys.rows.iter().map(key_of_compact).collect::<Vec<_>>()
    );

    drop(db);
    let _ = std::fs::remove_dir_all(&root);
}
