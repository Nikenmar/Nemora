//! Devices with real folders and real songs (short noise in WAV files) that share a repository.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use super::*;
use crate::covers::CoverStore;
use crate::db::now_ms;
use crate::playlists;
use crate::sync::git::tests::Server;
use crate::sync::{Device, Git, GitMusic, Report, SyncError, sync};
use crate::tags::{TagEdit, write_tags};

struct Player {
    db: RefCell<Db>,
    root: PathBuf,
    data: Git,
    music: GitMusic,
    this: Device,
}

fn yes(_: u64) -> bool {
    true
}

impl Player {
    fn new(server: &Server, name: &str) -> Self {
        let root = server.folder.join(name);
        std::fs::create_dir_all(root.join("Music")).unwrap();
        let db = Db::open_in_memory().unwrap();
        crate::settings::add_music_folder(&db, &root.join("Music")).unwrap();
        Self {
            db: RefCell::new(db),
            root,
            data: server.open(),
            music: GitMusic::new(&server.url, "secret"),
            this: Device { name: name.into(), kind: "desktop" },
        }
    }

    fn at(&self, path: &str) -> PathBuf {
        self.root.join("Music").join(path)
    }

    /// A song that sounds of `seed`, with these tags.
    fn has(&self, path: &str, seed: u32, title: &str) {
        let file = self.at(path);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        wav(&file, seed);
        tag(&file, title);
    }

    fn scan(&self) {
        let mut db = self.db.borrow_mut();
        crate::scan::scan_folders(&mut db, &CoverStore::new(self.root.join("covers")), &[self.root.join("Music")])
            .unwrap();
    }

    fn sync(&mut self) -> Report {
        sync(|f| f(&mut self.db.borrow_mut()), &CoverStore::new(self.root.join("covers")), &mut self.data, &self.this)
            .unwrap()
    }

    fn standing(&self) -> Standing {
        self.scan();
        look_at_files(&|f| f(&mut self.db.borrow_mut()), &mut yes).unwrap();
        standing(&mut self.db.borrow_mut()).unwrap()
    }

    /// The storage is met first: what is known of another one is forgotten then.
    fn send(&mut self, budget: u64) -> Carried {
        let songs = self.standing().to_send;
        self.sync();
        send(&|f| f(&mut self.db.borrow_mut()), &mut self.music, &songs, &self.this, budget, &mut yes).unwrap()
    }

    fn take(&mut self, songs: &[Away], watch: Watch) -> Result<Carried> {
        let folder = PlainFolder::new(self.root.join("Music"));
        take(&|f| f(&mut self.db.borrow_mut()), &mut self.music, songs, &folder, watch)
    }

    fn change(&mut self, songs: &[Mine]) -> Carried {
        let replace =
            |file: &Path, make: &mut dyn FnMut(&Path) -> crate::Result<()>| crate::safe_file::change(file, make);
        change(&|f| f(&mut self.db.borrow_mut()), &mut self.music, songs, &replace, &mut yes).unwrap()
    }

    /// Fetches what is wanted; the titles that came.
    fn wants(&mut self, wish: &Wish, since: i64) -> Vec<String> {
        let away = self.standing().away;
        let songs = wanted(&self.db.borrow(), away, wish, since).unwrap();
        let taken = self.take(&songs, &mut yes).unwrap();
        assert_eq!((taken.looked_at, taken.failed), (songs.len(), vec![]));
        self.scan();
        songs.iter().map(|away| self.title(&away.song)).collect()
    }

    fn title(&self, song: &str) -> String {
        let sql = "SELECT title FROM track_variants WHERE song_id = ?1 ORDER BY present DESC";
        self.db.borrow().conn().query_row(sql, [song], |r| r.get(0)).unwrap()
    }

    fn song(&self, title: &str) -> String {
        let sql = "SELECT song_id FROM track_variants WHERE title = ?1";
        self.db.borrow().conn().query_row(sql, [title], |r| r.get(0)).unwrap()
    }

