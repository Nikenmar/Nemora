//! Several devices of one listener against a storage that breaks: whatever they do and wherever a
//! sync is cut, in the end every library is the same and nothing heard is lost or counted twice.

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;

use rusqlite::params;
use serde_json::{Value, json};

use super::*;
use crate::covers::CoverStore;
use crate::plays::{EndReason, Fact, Session, StartReason};
use crate::time::set_thread_now;
use crate::{elo, guessr, lyrics, playlists, plays, versions};

const DAY: i64 = 86_400_000;
const START: i64 = 1_780_000_000_000;

// ----- a storage in memory -----------------------------------------------------------------------

type Files = BTreeMap<String, Vec<u8>>;

#[derive(Default)]
struct Shelf {
    /// Every state it had, the newest last.
    states: Vec<Files>,
}

struct Shaky {
    shelf: Rc<RefCell<Shelf>>,
    random: Random,
    /// One call in so many fails; 0: none.
    breaks: u64,
}

fn blob(bytes: &[u8]) -> String {
    blake3::hash(bytes).to_hex()[..20].to_owned()
}

impl Shaky {
    fn steady(shelf: &Rc<RefCell<Shelf>>) -> Self {
        Self { shelf: Rc::clone(shelf), random: Random(1), breaks: 0 }
    }

    fn fails(&mut self) -> Result<()> {
        match self.breaks > 0 && self.random.below(self.breaks) == 0 {
            true => Err(Trouble::Away("the connection is gone".into()).into()),
            false => Ok(()),
        }
    }
}

impl Storage for Shaky {
    fn snapshot(&mut self) -> Result<Snapshot> {
        self.fails()?;
        let shelf = self.shelf.borrow();
        let mut n = shelf.states.len();
        // An answer from before what another device has just put there.
        if self.breaks > 0 && n > 1 && self.random.below(6) == 0 {
            n -= 1;
        }
        let files = n.checked_sub(1).map(|i| shelf.states[i].clone()).unwrap_or_default();
        Ok(Snapshot {
            revision: n.to_string(),
            files: files.iter().map(|(path, bytes)| (path.clone(), blob(bytes))).collect(),
        })
    }

    fn read(&mut self, at: &Snapshot, paths: &[String]) -> Result<Vec<Vec<u8>>> {
        self.fails()?;
        let n: usize = at.revision.parse().unwrap();
        Ok(paths.iter().map(|p| self.shelf.borrow().states[n - 1][p].clone()).collect())
    }

    fn push(&mut self, onto: &Snapshot, changes: &[Change], _message: &str) -> Result<Pushed> {
        self.fails()?;
        {
            let mut shelf = self.shelf.borrow_mut();
            if onto.revision != shelf.states.len().to_string() {
                return Ok(Pushed::Moved);
            }
            let mut files = shelf.states.last().cloned().unwrap_or_default();
            for change in changes {
                match &change.content {
                    Some(bytes) => files.insert(change.path.clone(), bytes.clone()),
                    None => files.remove(&change.path),
                };
            }
            shelf.states.push(files);
        }
        // Taken, and the answer never came.
        self.fails()?;
        Ok(Pushed::Done(changes.iter().map(|c| c.content.as_deref().map(blob)).collect()))
    }
}

#[derive(Clone)]
struct Random(u64);

impl Random {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }

    fn pick<'a, T>(&mut self, of: &'a [T]) -> Option<&'a T> {
        (!of.is_empty()).then(|| &of[self.below(of.len() as u64) as usize])
    }
}

// ----- a device ----------------------------------------------------------------------------------

fn song_id(n: usize) -> String {
    crate::ids::encode(&(n as u128).to_be_bytes())
}

fn library(songs: impl IntoIterator<Item = usize>) -> Db {
    let db = Db::open_in_memory().unwrap();
    for n in songs {
        put_song(&db, n);
    }
    db
}

fn tags(n: usize) -> crate::tags::TrackTags {
    crate::tags::TrackTags {
        title: format!("Song {n}"),
        artists: vec![format!("Artist {}", n % 5), "Guest".into()],
        album_artists: vec![format!("Artist {}", n % 5)],
        album: Some(format!("Album {}", n % 7)),
        genres: vec!["Pop".into()],
        composer: None,
        year: Some(2000 + n as i64),
        track_no: Some(n as u32),
        disc_no: None,
        duration_ms: 200_000 + n as u64 * 5_000,
        sample_rate: None,
        bit_depth: None,
        channels: None,
        bitrate_kbps: None,
        cover: None,
    }
}

/// A song with its file, as a scan leaves it.
fn put_song(db: &Db, n: usize) {
    let (id, tags) = (song_id(n), tags(n));
    db.conn()
        .execute(
            "INSERT INTO tracks VALUES (?1, 'flac', 44100, 16, 2, ?2, NULL, 5, 5) ON CONFLICT DO NOTHING",
            params![id, tags.duration_ms as i64],
        )
        .unwrap();
    let signature = tags.signature();
    let variant = db
        .conn()
        .query_row("SELECT variant_id FROM track_variants WHERE song_id = ?1", [&id], |r| r.get(0))
        .unwrap_or_else(|_| crate::scan::insert_variant(db.conn(), &id, &signature, &tags, None, 5).unwrap());
    db.conn().execute("UPDATE track_variants SET present = 1 WHERE variant_id = ?1", [variant]).unwrap();
    db.conn()
        .execute(
            "INSERT INTO locations (variant_id, uri, size, mtime, scanned_at) VALUES (?1, ?2, 1, 1, 1) ON CONFLICT DO NOTHING",
            params![variant, format!("C:\\Music\\song {n}.flac")],
        )
        .unwrap();
}

fn play(db: &mut Db, n: usize, heard: i64, reason: EndReason, start: StartReason) -> String {
    let at = now_ms();
    let session = Session {
        song_id: song_id(n),
        started_at: at,
        utc_offset_min: 180,
        duration_ms: 200_000 + n as i64 * 5_000,
        source_kind: Some("album".into()),
        source_id: Some("x".into()),
        facts: vec![
            Fact::Play { at_ms: at, position_ms: 0 },
            Fact::Seek { at_ms: at + 1_000, from_ms: 1_000, to_ms: 11_000 },
            Fact::End { at_ms: at + heard, position_ms: heard + 10_000, reason },
        ],
    };
    plays::record_with(db, &session, start).unwrap().event_id
}

/// "Export statistics" on one, "Import statistics" on the other.
fn bring_stats(from: &Db, to: &mut Db) {
    let options = crate::transfer::ExportOptions {
        app_version: "3",
        export_id: &crate::ids::random(),
        exported_at: "2026-01-01T00:00:00Z",
        tier_shuffle_intensity: None,
    };
    let export = crate::transfer::export_stats(from, &options).unwrap();
    crate::transfer::import_stats_export(to, &export).unwrap();
}

fn version_named(name: &str) -> versions::Version {
    serde_json::from_value(json!({ "name": name, "semitones": -2.0 })).unwrap()
}

/// Of a device that has not a single picture.
fn no_pictures() -> CoverStore {
    CoverStore::new("no such folder")
}

fn sync_with(db: &mut Db, storage: &mut impl Storage) -> Result<Report> {
    let this = Device { name: "Test".into(), kind: "desktop" };
    sync(|f| f(db), &no_pictures(), storage, &this)
}

fn settled(db: &mut Db, shelf: &Rc<RefCell<Shelf>>) -> Report {
    sync_with(db, &mut Shaky::steady(shelf)).unwrap()
}