    fn files(&self) -> BTreeMap<String, Vec<u8>> {
        fn walk(folder: &Path, out: &mut Vec<PathBuf>) {
            for entry in std::fs::read_dir(folder).unwrap() {
                let path = entry.unwrap().path();
                if path.is_dir() { walk(&path, out) } else { out.push(path) }
            }
        }
        let (root, mut files) = (self.root.join("Music"), Vec::new());
        walk(&root, &mut files);
        let name = |path: &Path| path.strip_prefix(&root).unwrap().to_string_lossy().replace('\\', "/");
        files.iter().map(|path| (name(path), std::fs::read(path).unwrap())).collect()
    }
}

/// Three seconds of noise.
fn wav(path: &Path, seed: u32) {
    const LEN: u32 = 44_100 * 2 * 3;
    let mut bytes = b"RIFF".to_vec();
    bytes.extend((36 + LEN).to_le_bytes());
    bytes.extend(b"WAVEfmt \x10\0\0\0\x01\0\x01\0");
    bytes.extend(44_100u32.to_le_bytes());
    bytes.extend(88_200u32.to_le_bytes());
    bytes.extend(b"\x02\0\x10\0data");
    bytes.extend(LEN.to_le_bytes());
    let mut noise = seed.wrapping_mul(2_654_435_761) | 1;
    for _ in 0..LEN / 2 {
        noise ^= noise << 13;
        noise ^= noise >> 17;
        noise ^= noise << 5;
        bytes.extend((noise as u16).to_le_bytes());
    }
    std::fs::write(path, bytes).unwrap();
}

fn tag(path: &Path, title: &str) {
    let edit = TagEdit { title: title.into(), artists: vec!["Somebody".into()], ..TagEdit::default() };
    write_tags(path, &edit).unwrap();
}

/// The file was changed so many minutes from now.
fn later(path: &Path, minutes: i64) {
    let at = std::time::UNIX_EPOCH + std::time::Duration::from_millis((now_ms() + minutes * 60_000) as u64);
    std::fs::File::options().write(true).open(path).unwrap().set_modified(at).unwrap();
}

fn names(songs: &[Mine]) -> Vec<&str> {
    songs.iter().map(|mine| mine.name.as_str()).collect()
}

#[test]
fn music_goes_from_one_device_to_the_other_and_back() {
    let server = Server::new();
    let (mut pc, mut phone) = (Player::new(&server, "PC"), Player::new(&server, "Phone"));
    pc.has("One.wav", 1, "One");
    pc.has("Album/Two.wav", 2, "Two");
    phone.has("Three.wav", 3, "Three");
    pc.scan();
    pc.sync();
    assert_eq!(names(&pc.standing().to_send).len(), 2);
    let sent = pc.send(u64::MAX);
    assert_eq!((sent.looked_at, sent.songs, sent.failed), (2, 2, vec![]));
    assert_eq!(pc.standing(), Standing { same: 2, ..Standing::default() });
    assert_eq!(pc.sync().went, BTreeMap::from([("file".to_owned(), 2)]));

    phone.scan();
    let report = phone.sync();
    assert_eq!(report.came["file"], 2);
    assert_eq!(phone.standing().away.len(), 2);
    assert_eq!(phone.wants(&Wish::All, 0).len(), 2);
    assert_eq!(phone.standing().same, 2);
    assert_eq!(phone.send(u64::MAX).songs, 1);
    phone.sync();

    pc.sync();
    assert_eq!(pc.wants(&Wish::All, 0), ["Three"]);
    let all = pc.files();
    assert_eq!(all, phone.files());
    assert_eq!(all.keys().collect::<Vec<_>>(), ["Album/Two.wav", "One.wav", "Three.wav"]);
    for player in [&pc, &phone] {
        assert_eq!(player.standing(), Standing { same: 3, ..Standing::default() });
    }
    server.git(&["fsck", "--strict", "--full"]);
    let log = server.git(&["log", "--format=%B", "--all"]);
    assert!(log.contains("PC: 2 songs") && log.contains("Somebody - Three"), "{log}");
}

#[test]
fn a_song_both_have_is_not_carried_and_other_tags_wait_for_the_user() {
    let server = Server::new();
    let (mut pc, mut phone) = (Player::new(&server, "PC"), Player::new(&server, "Phone"));
    pc.has("One.wav", 1, "One");
    pc.has("Two.wav", 2, "Two");
    std::fs::copy(pc.at("One.wav"), phone.at("Elsewhere.wav")).unwrap();
    phone.has("Two.wav", 2, "Two, as the phone has it");
    pc.scan();
    pc.send(u64::MAX);
    pc.sync();
    phone.scan();
    phone.sync();
    let there = phone.standing();
    assert_eq!((there.same, there.different.len()), (1, 1));
    assert!(there.to_send.is_empty() && there.away.is_empty() && there.to_change.is_empty());

    settle(&mut phone.db.borrow_mut(), &there.different, true).unwrap();
    assert_eq!(names(&phone.standing().to_send), ["Somebody - Two, as the phone has it"]);
    phone.db.borrow().conn().execute("UPDATE sync_music SET agreed = NULL", []).unwrap();
    settle(&mut phone.db.borrow_mut(), &there.different, false).unwrap();
    let theirs = phone.standing().to_change;
    assert_eq!(phone.change(&theirs).songs, 1);
    assert_eq!(phone.files()["Two.wav"], pc.files()["Two.wav"]);
    assert_eq!(phone.standing().same, 2);
}

#[test]
fn edited_tags_are_sent_without_the_sound() {
    let server = Server::new();
    let (mut pc, mut phone) = (Player::new(&server, "PC"), Player::new(&server, "Phone"));
    pc.has("One.wav", 1, "One");
    pc.send(u64::MAX);
    pc.sync();
    phone.sync();
    phone.wants(&Wish::All, 0);
    phone.standing();

    tag(&pc.at("One.wav"), "One, corrected");
    later(&pc.at("One.wav"), 1);
    assert_eq!(names(&pc.standing().to_send), ["Somebody - One, corrected"]);
    let sent = pc.send(u64::MAX);
    assert!(sent.songs == 1 && sent.bytes < 2000, "{sent:?}");
    pc.sync();
    phone.sync();
    let there = phone.standing();
    assert_eq!(names(&there.to_change), ["Somebody - One"]);
    assert!(there.to_send.is_empty() && there.different.is_empty());
    let changed = phone.change(&there.to_change);
    assert_eq!((changed.songs, changed.failed), (1, vec![]));
    assert_eq!(phone.files(), pc.files());
    assert_eq!(phone.standing(), Standing { same: 1, ..Standing::default() });

    // Another edit, and one here before it came.
    tag(&pc.at("One.wav"), "One, once more");
    later(&pc.at("One.wav"), 2);
    pc.send(u64::MAX);
    pc.sync();
    phone.sync();

    // Both changed it: the later one is right.
    tag(&phone.at("One.wav"), "One of the phone");
    later(&phone.at("One.wav"), 5);
    assert_eq!(names(&phone.standing().to_send), ["Somebody - One of the phone"]);
    later(&phone.at("One.wav"), -5);
    let theirs = phone.standing().to_change;
    assert_eq!(names(&theirs), ["Somebody - One of the phone"]);
    // Changed again since it was looked at: it is left alone.
    tag(&phone.at("One.wav"), "One, just now");
    let changed = phone.change(&theirs);
    assert_eq!((changed.looked_at, changed.songs, changed.failed.len()), (1, 0, 1));
    assert_eq!(phone.files().len(), 1);
}