/// Everything that has to be the same everywhere, in names that hold everywhere.
fn dump(db: &mut Db) -> BTreeMap<&'static str, Vec<String>> {
    let mut out = BTreeMap::new();
    let rows = |sql: &str| -> Vec<String> {
        let mut stmt = db.conn().prepare(sql).unwrap();
        let columns = stmt.column_count();
        let shown = |v: rusqlite::types::Value| match v {
            rusqlite::types::Value::Text(t) => t,
            rusqlite::types::Value::Null => "-".to_owned(),
            other => format!("{other:?}"),
        };
        let mut rows: Vec<String> = stmt
            .query_map([], |r| Ok((0..columns).map(|i| shown(r.get(i).unwrap())).collect::<Vec<_>>().join(" ")))
            .unwrap()
            .collect::<rusqlite::Result<_>>()
            .unwrap();
        rows.sort();
        rows
    };
    out.insert("plays", rows("SELECT * FROM play_events"));
    out.insert(
        "details",
        rows("SELECT d.event_id, d.start_reason, d.seeks, v.uid FROM play_details d LEFT JOIN song_versions v USING (version_id)"),
    );
    out.insert("duels", rows("SELECT duel_id, device_id, at, song_a, song_b, outcome, skip_reason, delta_a, delta_b FROM duels WHERE imported = 0"));
    out.insert("old duels", rows("SELECT at, song_a, song_b, outcome, delta_a, delta_b FROM duels WHERE imported = 1"));
    out.insert("rounds", rows("SELECT * FROM guessr_rounds"));
    out.insert(
        "days",
        rows("SELECT source_id, day, coalesce(d.song_id, p.old_song_id), l, f, s, hours, plays FROM legacy_daily d LEFT JOIN pending_tracks p USING (pending_id)"),
    );
    out.insert("hearts", rows("SELECT * FROM favorites"));
    out.insert("hidden", rows("SELECT * FROM blacklist_songs"));
    out.insert("lyrics", rows("SELECT * FROM lyrics"));
    out.insert(
        "versions",
        rows(
            "SELECT uid, song_id, name, semitones, keep_pitch, reverb, size, updated_at, updated_by FROM song_versions",
        ),
    );
    out.insert("sounds", rows("SELECT song_id, version, energy, brightness, dynamics FROM track_features"));
    out.insert("daily", rows("SELECT * FROM play_daily"));
    out.insert("hourly", rows("SELECT * FROM play_hourly"));
    out.insert("totals", rows("SELECT * FROM song_totals"));
    out.insert("music", rows("SELECT song_id, path, recipe, size, outline, updated_at, updated_by FROM sync_music"));
    out.insert("bin", rows("SELECT song_id, path, recipe, size, is_over, updated_at, updated_by FROM sync_bin"));
    out.insert("who has it", rows("SELECT key, at FROM sync_known WHERE kind = 'have' AND NOT gone"));
    let names = facts::Names::read(db.conn()).unwrap();
    let docs = docs::local(db.conn(), &names, &BTreeMap::new()).unwrap();
    let bare = |(path, mut doc): (String, Value)| {
        let map = doc.as_object_mut().unwrap();
        // Which of the pictures are here is told by the store of covers.
        for key in ["at", "by", "cover"] {
            map.remove(key);
        }
        format!("{path} {doc}")
    };
    out.insert("documents", docs.into_iter().map(bare).collect());
    let ratings = elo::ratings(db).unwrap().into_iter().collect::<BTreeMap<_, _>>();
    out.insert("ratings", ratings.iter().map(|(song, r)| format!("{song} {r:?}")).collect());
    out
}

#[track_caller]
fn assert_same(a: &mut Db, b: &mut Db, what: &str) {
    let (a, b) = (dump(a), dump(b));
    for (part, mine) in &a {
        let theirs = &b[part];
        let only = |x: &Vec<String>, y: &Vec<String>| {
            x.iter().filter(|r| !y.contains(r)).take(4).cloned().collect::<Vec<_>>().join("\n    ")
        };
        assert!(
            mine == theirs,
            "{what}: {part} differ ({} and {} rows)\n  only here:\n    {}\n  only there:\n    {}",
            mine.len(),
            theirs.len(),
            only(mine, theirs),
            only(theirs, mine)
        );
    }
}

/// The roll-ups that were kept by adding are what a count from the beginning gives.
#[track_caller]
fn assert_counted_right(db: &mut Db) {
    let kept = dump(db);
    plays::rebuild_rollups(db).unwrap();
    let counted = dump(db);
    for part in ["daily", "hourly", "totals"] {
        assert_eq!(kept[part], counted[part], "{part}");
    }
}

// ----- single cases ------------------------------------------------------------------------------

struct Pair {
    shelf: Rc<RefCell<Shelf>>,
    a: Db,
    b: Db,
}

impl Pair {
    /// Two libraries with the same songs, one of them in the storage already.
    fn new() -> Self {
        set_thread_now(Some(START));
        let shelf = Rc::default();
        let (mut a, b) = (library(0..10), library(0..10));
        settled(&mut a, &shelf);
        Self { shelf, a, b }
    }

    fn meet(&mut self) {
        settled(&mut self.a, &self.shelf);
        settled(&mut self.b, &self.shelf);
        settled(&mut self.a, &self.shelf);
        assert_same(&mut self.a, &mut self.b, "after both synced");
        let states = self.shelf.borrow().states.len();
        settled(&mut self.b, &self.shelf);
        settled(&mut self.a, &self.shelf);
        assert_eq!(self.shelf.borrow().states.len(), states, "nothing more to say to each other");
    }
}

fn later(ms: i64) {
    set_thread_now(Some(now_ms() + ms));
}

#[test]
fn plays_of_two_devices_become_one_history() {
    let mut p = Pair::new();
    for n in 0..6 {
        later(300_000);
        play(&mut p.a, n, 180_000, EndReason::Finished, StartReason::Auto);
        later(300_000);
        play(&mut p.b, n % 3, 40_000, EndReason::UserNext, StartReason::UserSelected);
    }
    p.meet();
    assert_eq!(dump(&mut p.a)["plays"].len(), 12);
    assert_counted_right(&mut p.a);
    assert_counted_right(&mut p.b);
}

#[test]
fn a_look_tells_what_a_sync_then_does_and_changes_nothing() {
    let mut p = Pair::new();
    playlists::create(&p.a, "Road").unwrap();
    playlists::set_favorite(&p.a, &song_id(2), true).unwrap();
    play(&mut p.a, 1, 180_000, EndReason::Finished, StartReason::Auto);
    settled(&mut p.a, &p.shelf);
    later(1_000_000);
    play(&mut p.b, 3, 180_000, EndReason::Finished, StartReason::Auto);
    let this = Device { name: "Test".into(), kind: "desktop" };
    let whole = |db: &mut Db| {
        let rows = |sql| facts::rows(db.conn(), sql, |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))).unwrap();
        let known = rows("SELECT kind, key FROM sync_known UNION SELECT path, blob FROM sync_files");
        (rows("SELECT key, value FROM meta"), known, dump(db))
    };
    let (before, states) = (whole(&mut p.b), p.shelf.borrow().states.len());
    let look = look(|f| f(&mut p.b), &mut Shaky::steady(&p.shelf), &this).unwrap();
    assert!(whole(&mut p.b) == before && p.shelf.borrow().states.len() == states);
    assert!(!look.is_empty);
    assert_eq!(look.devices.iter().map(|d| d.0.as_str()).collect::<Vec<_>>(), ["Test"]);
    let done = settled(&mut p.b, &p.shelf);
    assert_eq!(look.report, done);
    assert_eq!((done.came["play"], done.came["heart"], done.came["doc"], done.went["play"]), (1, 1, 1, 1));
    assert!(unsent(&mut p.b).unwrap().is_empty());
    playlists::create(&p.b, "Home").unwrap();
    play(&mut p.b, 4, 180_000, EndReason::Finished, StartReason::Auto);
    assert_eq!(unsent(&mut p.b).unwrap(), BTreeMap::from([("doc".to_owned(), 1), ("play".to_owned(), 1)]));

    // A new storage: nothing there, and all of the library to give.
    let look = super::look(|f| f(&mut p.b), &mut Shaky::steady(&Rc::default()), &this).unwrap();
    assert!(look.is_empty && look.report.came.is_empty() && look.report.went["song"] == 10, "{look:?}");
}

#[test]
fn a_device_without_the_files_knows_the_songs_by_name() {
    let mut p = Pair::new();
    play(&mut p.a, 3, 180_000, EndReason::Finished, StartReason::Auto);
    let mut empty = library([]);
    settled(&mut p.a, &p.shelf);
    settled(&mut empty, &p.shelf);
    assert_same(&mut p.a, &mut empty, "a library without files");
    let named: (String, i64) = empty
        .conn()
        .query_row("SELECT title, present FROM track_variants WHERE song_id = ?1", [song_id(3)], |r| {
            Ok((r.get(0)?, r.get(1)?))
        })
        .unwrap();
    assert_eq!(named, ("Song 3".to_owned(), 0), "named, and not among the songs it can play");
}