#[test]
fn a_device_gets_what_it_wants_and_what_was_deleted_stays_deleted() {
    let server = Server::new();
    let (mut pc, mut phone) = (Player::new(&server, "PC"), Player::new(&server, "Phone"));
    for (n, title) in ["One", "Two", "Three", "Four"].into_iter().enumerate() {
        pc.has(&format!("{title}.wav"), n as u32 + 1, title);
    }
    pc.scan();
    playlists::set_favorite(&pc.db.borrow(), &pc.song("Two"), true).unwrap();
    let road = playlists::create(&pc.db.borrow(), "Road").unwrap();
    let three = pc.song("Three");
    playlists::add(&mut pc.db.borrow_mut(), &road, &[(three, None)], None).unwrap();
    // The favorites first.
    assert_eq!(names(&pc.standing().to_send)[0], "Somebody - Two");
    pc.send(u64::MAX);
    pc.sync();
    phone.sync();

    assert_eq!(phone.wants(&Wish::Nothing, 0), [""; 0]);
    assert_eq!(phone.wants(&Wish::Some { favorites: true, playlists: vec![] }, 0), ["Two"]);
    assert_eq!(phone.wants(&Wish::Some { favorites: true, playlists: vec![road] }, 0), ["Three"]);
    phone.sync();
    let before = now_ms() - 1;
    std::thread::sleep(std::time::Duration::from_millis(5));
    std::fs::remove_file(phone.at("Two.wav")).unwrap();
    let mut rest = phone.wants(&Wish::All, before);
    rest.sort();
    assert_eq!(rest, ["Four", "One"]);
    phone.sync();
    // Known by the storage too, should the folder be taken out of the library.
    phone.db.borrow().conn().execute("DELETE FROM locations WHERE missing_since > 0", []).unwrap();
    assert_eq!(phone.wants(&Wish::All, before), [""; 0]);
    // Wished for anew, it comes back, also when the storage hears only after the wish that it was gone.
    assert_eq!(phone.wants(&Wish::All, now_ms()), ["Two"]);
    phone.sync();
    std::fs::remove_file(phone.at("Two.wav")).unwrap();
    phone.scan();
    std::thread::sleep(std::time::Duration::from_millis(5));
    let wished_at = now_ms();
    std::thread::sleep(std::time::Duration::from_millis(5));
    phone.sync();
    assert_eq!(phone.wants(&Wish::All, wished_at), ["Two"]);
}

#[test]
fn small_batches_come_to_the_same_and_a_break_leaves_no_file() {
    let server = Server::new();
    let (mut pc, mut phone) = (Player::new(&server, "PC"), Player::new(&server, "Phone"));
    for n in 1..=5 {
        pc.has(&format!("{n}.wav"), n, &format!("Song {n}"));
    }
    std::fs::write(pc.at("broken.wav"), b"RIFF").unwrap();
    pc.scan();
    let mut batches = 0;
    while !pc.standing().to_send.is_empty() {
        let sent = pc.send(300_000);
        assert!(sent.songs <= 2 && sent.looked_at == sent.songs, "{sent:?}");
        batches += 1;
    }
    assert_eq!(batches, 3);
    pc.sync();
    phone.sync();
    let away = phone.standing().away;
    assert_eq!(away.len(), 5);
    let mut left = 400_000i64;
    let stopped = phone.take(&away, &mut |n| {
        left -= n as i64;
        left > 0
    });
    assert!(matches!(stopped, Err(SyncError::Stopped)));
    // The first is whole, of the second nothing is left.
    assert_eq!(phone.files().len(), 1);
    assert_eq!(phone.standing().away.len(), 4);
    phone.wants(&Wish::All, 0);
    let mut all = pc.files();
    all.remove("broken.wav");
    assert_eq!(phone.files(), all);
}

#[test]
fn a_song_whose_pieces_are_wrong_does_not_stop_the_others() {
    let server = Server::new();
    let (mut pc, mut phone) = (Player::new(&server, "PC"), Player::new(&server, "Phone"));
    for n in 1..=4 {
        pc.has(&format!("{n}.wav"), n, &format!("Song {n}"));
    }
    pc.send(u64::MAX);
    pc.sync();
    phone.sync();
    let away = phone.standing().away;
    let set = |song: &str, from: &str, to: &str| {
        let sql = "UPDATE sync_music SET recipe = replace(recipe, ?2, ?3) WHERE song_id = ?1";
        assert_eq!(phone.db.borrow().conn().execute(sql, [song, from, to]).unwrap(), 1);
    };
    // A piece that is nowhere, a hash of something else, the file of another song.
    set(&away[0].song, "\"audio/", "\"audio/a");
    set(&away[1].song, "\"hash\":\"", "\"hash\":\"a");
    phone
        .db
        .borrow()
        .conn()
        .execute(
            "UPDATE sync_music SET recipe = (SELECT recipe FROM sync_music WHERE song_id = ?2) WHERE song_id = ?1",
            [&away[2].song, &away[3].song],
        )
        .unwrap();
    let taken = phone.take(&away, &mut yes).unwrap();
    assert_eq!((taken.looked_at, taken.songs), (4, 1));
    assert_eq!(
        taken.failed.iter().map(|(song, _)| song).collect::<Vec<_>>(),
        away[..3].iter().map(|a| &a.song).collect::<Vec<_>>()
    );
    assert_eq!(phone.files().len(), 1);
}

#[test]
fn a_file_that_comes_never_takes_the_place_of_another() {
    let server = Server::new();
    let (mut pc, mut phone) = (Player::new(&server, "PC"), Player::new(&server, "Phone"));
    pc.has("Song.wav", 1, "One");
    phone.has("Song.wav", 2, "Two");
    pc.send(u64::MAX);
    pc.sync();
    phone.scan();
    phone.sync();
    let two = std::fs::read(phone.at("Song.wav")).unwrap();
    phone.wants(&Wish::All, 0);
    let files = phone.files();
    assert_eq!(files["Song.wav"], two);
    assert_eq!(files["Song (2).wav"], std::fs::read(pc.at("Song.wav")).unwrap());

    // It lies there, and the library has not seen it yet.
    phone.db.borrow().conn().execute("DELETE FROM locations WHERE uri LIKE '%(2)%'", []).unwrap();
    let one = Away { song: phone.song("One"), size: 1 };
    let taken = phone.take(&[one], &mut yes).unwrap();
    assert_eq!((taken.songs, taken.bytes, phone.files().len()), (1, 0, 2));
}

#[test]
fn a_song_on_its_way_is_no_song_of_the_library_and_is_swept_when_it_is_left() {
    let server = Server::new();
    let phone = Player::new(&server, "Phone");
    phone.has("Artist/.nemora.wav", 1, "It is only called so");
    wav(&phone.at("sound"), 2);
    let sound = std::fs::read(phone.at("sound")).unwrap();
    for (folder, on_its_way) in [
        (PlainFolder::new(phone.root.join("Music")), "Artist/Song.wav.nemora-tmp"),
        (PlainFolder::hidden(phone.root.join("Music")), "Artist/.nemora-tmp-Song.wav"),
    ] {
        let mut coming = folder.begin("Artist/Song.wav", 0).unwrap();
        coming.write_all(&sound).unwrap();
        coming.flush().unwrap();
        assert_eq!(coming.file(), phone.at(on_its_way));
        phone.scan();
        assert_eq!(phone.db.borrow().conn().query_row("SELECT count(*) FROM locations", [], |r| r.get(0)), Ok(1));
        // The process ends here.
        std::mem::forget(coming);
        folder.sweep();
        assert_eq!(phone.files().len(), 2, "{:?}", phone.files().keys());
        let mut coming = folder.begin("Artist/Song.wav", 0).unwrap();
        coming.write_all(&sound).unwrap();
        coming.keep().unwrap();
        assert!(std::fs::read(phone.at("Artist/Song.wav")).unwrap() == sound);
        std::fs::remove_file(phone.at("Artist/Song.wav")).unwrap();
    }
}