#[test]
fn a_stats_export_brought_before_is_not_counted_twice() {
    set_thread_now(Some(START));
    let shelf = Rc::default();
    let (mut pc, mut phone) = (library(0..10), library(0..10));
    // A 1.x profile, with a song nobody has found yet, then plays and duels of its own.
    let c = pc.conn();
    c.execute_batch(&format!(
        "INSERT INTO pending_tracks VALUES (7, 'nemora-1.x', 'old', 'gone.mp3', 'Gone', '[\"X\"]', 1000, NULL);
         INSERT INTO legacy_daily VALUES ('one', '{0}', NULL, '2026-01-05', 5, 2, 1, '{{\"9\":5}}', 0);
         INSERT INTO legacy_daily VALUES ('one', NULL, 7, '2026-01-05', 3, 1, 0, NULL, 0);
         INSERT INTO elo_baseline VALUES ('{0}', 1250.0, 5, 3, 1, 1, 0);
         INSERT INTO meta VALUES ('import:install:one', '1');
         INSERT INTO settings_shared VALUES ('elo.imported_total_duels', '\"9\"', 1, 'x');
         INSERT INTO duels VALUES ('import:nemora-1.x:0', 'x', 100, '{0}', '{1}', 'a', NULL, 1, 5, -5);",
        song_id(0),
        song_id(1)
    ))
    .unwrap();
    plays::recompute_legacy_plays(pc.conn()).unwrap();
    plays::rebuild_song_totals(pc.conn()).unwrap();
    for n in 0..4 {
        later(300_000);
        play(&mut pc, n, 180_000, EndReason::Finished, StartReason::Auto);
        elo::submit(&mut pc, &song_id(n), &song_id(n + 1), elo::Winner::A).unwrap();
    }
    bring_stats(&pc, &mut phone);
    assert!(dump(&mut phone)["days"].len() > 2, "the export brought the plays as days");
    play(&mut phone, 9, 180_000, EndReason::Finished, StartReason::Auto);

    for pc_first in [true, false] {
        let shelf: Rc<RefCell<Shelf>> = if pc_first { Rc::clone(&shelf) } else { Rc::default() };
        let copy = |db: &Db| restored(&backup(db));
        let (mut pc, mut phone) = (copy(&pc), copy(&phone));
        let alone = dump(&mut pc);
        let (first, second) = if pc_first { (&mut pc, &mut phone) } else { (&mut phone, &mut pc) };
        settled(first, &shelf);
        settled(second, &shelf);
        settled(first, &shelf);
        assert_same(&mut pc, &mut phone, if pc_first { "the PC first" } else { "the phone first" });
        let now = dump(&mut phone);
        assert_eq!(now["plays"].len(), 5);
        for part in ["days", "ratings", "old duels", "duels"] {
            // A song not found yet has another name in the export; what was counted is the same.
            let named = |rows: &[String]| rows.iter().map(|r| r.replace("pending:7", "old")).collect::<Vec<_>>();
            assert_eq!(named(&now[part]), alone[part], "{part} as the PC alone had them");
        }
        assert_counted_right(&mut phone);
    }
}

#[test]
fn songs_an_export_named_and_the_phone_has_not_are_found_by_that_name() {
    for pc_first in [true, false] {
        set_thread_now(Some(START));
        let shelf = Rc::default();
        // The phone has a part of the music.
        let (mut pc, mut phone) = (library(0..10), library(0..4));
        pc.conn()
            .execute("INSERT INTO legacy_daily VALUES ('one', ?1, NULL, '2026-01-05', 5, 2, 1, NULL, 4)", [song_id(8)])
            .unwrap();
        let list = playlists::create(&pc, "Road").unwrap();
        playlists::add(&mut pc, &list, &[(song_id(2), None), (song_id(8), None)], None).unwrap();
        let tiers = json!([{ "tierId": "s", "name": "S", "items": [song_id(8), song_id(1)] }]);
        playlists::save_tierlist(&pc, None, &json!({ "name": "Best", "tiers": tiers })).unwrap();
        play(&mut pc, 8, 180_000, EndReason::Finished, StartReason::Auto);
        bring_stats(&pc, &mut phone);
        let waiting: i64 = phone
            .conn()
            .query_row("SELECT count(*) FROM playlist_items WHERE song_id IS NULL", [], |r| r.get(0))
            .unwrap();
        assert_eq!(waiting, 1);
        let (first, second) = if pc_first { (&mut pc, &mut phone) } else { (&mut phone, &mut pc) };
        settled(first, &shelf);
        settled(second, &shelf);
        settled(first, &shelf);
        assert_same(&mut pc, &mut phone, "a phone with a part of the music");
        let lists = playlists::list(&phone).unwrap();
        let songs: Vec<_> =
            playlists::items(&phone, &lists[0].id, true).unwrap().into_iter().map(|i| i.song_id).collect();
        assert_eq!((lists.len(), songs), (1, vec![Some(song_id(2)), Some(song_id(8))]));
        assert_eq!(playlists::tierlists(&phone).unwrap().len(), 1);
        let plays: i64 = phone
            .conn()
            .query_row("SELECT plays FROM song_totals WHERE song_id = ?1", [song_id(8)], |r| r.get(0))
            .unwrap();
        assert_eq!(plays, 5, "four of 1.x and one since");
    }
}

#[test]
fn an_export_of_a_library_that_syncs_keeps_its_devices_apart() {
    let mut p = Pair::new();
    for _ in 0..2 {
        later(300_000);
        play(&mut p.a, 1, 180_000, EndReason::Finished, StartReason::Auto);
        play(&mut p.b, 1, 180_000, EndReason::Finished, StartReason::Auto);
        later(300_000);
        play(&mut p.b, 2, 8_000, EndReason::UserNext, StartReason::Auto);
    }
    p.meet();
    // Somebody outside takes the statistics of both: the same history twice.
    let mut other = library(0..10);
    bring_stats(&p.a, &mut other);
    let of = |db: &Db| {
        let sql = "SELECT song_id || ' ' || plays || ' ' || full || ' ' || skips FROM song_totals ORDER BY song_id";
        facts::rows(db.conn(), sql, |r| r.get::<_, String>(0)).unwrap()
    };
    assert_eq!(of(&other), of(&p.a));
    let sources =
        facts::rows(other.conn(), "SELECT DISTINCT source_id FROM legacy_daily", |r| r.get::<_, String>(0)).unwrap();
    assert_eq!(sources.len(), 2);
    bring_stats(&p.b, &mut other);
    assert_eq!(of(&other), of(&p.a), "not counted again");
    // And one that takes part needs none of it.
    let before = of(&p.a);
    bring_stats(&p.b, &mut p.a);
    assert_eq!(of(&p.a), before);
}

#[test]
fn playlists_made_apart_by_one_name_are_one() {
    let mut p = Pair::new();
    let of = |ns: &[usize]| ns.iter().map(|n| (song_id(*n), None)).collect::<Vec<_>>();
    let on_a = playlists::create(&p.a, "Road").unwrap();
    playlists::add(&mut p.a, &on_a, &of(&[1, 2, 3]), None).unwrap();
    later(1_000);
    let on_b = playlists::create(&p.b, "road").unwrap();
    playlists::add(&mut p.b, &on_b, &of(&[2, 4]), None).unwrap();
    playlists::set_shared_setting(&p.b, PINNED, &json!([on_b, "Favorites"])).unwrap();
    p.meet();
    let list = playlists::list(&p.b).unwrap();
    assert_eq!(list.len(), 1);
    assert_eq!(list[0].id, on_a);
    let songs = playlists::items(&p.b, &on_a, true).unwrap();
    let ids: Vec<_> = songs.iter().map(|i| i.song_id.clone().unwrap()).collect();
    assert_eq!(ids.len(), 4, "every song of both, once");
    assert_eq!(
        playlists::shared_setting(&p.a, PINNED).unwrap(),
        Some(json!([on_a, "Favorites"])),
        "pinned by its new id"
    );
    // What a desktop has in its sidebar is its own.
    let preferences = playlists::shared_setting(&p.a, "preferences").unwrap();
    assert!(preferences.is_none_or(|p| p.get("pinnedPlaylists").is_none()));
}

/// An M3U8 brought into the phone notes the tags of every song, a playlist of 1.x has none.
#[test]
fn a_song_whose_entries_differ_in_the_noted_tags_alone_is_one() {
    let mut p = Pair::new();
    let noted = |n: usize| (song_id(n), Some(tags(n).signature()));
    let plain = |n: usize| (song_id(n), None);
    let on_a = playlists::create(&p.a, "Road").unwrap();
    playlists::add(&mut p.a, &on_a, &[plain(1), plain(2), plain(3), plain(3)], None).unwrap();
    later(1_000);
    let on_b = playlists::create(&p.b, "Road").unwrap();
    playlists::add(&mut p.b, &on_b, &[noted(3), noted(1), noted(4)], None).unwrap();
    p.meet();
    let songs = |db: &Db| -> Vec<String> {
        playlists::items(db, &on_a, true).unwrap().into_iter().map(|i| i.song_id.unwrap()).collect()
    };
    let mut both = songs(&p.a);
    assert_eq!(both, songs(&p.b));
    both.sort();
    assert_eq!(both, [1, 2, 3, 3, 4].map(song_id), "twice only where one of them had it twice");
    // The same song put into a shared playlist on both, once with its tags noted.
    playlists::add(&mut p.a, &on_a, &[plain(5)], None).unwrap();
    playlists::add(&mut p.b, &on_a, &[noted(5)], None).unwrap();
    p.meet();
    assert_eq!(songs(&p.a).iter().filter(|s| **s == song_id(5)).count(), 1);
}

use crate::playlists::PINNED;

#[test]
fn a_playlist_deleted_here_and_changed_there_stays() {
    let mut p = Pair::new();
    let id = playlists::create(&p.a, "Road").unwrap();
    let quiet = playlists::create(&p.a, "Quiet").unwrap();
    p.meet();
    playlists::delete(&p.a, &id).unwrap();
    playlists::delete(&p.a, &quiet).unwrap();
    later(5);
    playlists::add(&mut p.b, &id, &[(song_id(4), None)], None).unwrap();
    p.meet();
    let names: Vec<_> = playlists::list(&p.a).unwrap().into_iter().map(|l| (l.name, l.song_count)).collect();
    assert_eq!(names, [("Road".to_owned(), 1)]);
}

#[test]
fn words_the_user_wrote_are_not_lost_to_found_ones() {
    let mut p = Pair::new();
    let song = song_id(1);
    lyrics::save(&p.a, &song, "mine", "user").unwrap();
    later(5_000);
    lyrics::save(&p.b, &song, "[00:01.00]found", "lrclib").unwrap();
    p.meet();
    assert_eq!(lyrics::stored(&p.b, &song).unwrap().unwrap().0, "mine");
    // The same with the user's words coming second.
    let song = song_id(2);
    later(5_000);
    lyrics::save(&p.b, &song, "written", "user").unwrap();
    later(5_000);
    lyrics::save(&p.a, &song, "[00:01.00]found", "lrclib").unwrap();
    p.meet();
    assert_eq!(lyrics::stored(&p.a, &song).unwrap().unwrap().0, "written");
    // Removed is removed, and what is found afterwards is taken.
    lyrics::remove(&p.a, &song).unwrap();
    p.meet();
    assert!(lyrics::stored(&p.b, &song).unwrap().is_none());
    later(5_000);
    lyrics::save(&p.b, &song, "again", "lrclib").unwrap();
    p.meet();
    assert_eq!(lyrics::stored(&p.a, &song).unwrap().unwrap().0, "again");
}

#[test]
fn a_clock_that_is_late_does_not_undo_what_was_done_later() {
    let mut p = Pair::new();
    let song = song_id(1);
    playlists::set_favorite(&p.a, &song, true).unwrap();
    p.meet();
    // Two years behind, and yet after it.
    set_thread_now(Some(START - 700 * DAY));
    playlists::set_favorite(&p.b, &song, false).unwrap();
    set_thread_now(Some(START + 1_000));
    p.meet();
    assert!(playlists::favorites(&p.a).unwrap().is_empty());
}

#[test]
fn versions_keep_their_plays_and_places() {
    let mut p = Pair::new();
    // The first version of each device has the same row number.
    let (on_a, on_b) = (
        versions::create(&p.a, &song_id(1), &version_named("Slowed")).unwrap(),
        versions::create(&p.b, &song_id(2), &version_named("Fast")).unwrap(),
    );
    assert_eq!(on_a, on_b);
    let list = playlists::create(&p.a, "Night").unwrap();
    playlists::add(&mut p.a, &list, &[(song_id(1), Some(versions::hint(on_a)))], None).unwrap();
    let event = play(&mut p.a, 1, 180_000, EndReason::Finished, StartReason::Auto);
    versions::mark_play(&p.a, &event, on_a).unwrap();
    p.meet();
    let item = playlists::items(&p.b, &list, true).unwrap().remove(0);
    let there = versions::get(&p.b, item.version_id.unwrap()).unwrap().unwrap();
    assert_eq!((there.name.as_str(), there.song_id), ("Slowed", song_id(1)));
    versions::remove(&p.b, there.id).unwrap();
    p.meet();
    assert!(versions::get(&p.a, on_a).unwrap().is_none());
    assert!(playlists::items(&p.a, &list, true).unwrap().is_empty());
}

#[test]
fn a_library_back_from_an_older_copy_goes_on_under_a_new_name() {
    let mut p = Pair::new();
    for n in 0..3 {
        later(300_000);
        play(&mut p.a, n, 180_000, EndReason::Finished, StartReason::Auto);
    }
    settled(&mut p.a, &p.shelf);
    let old = backup(&p.a);
    let was = p.a.device_id().unwrap();
    later(300_000);
    play(&mut p.a, 5, 180_000, EndReason::Finished, StartReason::Auto);
    settled(&mut p.a, &p.shelf);
    // The disk died; the copy gives its next play the number the storage has for another one.
    p.a = restored(&old);
    later(300_000);
    let event = play(&mut p.a, 6, 180_000, EndReason::Finished, StartReason::Auto);
    assert_eq!(event, format!("{was}:4"));
    assert!(settled(&mut p.a, &p.shelf).is_renamed);
    assert_ne!(p.a.device_id().unwrap(), was);
    p.meet();
    assert_eq!(dump(&mut p.a)["plays"].len(), 5, "what was heard before the copy, after it, and since");
}

#[test]
fn a_profile_copied_to_a_second_pc_becomes_a_second_device() {
    let mut p = Pair::new();
    // Copied before the first sync, with its history.
    let mut a = library(0..10);
    play(&mut a, 1, 180_000, EndReason::Finished, StartReason::Auto);
    let mut b = restored(&backup(&a));
    later(300_000);
    play(&mut a, 2, 180_000, EndReason::Finished, StartReason::Auto);
    later(300_000);
    play(&mut b, 3, 180_000, EndReason::Finished, StartReason::Auto);
    (p.a, p.b) = (a, b);
    p.meet();
    assert_ne!(p.a.device_id().unwrap(), p.b.device_id().unwrap());
    assert_eq!(dump(&mut p.a)["plays"].len(), 3, "the shared play is one");
}

#[test]
fn a_month_that_is_over_becomes_one_file() {
    let mut p = Pair::new();
    for n in 0..4 {
        later(300_000);
        play(&mut p.a, n, 180_000, EndReason::Finished, StartReason::Auto);
        settled(&mut p.a, &p.shelf);
    }
    settled(&mut p.b, &p.shelf);
    later(40 * DAY);
    play(&mut p.a, 5, 180_000, EndReason::Finished, StartReason::Auto);
    settled(&mut p.a, &p.shelf);
    let me = p.a.device_id().unwrap();
    let files: Vec<String> = p
        .shelf
        .borrow()
        .states
        .last()
        .unwrap()
        .keys()
        .filter(|f| f.contains(&format!("facts/{me}")))
        .cloned()
        .collect();
    assert_eq!(files.len(), 2, "{files:?}");
    p.meet();
    let mut third = library([]);
    settled(&mut third, &p.shelf);
    assert_same(&mut p.a, &mut third, "one that only saw the folded file");
}