#[test]
fn a_song_keeps_its_place_in_the_storage_wherever_it_lies_here() {
    let server = Server::new();
    let (mut pc, mut phone) = (Player::new(&server, "PC"), Player::new(&server, "Phone"));
    pc.has("Artist/One.wav", 1, "One");
    pc.send(u64::MAX);
    pc.sync();
    // The very file: the same tags may be written in another order.
    std::fs::create_dir_all(phone.at("Nemora/Artist")).unwrap();
    std::fs::copy(pc.at("Artist/One.wav"), phone.at("Nemora/Artist/One.wav")).unwrap();
    phone.standing();
    phone.sync();
    assert_eq!(phone.standing().same, 1);
    tag(&phone.at("Nemora/Artist/One.wav"), "One, corrected");
    later(&phone.at("Nemora/Artist/One.wav"), 1);
    assert_eq!(phone.send(u64::MAX).songs, 1);
    let kept: String = phone.db.borrow().conn().query_row("SELECT path FROM sync_music", [], |r| r.get(0)).unwrap();
    assert_eq!(kept, "Artist/One.wav");
}

#[test]
fn a_song_is_somewhere_else_as_long_as_a_file_of_it_is() {
    let server = Server::new();
    let (mut pc, mut phone) = (Player::new(&server, "PC"), Player::new(&server, "Phone"));
    pc.has("One.wav", 1, "One");
    pc.has("Two.wav", 2, "Two");
    phone.has("Two too.wav", 2, "Two");
    pc.scan();
    phone.scan();
    pc.sync();
    phone.sync();
    let elsewhere = |player: &Player| {
        let mut songs: Vec<_> =
            somewhere_else(&player.db.borrow()).unwrap().iter().map(|song| player.title(song)).collect();
        songs.sort();
        songs
    };
    assert_eq!(elsewhere(&phone), ["One", "Two"], "only told of, not sent");
    pc.sync();
    assert_eq!(elsewhere(&pc), ["Two"]);

    std::fs::remove_file(pc.at("Two.wav")).unwrap();
    pc.scan();
    pc.sync();
    phone.sync();
    assert_eq!(elsewhere(&phone), ["One"], "its own file is not elsewhere");
    pc.send(u64::MAX);
    std::fs::remove_file(pc.at("One.wav")).unwrap();
    pc.scan();
    pc.sync();
    phone.sync();
    assert_eq!((elsewhere(&phone), elsewhere(&pc)), (vec!["One".to_owned()], vec!["One".into(), "Two".into()]));
}

#[test]
fn a_path_from_elsewhere_stays_inside_the_folder() {
    for (path, expected) in [
        ("Artist/Album/01 Song.flac", "Artist/Album/01 Song.flac"),
        ("../../etc/passwd", "etc/passwd"),
        ("/root/x.mp3", "root/x.mp3"),
        ("C:\\Windows\\x.mp3", "C__Windows_x.mp3"),
        ("What?/A: B*.mp3", "What_/A_ B_.mp3"),
        ("Artist.../ Song .mp3", "Artist/Song .mp3"),
        ("con.mp3", "_con.mp3"),
        ("COM1/lpt9.flac", "_COM1/_lpt9.flac"),
        ("console.mp3", "console.mp3"),
        ("Mr. Somebody feat. Nobody", "Mr. Somebody feat. Nobody"),
        ("...", "song"),
        ("", "song"),
    ] {
        assert_eq!(safe_path(path), expected.split('/').collect::<PathBuf>(), "{path}");
    }
    let long = safe_path(&format!("{}.flac", "ю".repeat(300)));
    let long = long.to_str().unwrap();
    assert!(long.len() < 210 && long.ends_with("ю.flac"));
}