#[test]
fn a_clock_set_back_writes_into_a_month_that_was_folded() {
    let mut p = Pair::new();
    let mut heard = 0;
    for days in [0, 40, -40, 40] {
        later(days * DAY);
        for n in 0..2 {
            later(300_000);
            play(&mut p.a, n, 180_000, EndReason::Finished, StartReason::Auto);
            settled(&mut p.a, &p.shelf);
            heard += 1;
        }
    }
    let mut new = library([]);
    settled(&mut new, &p.shelf);
    assert_eq!(dump(&mut new)["plays"].len(), heard);
    p.meet();
}

/// A push whose connection broke, and which the storage takes a moment later.
struct Late<'a> {
    storage: Shaky,
    waiting: &'a mut Option<Vec<Change>>,
    breaks: bool,
}

impl Storage for Late<'_> {
    fn snapshot(&mut self) -> Result<Snapshot> {
        self.storage.snapshot()
    }

    fn read(&mut self, at: &Snapshot, paths: &[String]) -> Result<Vec<Vec<u8>>> {
        self.storage.read(at, paths)
    }

    fn push(&mut self, onto: &Snapshot, changes: &[Change], message: &str) -> Result<Pushed> {
        if std::mem::take(&mut self.breaks) {
            *self.waiting = Some(changes.to_vec());
            return Err(Trouble::Away("the connection is gone".into()).into());
        }
        if let Some(late) = self.waiting.take() {
            self.storage.push(onto, &late, message)?;
        }
        self.storage.push(onto, changes, message)
    }
}

#[test]
fn a_push_that_arrives_late_is_still_this_device() {
    let mut p = Pair::new();
    play(&mut p.a, 1, 180_000, EndReason::Finished, StartReason::Auto);
    // The first duel and the first play have one number.
    elo::submit(&mut p.a, &song_id(1), &song_id(2), elo::Winner::A).unwrap();
    let (me, mut waiting) = (p.a.device_id().unwrap(), None);
    let this = Device { name: "Test".into(), kind: "desktop" };
    for breaks in [true, false] {
        let mut storage = Late { storage: Shaky::steady(&p.shelf), waiting: &mut waiting, breaks };
        assert_eq!(sync(|f| f(&mut p.a), &no_pictures(), &mut storage, &this).is_err(), breaks);
    }
    assert_eq!(p.a.device_id().unwrap(), me);
    p.meet();
    assert_eq!(dump(&mut p.b)["plays"].len(), 1);
}

/// The very first push makes the storage. Its answer is lost, and it was taken before the next sync
/// (`true`) or in the middle of it.
#[test]
fn whoever_makes_the_storage_knows_itself_though_the_answer_was_lost() {
    for before_the_next in [true, false] {
        set_thread_now(Some(START));
        let (shelf, mut waiting, mut a) = (Rc::<RefCell<Shelf>>::default(), None, library(0..4));
        play(&mut a, 1, 180_000, EndReason::Finished, StartReason::Auto);
        let me = a.device_id().unwrap();
        let this = Device { name: "Test".into(), kind: "desktop" };
        let mut first = Late { storage: Shaky::steady(&shelf), waiting: &mut waiting, breaks: true };
        sync(|f| f(&mut a), &no_pictures(), &mut first, &this).unwrap_err();
        if before_the_next {
            let mut storage = Shaky::steady(&shelf);
            let onto = storage.snapshot().unwrap();
            storage.push(&onto, &waiting.take().unwrap(), "late").unwrap();
        }
        let mut next = Late { storage: Shaky::steady(&shelf), waiting: &mut waiting, breaks: false };
        assert!(!sync(|f| f(&mut a), &no_pictures(), &mut next, &this).unwrap().is_renamed);
        assert_eq!(a.device_id().unwrap(), me);
        let mut b = library([]);
        settled(&mut b, &shelf);
        assert_eq!(devices(&b).unwrap().len(), 1, "one device wrote here");
        assert_eq!(dump(&mut b)["plays"].len(), 1);
    }
}

#[test]
fn the_picture_of_a_playlist_comes_along() {
    let mut p = Pair::new();
    let this = Device { name: "Test".into(), kind: "desktop" };
    let folder = std::env::temp_dir().join(format!("nemora-pictures-{}", crate::ids::random()));
    let [at_a, at_b] = ["a", "b"].map(|name| CoverStore::new(folder.join(name)));
    let picture = |shade: u8| {
        let mut png = std::io::Cursor::new(Vec::new());
        image::RgbImage::from_pixel(700, 700, image::Rgb([shade; 3]))
            .write_to(&mut png, image::ImageFormat::Png)
            .unwrap();
        png.into_inner()
    };
    let cover = |db: &Db, id: &str| -> Option<String> {
        db.conn().query_row("SELECT cover_hash FROM playlists WHERE playlist_id = ?1", [id], |r| r.get(0)).unwrap()
    };
    let sync = |db: &mut Db, covers: &CoverStore| sync(|f| f(db), covers, &mut Shaky::steady(&p.shelf), &this).unwrap();

    // A list that was there before anybody could send a picture.
    let list = playlists::create(&p.a, "Road").unwrap();
    let first = playlists::set_custom_cover(&p.a, &at_a, &list, &picture(10)).unwrap();
    sync(&mut p.a, &no_pictures());
    sync(&mut p.b, &at_b);
    assert_eq!(cover(&p.b, &list), None);
    assert!(sync(&mut p.b, &at_b).went.is_empty(), "a picture that is not here is no edit");
    let sent = sync(&mut p.a, &at_a);
    assert!(sent.went.is_empty(), "{sent:?}");
    assert_eq!(sync(&mut p.b, &at_b).came, [("doc".to_owned(), 1)].into());
    assert_eq!(cover(&p.b, &list), Some(first.clone()));
    assert_eq!(at_b.largest(&first), at_a.largest(&first));
    assert!(at_b.has_thumbnails(&first));

    // Another one, chosen on the other side.
    let second = playlists::set_custom_cover(&p.b, &at_b, &list, &picture(200)).unwrap();
    sync(&mut p.b, &at_b);
    assert_eq!(sync(&mut p.a, &at_a).came, [("doc".to_owned(), 1)].into());
    assert_eq!(cover(&p.a, &list), Some(second.clone()));
    assert_eq!(at_a.largest(&second), at_b.largest(&second));
    for (db, covers) in [(&mut p.a, &at_a), (&mut p.b, &at_b)] {
        assert_eq!(sync(db, covers), Report::default(), "all is said");
    }

    // One whose picture a song has brought here before the storage could.
    let third = playlists::set_custom_cover(&p.a, &at_a, &list, &picture(90)).unwrap();
    sync(&mut p.a, &no_pictures());
    sync(&mut p.b, &at_b);
    let song = "INSERT INTO covers (cover_hash, origin, created_at) VALUES (?1, 'embedded', 1)";
    p.b.conn().execute(song, [&third]).unwrap();
    assert!(sync(&mut p.b, &at_b).went.is_empty());
    assert_eq!(cover(&p.b, &list), Some(third));
    std::fs::remove_dir_all(folder).unwrap();
}

#[test]
fn what_came_is_told_though_nothing_went() {
    let mut p = Pair::new();
    play(&mut p.a, 1, 180_000, EndReason::Finished, StartReason::Auto);
    settled(&mut p.a, &p.shelf);
    play(&mut p.b, 2, 180_000, EndReason::Finished, StartReason::Auto);
    let (mut waiting, mut report) = (None, Report::default());
    let this = Device { name: "Test".into(), kind: "desktop" };
    let mut storage = Late { storage: Shaky::steady(&p.shelf), waiting: &mut waiting, breaks: true };
    assert!(sync_into(|f| f(&mut p.b), &no_pictures(), &mut storage, &this, &mut report).is_err());
    assert_eq!((report.came["play"], report.went.len()), (1, 0));
}

#[test]
fn a_repository_of_something_else_and_a_newer_storage_are_left_alone() {
    let mut db = library(0..2);
    let shelf = |files: &[(&str, &str)]| {
        let files = files.iter().map(|(p, t)| ((*p).to_owned(), t.as_bytes().to_vec())).collect();
        Rc::new(RefCell::new(Shelf { states: vec![files] }))
    };
    let other = shelf(&[("src/main.rs", "fn main() {}")]);
    assert!(matches!(sync_with(&mut db, &mut Shaky::steady(&other)), Err(SyncError::NotOurs)));
    let newer = shelf(&[("vault.json", r#"{"nemora":"vault","id":"x","format":9,"needs":9}"#)]);
    assert!(matches!(sync_with(&mut db, &mut Shaky::steady(&newer)), Err(SyncError::TooNew)));
    let fresh = shelf(&[("README.md", "# my music")]);
    settled(&mut db, &fresh);
    assert_eq!(fresh.borrow().states.last().unwrap()["README.md"], b"# my music");
}

#[test]
fn a_storage_put_back_or_begun_anew_gets_everything_again() {
    let mut p = Pair::new();
    let id = playlists::create(&p.a, "Road").unwrap();
    play(&mut p.a, 1, 180_000, EndReason::Finished, StartReason::Auto);
    p.meet();
    p.shelf.borrow_mut().states.truncate(1);
    assert!(matches!(sync_with(&mut p.a, &mut Shaky::steady(&p.shelf)), Err(SyncError::Behind)));
    assert_eq!(playlists::list(&p.a).unwrap().len(), 1, "an old answer deletes nothing");
    later(2 * 3_600_000);
    settled(&mut p.a, &p.shelf);
    sync_with(&mut p.b, &mut Shaky::steady(&p.shelf)).ok();
    later(2 * 3_600_000);
    p.meet();
    assert_eq!(playlists::list(&p.b).unwrap()[0].id, id);
    p.shelf = Rc::default();
    p.meet();
    let mut third = library([]);
    settled(&mut third, &p.shelf);
    assert_same(&mut p.a, &mut third, "a new device of the new storage");
}

// ----- everything at once ------------------------------------------------------------------------

/// The whole database, to go back to.
fn backup(db: &Db) -> Vec<u8> {
    db.conn().serialize("main").unwrap().to_vec()
}

fn restored(bytes: &[u8]) -> Db {
    let mut db = Db::open_in_memory().unwrap();
    db.conn_mut().deserialize_read_exact("main", bytes, bytes.len(), false).unwrap();
    db
}

struct Player {
    db: Db,
    /// Its clock against the right one.
    off: i64,
    copy: Option<Vec<u8>>,
}

fn started(db: &Db) -> BTreeSet<(i64, String)> {
    let mut stmt = db.conn().prepare("SELECT started_at, song_id FROM play_events").unwrap();
    stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?))).unwrap().collect::<rusqlite::Result<_>>().unwrap()
}

fn started_in(shelf: &Shelf) -> BTreeSet<(i64, String)> {
    let files = shelf.states.last().into_iter().flatten().filter(|(p, _)| p.starts_with("facts/"));
    files
        .flat_map(|(p, b)| parse_facts(p, b).unwrap().0)
        .filter_map(|r| if let Record::Play(p) = r { Some((p.start, p.song)) } else { None })
        .collect()
}

/// The lines the last four syncs put into the storage.
fn last_said(shelf: &Shelf) -> String {
    let lines = |files: &Files, path: &String| -> BTreeSet<String> {
        let text = files.get(path).map(|b| String::from_utf8_lossy(b).into_owned()).unwrap_or_default();
        text.lines().map(str::to_owned).collect()
    };
    let mut out = String::new();
    for n in shelf.states.len().saturating_sub(4).max(1)..shelf.states.len() {
        let (was, now) = (&shelf.states[n - 1], &shelf.states[n]);
        for path in now.keys().filter(|p| !p.starts_with("devices/") && *p != VAULT) {
            for (sign, a, b) in [('-', was, now), ('+', now, was)] {
                for line in lines(a, path).difference(&lines(b, path)) {
                    out.push_str(&format!("{n} {path} {sign} {line}\n"));
                }
            }
        }
    }
    out
}

fn do_something(player: &mut Player, random: &mut Random, songs: usize) {
    let db = &mut player.db;
    let n = random.below(songs as u64) as usize;
    let (song, other) = (song_id(n), song_id(random.below(songs as u64) as usize));
    // Only what this device knows: its files, or songs it was told of.
    let knows =
        |db: &Db, id: &str| db.conn().prepare("SELECT 1 FROM tracks WHERE song_id = ?1").unwrap().exists([id]).unwrap();
    if !knows(db, &song) || !knows(db, &other) {
        return;
    }
    let lists: Vec<String> = playlists::list(db).unwrap().into_iter().map(|l| l.id).collect();
    let list = random.pick(&lists).cloned();
    let all_versions: Vec<versions::Version> = {
        let mut all: Vec<_> = versions::by_song(db).unwrap().into_values().flatten().collect();
        all.sort_by_key(|v| v.id);
        all
    };
    let version = random.pick(&all_versions).cloned();
    match random.below(25) {
        0..=5 => {
            let (heard, end) = match random.below(3) {
                0 => (180_000, EndReason::Finished),
                1 => (8_000, EndReason::UserNext),
                _ => (70_000, EndReason::AppClosed),
            };
            let start = if random.below(2) == 0 { StartReason::Auto } else { StartReason::UserSelected };
            let event = play(db, n, heard, end, start);
            if let Some(v) = version.filter(|v| v.song_id == song) {
                versions::mark_play(db, &event, v.id).unwrap();
            }
        }
        6 if song != other => {
            let winner = [elo::Winner::A, elo::Winner::B, elo::Winner::Draw][random.below(3) as usize];
            elo::submit(db, &song, &other, winner).unwrap();
        }
        7 => guessr::record_round(db, &song, (random.below(2) == 0).then_some(2), false, None).unwrap(),
        8 | 9 => playlists::set_favorite(db, &song, random.below(3) > 0).unwrap(),
        10 => playlists::set_blacklisted(db, &song, random.below(2) == 0).unwrap(),
        11 => {
            let edited = random.below(3) == 0;
            let text = format!("words {}", random.below(1000));
            lyrics::save(db, &song, &text, if edited { "user" } else { "lrclib" }).unwrap();
        }
        12 => {
            lyrics::remove(db, &song).unwrap();
        }
        13 => {
            playlists::create(db, &format!("List {}", random.below(6))).unwrap();
        }
        14 | 15 => {
            if let Some(list) = list {
                let hint = version.filter(|v| v.song_id == song).map(|v| versions::hint(v.id));
                playlists::add(db, &list, &[(song, hint)], Some(random.below(5) as usize)).unwrap();
            }
        }
        16 => {
            if let Some(list) = list {
                match random.below(5) {
                    0 => playlists::remove(db, &list, &[0, 2]).unwrap(),
                    1 => playlists::move_item(db, &list, 0, 3).unwrap(),
                    2 => playlists::rename(db, &list, &format!("Named {}", random.below(50))).unwrap(),
                    3 => playlists::set_pinned(db, &list, Some(random.below(4) as i64)).unwrap(),
                    _ => playlists::delete(db, &list).unwrap(),
                }
            }
        }
        17 | 18 => {
            let mut lists = playlists::tierlists(db).unwrap();
            if lists.len() < 2 && random.below(3) == 0 {
                let tiers =
                    json!([{ "tierId": "s", "name": "S", "items": [] }, { "tierId": "b", "name": "B", "items": [] }]);
                let name = format!("Tiers {}", random.below(100));
                playlists::save_tierlist(db, None, &json!({ "name": name, "tiers": tiers })).unwrap();
            } else if !lists.is_empty() {
                let i = random.below(lists.len() as u64) as usize;
                let (id, mut doc) = lists.swap_remove(i);
                if random.below(12) == 0 {
                    playlists::delete_tierlist(db, &id).unwrap();
                    return;
                }
                for tier in doc["tiers"].as_array_mut().unwrap() {
                    tier["items"].as_array_mut().unwrap().retain(|s| *s != json!(song));
                }
                let t = random.below(3) as usize;
                if let Some(tier) = doc["tiers"].get_mut(t) {
                    let items = tier["items"].as_array_mut().unwrap();
                    items.insert(random.below(items.len() as u64 + 1) as usize, json!(song));
                }
                playlists::save_tierlist(db, Some(&id), &doc).unwrap();
            }
        }
        19 => match (random.below(4), version) {
            (0, Some(v)) => versions::remove(db, v.id).unwrap(),
            (1, Some(v)) => versions::rename(db, v.id, &format!("V {}", random.below(99))).unwrap(),
            _ => {
                versions::create(db, &song, &version_named("New")).unwrap();
            }
        },
        20 => {
            let liked = playlists::shared_setting(db, "artists.liked").unwrap();
            let mut liked = liked.and_then(|v| v.as_array().cloned()).unwrap_or_default();
            let artist = json!(format!("Artist {}", random.below(9)));
            match liked.iter().position(|a| *a == artist) {
                Some(at) => drop(liked.remove(at)),
                None => liked.push(artist),
            }
            playlists::set_shared_setting(db, "artists.liked", &json!(liked)).unwrap();
        }
        21 => {
            // Its pieces went into the storage, or its file is gone.
            let size = random.below(1000);
            let is = json!({ "path": format!("{size}.flac"), "size": size, "hash": "x", "parts": [[format!("audio/{}", song_id(9)), 0, size]] });
            music::note_sent(db, &song, &serde_json::from_value(is).unwrap()).unwrap();
        }
        22 => {
            let sql = "UPDATE track_variants SET present = 1 - present WHERE song_id = ?1
                       AND EXISTS (SELECT 1 FROM locations l WHERE l.variant_id = track_variants.variant_id)";
            db.conn().execute(sql, [&song]).unwrap();
        }
        23 => {
            let songs = [song];
            match random.below(4) {
                0 => music::restore(db, &songs).unwrap(),
                1 => music::empty(db, &songs).unwrap(),
                _ => music::discard(db, &songs).unwrap(),
            }
        }
        _ => crate::features::store(db, &song, 0.5, 0.25, 0.125).unwrap(),
    }
}

/// One listener's months: `seed` decides everything.
fn a_story(seed: u64) {
    const SONGS: usize = 24;
    let mut random = Random(seed);
    let shelf: Rc<RefCell<Shelf>> = Rc::default();
    let mut right = START;
    let mut players: Vec<Player> = (0..3)
        .map(|i| {
            set_thread_now(Some(START));
            // Each has a part of the songs only; device 0 has them all.
            let songs: Vec<usize> = (0..SONGS).filter(|n| i == 0 || n % (i + 1) != 0).collect();
            Player { db: library(songs), off: [0, -90 * DAY, 3 * 3_600_000][i], copy: None }
        })
        .collect();
    let mut heard: BTreeSet<(i64, String)> = BTreeSet::new();
    for _ in 0..260 {
        right += 1 + random.below(DAY as u64 / 3) as i64;
        let i = random.below(players.len() as u64) as usize;
        if random.below(40) == 0 {
            let from = restored(&backup(&players[(i + 1) % 3].db));
            bring_stats(&from, &mut players[i].db);
        }
        let player = &mut players[i];
        set_thread_now(Some(right + player.off));
        match random.below(12) {
            0..=8 => {
                let before = started(&player.db);
                do_something(player, &mut random, SONGS);
                heard.extend(started(&player.db).difference(&before).cloned());
            }
            9 | 10 => {
                let mut storage = Shaky { shelf: Rc::clone(&shelf), random: Random(random.next()), breaks: 7 };
                let _ = sync_with(&mut player.db, &mut storage);
            }
            // A copy is made, or its owner has to go back to it.
            _ => match (&player.copy, random.below(3)) {
                (Some(copy), 0) => {
                    let now = started(&player.db);
                    player.db = restored(copy);
                    let there = started_in(&shelf.borrow());
                    let kept = started(&player.db);
                    let lost = now.into_iter().filter(|p| !there.contains(p) && !kept.contains(p));
                    heard = &heard - &lost.collect();
                    player.copy = None;
                }
                _ => player.copy = Some(backup(&player.db)),
            },
        }
    }
    // Quiet at last: everybody syncs until nobody has anything to say.
    let mut rounds = 0;
    loop {
        let before = shelf.borrow().states.len();
        for player in &mut players {
            right += 2 * 3_600_000;
            set_thread_now(Some(right + player.off));
            let mut storage = Shaky::steady(&shelf);
            match sync_with(&mut player.db, &mut storage) {
                Ok(_) => {}
                Err(e) => panic!("seed {seed}: {e}"),
            }
        }
        rounds += 1;
        if shelf.borrow().states.len() == before {
            break;
        }
        assert!(rounds < 8, "seed {seed}: the devices never agree\n{}", last_said(&shelf.borrow()));
    }
    set_thread_now(Some(right));
    let [first, others @ ..] = players.as_mut_slice() else { unreachable!() };
    for other in others {
        assert_same(&mut first.db, &mut other.db, &format!("seed {seed}"));
    }
    let mut new = library([]);
    settled(&mut new, &shelf);
    assert_same(&mut first.db, &mut new, &format!("seed {seed}, a new device"));
    assert_eq!(started(&first.db), heard, "seed {seed}: every play once");
    assert_eq!(dump(&mut first.db)["plays"].len(), heard.len(), "seed {seed}");
    assert_counted_right(&mut first.db);
    // Everybody's plays and duels came from the storage; what exports had brought of them is gone.
    // A name that never reached the storage (its library went back to a copy first) stays a stranger.
    let left = |sql: &str| facts::rows(first.db.conn(), sql, |r| r.get::<_, String>(0)).unwrap();
    let days = left("SELECT DISTINCT source_id FROM legacy_daily");
    let ratings = left(
        "SELECT substr(key, 16) FROM meta WHERE key LIKE 'import:install:%' AND EXISTS (SELECT 1 FROM elo_baseline)",
    );
    for source in days.iter().chain(&ratings) {
        let is_known = shelf.borrow().states.iter().any(|files| files.contains_key(&device_path(source)));
        assert!(!is_known, "seed {seed}: days or ratings of {source}, a device that syncs");
    }
    set_thread_now(None);
}

#[test]
fn in_the_end_every_library_is_the_same() {
    let seeds: u64 = std::env::var("NEMORA_SYNC_STORIES").ok().and_then(|n| n.parse().ok()).unwrap_or(24);
    let first: u64 = std::env::var("NEMORA_SYNC_FIRST").ok().and_then(|n| n.parse().ok()).unwrap_or(1);
    for seed in first..first + seeds {
        a_story(seed);
    }
}

/// The same through git, on three devices that sync at the same moments over a bad line.
#[test]
fn three_devices_at_once_through_a_repository() {
    const SONGS: usize = 12;
    let server = super::git::tests::Server::new();
    let mut random = Random(7);
    let faults = (0..60).map(|_| match random.below(8) {
        0 => Some(super::git::tests::Fault::NoAnswer),
        1 => Some(super::git::tests::Fault::Status(502)),
        _ => None,
    });
    *server.faults.lock().unwrap() = faults.collect();
    let mut libraries: Vec<(Db, BTreeSet<(i64, String)>)> = std::thread::scope(|scope| {
        let devices: Vec<_> = (0..3u64)
            .map(|i| {
                let mut storage = server.open();
                scope.spawn(move || {
                    let mut random = Random(100 + i);
                    set_thread_now(Some(START + i as i64));
                    let mut player = Player { db: library(0..SONGS), off: 0, copy: None };
                    for _ in 0..7 {
                        for _ in 0..12 {
                            later(1_000_000);
                            do_something(&mut player, &mut random, SONGS);
                        }
                        let _ = sync_with(&mut player.db, &mut storage);
                    }
                    set_thread_now(None);
                    let mine = player.db.device_id().unwrap();
                    let own =
                        facts::rows(player.db.conn(), "SELECT started_at, song_id, device_id FROM play_events", |r| {
                            Ok(((r.get(0)?, r.get(1)?), r.get::<_, String>(2)?))
                        });
                    let own = own.unwrap().into_iter().filter(|(_, by)| *by == mine).map(|(play, _)| play);
                    (own.collect(), player.db)
                })
            })
            .collect();
        devices.into_iter().map(|d| d.join().unwrap()).map(|(heard, db)| (db, heard)).collect()
    });
    server.faults.lock().unwrap().clear();
    set_thread_now(Some(START + 30 * DAY));
    for _ in 0..3 {
        for (db, _) in &mut libraries {
            sync_with(db, &mut server.open()).unwrap();
        }
    }
    let before = server.git(&["rev-parse", "main"]);
    for (db, _) in &mut libraries {
        assert_eq!(sync_with(db, &mut server.open()).unwrap(), Report::default());
    }
    assert_eq!(server.git(&["rev-parse", "main"]), before, "nothing more to say");
    server.git(&["fsck", "--strict"]);
    server.git(&["gc", "-q"]);

    let heard: BTreeSet<_> = libraries.iter().flat_map(|(_, heard)| heard.clone()).collect();
    let [(first, _), others @ ..] = libraries.as_mut_slice() else { unreachable!() };
    for (other, _) in others {
        assert_same(first, other, "through git");
    }
    let mut new = library([]);
    sync_with(&mut new, &mut server.open()).unwrap();
    assert_same(first, &mut new, "a new device through git");
    assert_eq!(started(first), heard, "every play once");
    assert_eq!(dump(first)["plays"].len(), heard.len());
    set_thread_now(None);
}

/// Two made-up libraries through a real server: `NEMORA_SYNC_URL`, a repository for trials that is
/// empty or a storage of an earlier trial, and `NEMORA_SYNC_TOKEN`.
#[test]
#[ignore]
fn two_libraries_meet_on_a_real_server() {
    let of = |name| std::env::var(name).unwrap_or_default();
    let (url, token) = (of("NEMORA_SYNC_URL"), of("NEMORA_SYNC_TOKEN"));
    let mut open = [Git::new(&url, &token), Git::new(&url, &token)];
    let mut libraries = [library(0..24), library(0..24)];
    set_thread_now(Some(START));
    let mut random = Random(1);
    let clock = std::time::Instant::now;
    for round in 0..4 {
        for i in [0, 1, 0] {
            for _ in 0..[200, 10][usize::from(round > 0)] {
                later(1_000_000);
                let mut player = Player { db: std::mem::replace(&mut libraries[i], library([])), off: 0, copy: None };
                do_something(&mut player, &mut random, 24);
                libraries[i] = player.db;
            }
            let start = clock();
            let report = sync_with(&mut libraries[i], &mut open[i]).unwrap();
            let sum = |m: &BTreeMap<String, usize>| m.values().sum::<usize>();
            println!(
                "{round} device {i}: {:?}, came {}, went {}",
                start.elapsed(),
                sum(&report.came),
                sum(&report.went)
            );
        }
    }
    sync_with(&mut libraries[1], &mut open[1]).unwrap();
    sync_with(&mut libraries[0], &mut open[0]).unwrap();
    let start = clock();
    assert_eq!(sync_with(&mut libraries[0], &mut open[0]).unwrap(), Report::default());
    println!("nothing new: {:?}", start.elapsed());
    let [a, b] = &mut libraries;
    assert_same(a, b, "through the server");
    let (mut new, start) = (library([]), clock());
    sync_with(&mut new, &mut Git::new(&url, &token)).unwrap();
    println!("a new device: {:?}", start.elapsed());
    assert_same(a, &mut new, "a new device");

    // Both at once: one is refused and comes again on top.
    for db in [&mut *a, &mut *b] {
        play(db, 1, 180_000, EndReason::Finished, StartReason::Auto);
        later(1_000_000);
    }
    let now = now_ms();
    std::thread::scope(|scope| {
        for (db, storage) in [&mut *a, &mut *b].into_iter().zip(&mut open) {
            scope.spawn(move || {
                set_thread_now(Some(now));
                println!("at once: {:?}", sync_with(db, storage).unwrap().went);
            });
        }
    });
    sync_with(a, &mut open[0]).unwrap();
    sync_with(b, &mut open[1]).unwrap();
    assert_same(a, b, "after both at once");
}

/// A copy of a real profile (`NEMORA_REAL_DB`: migrated in place, so never the profile itself) goes
/// into a storage and comes out of it in an empty library as it was.
#[test]
#[ignore]
fn a_real_profile_goes_through_the_storage() {
    let Ok(path) = std::env::var("NEMORA_REAL_DB") else { return };
    let mut db = Db::open(std::path::Path::new(&path)).unwrap();
    let before = dump(&mut db);
    let shelf: Rc<RefCell<Shelf>> = Rc::default();
    let timed = |what: &str, db: &mut Db| {
        let start = std::time::Instant::now();
        let report = settled(db, &shelf);
        println!("{what}: {:?}, came {:?}, went {:?}", start.elapsed(), report.came, report.went);
    };
    timed("the first device gives everything", &mut db);
    let kept = dump(&mut db);
    // Who has a song is told by giving it.
    for (part, rows) in before.iter().filter(|(part, _)| **part != "who has it") {
        assert!(rows == &kept[part], "{part} changed by giving it");
    }
    let mut new = library([]);
    timed("an empty one takes it", &mut new);
    assert_same(&mut db, &mut new, "a real profile");
    timed("nothing new", &mut db);
    let shelf = shelf.borrow();
    for (path, bytes) in shelf.states.last().unwrap() {
        if bytes.len() > 100_000 || !path.starts_with("docs/") {
            println!("{path}: {} KB", bytes.len() / 1024);
        }
    }
    let documents = shelf.states.last().unwrap().iter().filter(|(p, _)| p.starts_with("docs/"));
    println!("documents: {} KB", documents.map(|(_, b)| b.len()).sum::<usize>() / 1024);
}

/// What somebody with the key to the storage could write by hand.
#[test]
fn lines_no_nemora_would_write_are_left_out_and_the_rest_is_taken() {
    let song = song_id(1);
    let good = format!(r#"{{"t":"heart","song":"{song}","on":true,"at":1780000000000,"by":"x"}}"#);
    let part = format!("audio/{song}");
    let file = |path: &str, size: u64, part: &str, len: u64| {
        format!(
            r#"{{"t":"file","song":"{song}","at":1,"by":"x","is":{{"path":"{path}","size":{size},"hash":"h","parts":[["{part}",0,{len}]]}}}}"#
        )
    };
    let bad = [
        // Nobody could ever take this heart back.
        format!(r#"{{"t":"heart","song":"{song}","on":true,"at":{},"by":"x"}}"#, i64::MAX),
        r#"{"t":"heart","song":"../../autostart","on":true,"at":1,"by":"x"}"#.to_owned(),
        // No sum would hold it.
        format!(
            r#"{{"t":"play","id":"x:1","song":"{song}","start":1,"end":2,"zone":0,"heard":{},"ms":1,"furthest":1,"ended":"x"}}"#,
            i64::MAX
        ),
        format!(
            r#"{{"t":"version","id":"v","at":1,"by":"x","is":{{"song":"{song}","name":"n","semitones":1e300,"keep_pitch":false,"reverb":0.0,"size":"hall","created":1}}}}"#
        ),
        format!(
            r#"{{"t":"lyrics","song":"{song}","at":1,"by":"x","is":{{"text":"{}","source":"x"}}}}"#,
            "a".repeat(5 << 20)
        ),
        file("Song.exe", 5, &part, 5),
        file("Song.mp3.lnk", 5, &part, 5),
        file("Song", 5, &part, 5),
        file(".mp3", 5, &part, 5),
        file("Song.mp3", 5, &part, 6),
        file("Song.mp3", u64::MAX, &part, u64::MAX),
        file("Song.mp3", 5, "audio/../../x", 5),
        file("Song.mp3", 300 << 20, &format!("tags/{song}"), 300 << 20),
        file(
            &"a/".repeat(100).replace("a/a", "a/b").chars().chain("Song.mp3".chars()).collect::<String>(),
            5,
            &part,
            5,
        ),
    ];
    let text = |lines: &[String]| format!("{}{}\n", first_line("x"), lines.join("\n")).into_bytes();
    for bad in &bad {
        let (records, left_out) = parse_facts("facts/x", &text(&[bad.clone(), good.clone()])).unwrap();
        assert_eq!((records.len(), left_out), (1, 1), "{}", &bad[..bad.len().min(200)]);
    }
    let fine = file("Folder/Song.MP3", 5, &part, 5);
    assert_eq!(parse_facts("facts/x", &text(&[good, fine])).unwrap().1, 0);
}
