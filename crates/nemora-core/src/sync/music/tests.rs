//! Devices with real folders and real songs (short noise in WAV files) that share a repository.

use std::cell::RefCell;
use std::collections::{BTreeMap, HashSet};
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
        standing(&mut self.db.borrow_mut(), &HashSet::new()).unwrap()
    }

    /// The storage is met first: what is known of another one is forgotten then.
    fn send(&mut self, round: u64) -> Carried {
        let songs = self.standing().to_send;
        self.sync();
        send(
            &|f| f(&mut self.db.borrow_mut()),
            &mut self.music,
            &songs,
            &self.this,
            Pace { push: u64::MAX, round },
            &mut yes,
        )
        .unwrap()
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

    /// Deletes what others have deleted for all; how many files went.
    fn obeys(&self) -> usize {
        let files = self.standing().to_delete;
        files.iter().for_each(|mine| std::fs::remove_file(&mine.file).unwrap());
        self.scan();
        assert!(self.standing().to_delete.is_empty());
        files.len()
    }

    fn clean(&mut self) -> usize {
        clean(&|f| f(&mut self.db.borrow_mut()), &mut self.music).unwrap()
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
    // What came is whole, and of the others nothing is left.
    let mut all = pc.files();
    all.remove("broken.wav");
    let came = phone.files();
    assert!(came.iter().all(|(name, bytes)| all[name] == *bytes));
    assert_eq!(phone.standing().away.len(), 5 - came.len());
    phone.wants(&Wish::All, 0);
    assert_eq!(phone.files(), all);
}

#[test]
fn many_songs_go_over_all_lanes_and_come_back() {
    let server = Server::new();
    let (mut pc, mut phone) = (Player::new(&server, "PC"), Player::new(&server, "Phone"));
    for n in 1..=24 {
        pc.has(&format!("{n}.wav"), n, &format!("Song {n}"));
    }
    let songs = pc.standing().to_send;
    pc.sync();
    // A stop in the middle: what was taken before it is not sent again.
    let mut gone = 0;
    let mut send = |player: &mut Player, songs: &[Mine], most: u64| {
        let pace = Pace { push: 600_000, round: u64::MAX };
        send(&|f| f(&mut player.db.borrow_mut()), &mut player.music, songs, &player.this, pace, &mut |more| {
            gone += more;
            gone < most
        })
    };
    assert!(matches!(send(&mut pc, &songs, 1_000_000), Err(SyncError::Stopped)));
    let left = pc.standing().to_send;
    let sent = send(&mut pc, &left, u64::MAX).unwrap();
    assert_eq!((sent.looked_at, sent.songs, sent.failed), (left.len(), left.len(), vec![]));
    let branches = server.git(&["branch", "--list", "music/*"]);
    assert!(branches.lines().count() > 1, "{branches}");
    server.git(&["fsck", "--strict", "--full"]);
    pc.sync();
    phone.sync();
    assert_eq!(phone.wants(&Wish::All, 0).len(), 24);
    assert_eq!(phone.files(), pc.files());
}

const DAY: i64 = 86_400_000;

/// Runs `f` as if it were so many days later.
fn after<T>(days: i64, f: impl FnOnce() -> T) -> T {
    crate::time::set_thread_now(Some(now_ms() + days * DAY));
    let out = f();
    crate::time::set_thread_now(None);
    out
}

#[test]
fn a_song_deleted_everywhere_goes_from_every_device_and_can_come_back() {
    let server = Server::new();
    let (mut pc, mut phone) = (Player::new(&server, "PC"), Player::new(&server, "Phone"));
    pc.has("One.wav", 1, "One");
    pc.has("Two.wav", 2, "Two");
    pc.send(u64::MAX);
    pc.sync();
    phone.sync();
    phone.wants(&Wish::All, 0);
    phone.sync();
    pc.sync();
    let one = [phone.song("One")];
    let whole = pc.files();
    assert!(is_there(&phone.db.borrow(), &one).unwrap());

    std::fs::remove_file(phone.at("One.wav")).unwrap();
    discard(&mut phone.db.borrow_mut(), &one).unwrap();
    phone.scan();
    phone.sync();
    assert_eq!(pc.standing().to_delete.len(), 0, "it has not heard yet");
    pc.sync();
    let there = pc.standing();
    assert_eq!((there.same, names(&there.to_delete)), (1, vec!["Somebody - One"]));
    assert!(there.to_send.is_empty() && there.away.is_empty());
    assert_eq!((pc.obeys(), pc.files().len()), (1, 1));
    pc.sync();
    phone.sync();
    for player in [&pc, &phone] {
        assert_eq!(player.standing(), Standing { same: 1, ..Standing::default() });
        let bin = in_bin(&player.db.borrow()).unwrap();
        assert_eq!(bin.iter().map(|kept| kept.name.as_str()).collect::<Vec<_>>(), ["Somebody - One"]);
    }

    // It comes back to both, though the PC takes nothing.
    restore(&mut pc.db.borrow_mut(), &one).unwrap();
    pc.sync();
    phone.sync();
    assert_eq!(pc.wants(&Wish::Nothing, 0), ["One"]);
    assert_eq!(phone.wants(&Wish::All, 0), ["One"]);
    assert_eq!((pc.files(), phone.files()), (whole.clone(), whole));
    assert!(in_bin(&pc.db.borrow()).unwrap().is_empty());
    // Deleted here alone after that, it stays deleted here.
    std::fs::remove_file(pc.at("One.wav")).unwrap();
    pc.scan();
    assert_eq!(pc.wants(&Wish::Nothing, 0), [""; 0]);
}

#[test]
fn a_file_that_was_not_meant_is_not_deleted() {
    let server = Server::new();
    let (mut pc, mut phone) = (Player::new(&server, "PC"), Player::new(&server, "Phone"));
    pc.has("One.wav", 1, "One");
    pc.has("Two.wav", 2, "Two");
    pc.send(u64::MAX);
    pc.sync();
    phone.sync();
    phone.wants(&Wish::All, 0);
    phone.sync();
    pc.sync();
    let songs = [pc.song("One"), pc.song("Two")];
    discard(&mut pc.db.borrow_mut(), &songs).unwrap();
    pc.sync();
    pc.obeys();
    // The phone goes on with one of them.
    tag(&phone.at("One.wav"), "One, in work");
    later(&phone.at("One.wav"), 1);
    phone.sync();
    let there = phone.standing();
    assert_eq!(
        (names(&there.to_delete), names(&there.to_send)),
        (vec!["Somebody - Two"], vec!["Somebody - One, in work"])
    );
    phone.obeys();

    // A device that joins later had its files before it knew anything of this.
    let mut late = Player::new(&server, "Late");
    late.has("Mine.wav", 2, "Two");
    late.scan();
    late.sync();
    assert!(late.standing().to_delete.is_empty());
    assert_eq!(late.send(u64::MAX).songs, 1);
    late.sync();
    pc.sync();
    assert_eq!(pc.wants(&Wish::Nothing, 0), ["Two"], "it is wanted again after all");

    // Put there again after it was deleted.
    phone.send(u64::MAX);
    phone.sync();
    assert!(in_bin(&phone.db.borrow()).unwrap().is_empty());
    assert_eq!(phone.standing().same, 1);
}

#[test]
fn what_nobody_needs_goes_and_the_rest_is_whole() {
    let server = Server::new();
    let (mut pc, mut phone) = (Player::new(&server, "PC"), Player::new(&server, "Phone"));
    for n in 1..=8 {
        pc.has(&format!("{n}.wav"), n, &format!("Song {n}"));
    }
    pc.send(u64::MAX);
    pc.sync();
    // Tags from before an edit are nobody's.
    tag(&pc.at("8.wav"), "Song 8, corrected");
    later(&pc.at("8.wav"), 1);
    pc.send(u64::MAX);
    pc.sync();
    phone.sync();
    let all = phone.music.there().unwrap().len();
    assert_eq!((pc.clean(), phone.clean()), (0, 0), "they may be of a song that is still to be told of");
    let songs = [pc.song("Song 1"), pc.song("Song 2")];
    discard(&mut phone.db.borrow_mut(), &songs).unwrap();
    phone.sync();
    pc.sync();
    pc.obeys();
    pc.sync();
    assert_eq!(after(29, || phone.clean()), 1, "the tags; the bin is kept");
    assert_eq!(phone.music.there().unwrap().len(), all - 1);
    assert_eq!(after(31, || in_bin(&phone.db.borrow()).unwrap()), []);
    empty(&mut phone.db.borrow_mut(), &songs[..1]).unwrap();
    assert_eq!(phone.clean(), 2, "at once, by the word of the user");
    assert_eq!(after(31, || pc.clean()), 2);
    assert_eq!(after(31, || pc.clean()), 0);
    let branches = server.git(&["for-each-ref", "--format=%(refname)", "refs/heads/music/"]);
    for branch in branches.lines() {
        assert_eq!(server.git(&["rev-list", "--count", branch]), "1");
    }
    server.git(&["fsck", "--strict", "--full"]);
    server.git(&["-c", "gc.pruneExpire=now", "gc", "--prune=now", "--quiet"]);

    // The PC goes on in the branch that is another now, and a new device gets everything.
    pc.has("9.wav", 9, "Song 9");
    pc.send(u64::MAX);
    pc.sync();
    let mut new = Player::new(&server, "New");
    new.sync();
    assert_eq!(new.wants(&Wish::All, 0).len(), 7);
    assert_eq!(new.files(), pc.files());
    assert!(lacking(&|f| f(&mut new.db.borrow_mut()), &mut new.music).unwrap().is_empty());
}

#[test]
fn a_song_that_lost_its_pieces_is_sent_again_by_who_has_it() {
    let server = Server::new();
    let (mut pc, mut phone) = (Player::new(&server, "PC"), Player::new(&server, "Phone"));
    pc.has("One.wav", 1, "One");
    pc.has("Two.wav", 2, "Two");
    pc.send(u64::MAX);
    pc.sync();
    phone.sync();
    pc.standing();
    let audio = |player: &Player| recipe_parts(&player.db.borrow(), &player.song("One"));
    let lost = audio(&pc);
    pc.music.there().unwrap();
    assert_eq!(pc.music.drop(&|piece, _| lost.iter().any(|p| p == piece), "a mistake").unwrap(), lost.len());
    let less = lacking(&|f| f(&mut pc.db.borrow_mut()), &mut pc.music).unwrap();
    assert_eq!(less, HashSet::from([pc.song("One")]));
    let songs = standing(&mut pc.db.borrow_mut(), &less).unwrap().to_send;
    assert_eq!((names(&songs), songs[0].is_new), (vec!["Somebody - One"], true));
    let pace = Pace { push: u64::MAX, round: u64::MAX };
    send(&|f| f(&mut pc.db.borrow_mut()), &mut pc.music, &songs, &pc.this, pace, &mut yes).unwrap();
    pc.sync();
    phone.sync();
    assert_eq!(phone.wants(&Wish::All, 0).len(), 2);
    assert_eq!(phone.files(), pc.files());
}

fn recipe_parts(db: &Db, song: &str) -> Vec<String> {
    let sql = "SELECT recipe FROM sync_music WHERE song_id = ?1";
    let recipe: String = db.conn().query_row(sql, [song], |r| r.get(0)).unwrap();
    let recipe: Recipe = serde_json::from_str(&recipe).unwrap();
    let names: HashSet<String> = recipe.parts.into_iter().map(|part| part.0).collect();
    names.into_iter().collect()
}

#[test]
#[ignore = "needs a server"]
fn a_real_server_forgets_what_nobody_needs() {
    let of = |name| std::env::var(name).unwrap_or_default();
    let real = || GitMusic::new(&of("NEMORA_SYNC_URL"), &of("NEMORA_SYNC_TOKEN"));
    let server = Server::new();
    let mut pc = Player::new(&server, "PC");
    pc.music = real();
    // Other sounds every time: these are nobody else's.
    let seed = now_ms() as u32;
    for n in 0..8 {
        pc.has(&format!("{n}.wav"), seed.wrapping_add(n), &format!("Song {n}"));
    }
    assert_eq!(pc.send(u64::MAX).songs, 8);
    pc.sync();
    let gives_up = |pc: &mut Player, songs: &[String]| {
        discard(&mut pc.db.borrow_mut(), songs).unwrap();
        empty(&mut pc.db.borrow_mut(), songs).unwrap();
        pc.obeys();
        pc.sync();
        pc.clean()
    };
    let songs: Vec<String> =
        (0..9).map(|n| if n < 8 { pc.song(&format!("Song {n}")) } else { String::new() }).collect();
    assert!(gives_up(&mut pc, &songs[..3]) >= 6);
    // It goes on in the branch that began anew, and a new device has everything from there.
    pc.has("8.wav", seed.wrapping_add(8), "Song 8");
    assert_eq!(pc.send(u64::MAX).songs, 1);
    pc.sync();
    let mut new = Player::new(&server, "New");
    new.music = real();
    new.sync();
    assert_eq!(new.wants(&Wish::All, 0).len(), 6);
    assert!(new.files() == pc.files());
    assert!(lacking(&|f| f(&mut new.db.borrow_mut()), &mut new.music).unwrap().is_empty());
    // Nothing is left of it.
    let rest: Vec<String> = songs[3..8].iter().cloned().chain([pc.song("Song 8")]).collect();
    gives_up(&mut pc, &rest);
    let mine = pc.db.borrow().device_id().unwrap();
    let git = crate::sync::Git::new(&of("NEMORA_SYNC_URL"), &of("NEMORA_SYNC_TOKEN"));
    assert!(git.refs(&format!("refs/heads/music/{mine}")).unwrap().is_empty());
}

/// `NEMORA_SYNC_MB` of noise goes there and comes back.
#[test]
#[ignore = "needs a server"]
fn how_fast_music_goes_through_a_real_server() {
    let of = |name| std::env::var(name).unwrap_or_default();
    let (url, token) = (of("NEMORA_SYNC_URL"), of("NEMORA_SYNC_TOKEN"));
    let server = Server::new();
    let (mut pc, mut phone) = (Player::new(&server, "PC"), Player::new(&server, "Phone"));
    let mut noise = vec![0; 20 << 20];
    for n in 0..of("NEMORA_SYNC_MB").parse::<u32>().unwrap() / 20 {
        getrandom::fill(&mut noise).unwrap();
        pc.has(&format!("{n}.wav"), n + 1, &format!("Noise {n}"));
        // A longer sound than the others have: the header says so too.
        let path = pc.at(&format!("{n}.wav"));
        let len = noise.len() as u32;
        let mut bytes = std::fs::read(&path).unwrap()[..44].to_vec();
        bytes[4..8].copy_from_slice(&(36 + len).to_le_bytes());
        bytes[40..44].copy_from_slice(&len.to_le_bytes());
        bytes.extend(&noise);
        std::fs::write(&path, bytes).unwrap();
    }
    let songs = pc.standing().to_send;
    pc.sync();
    (pc.music, phone.music) = (GitMusic::new(&url, &token), GitMusic::new(&url, &token));
    let mut marks = Vec::new();
    let mut gone = 0;
    let began = std::time::Instant::now();
    let mut watch = |more: u64| {
        gone += more;
        if began.elapsed().as_secs() / 3 > marks.len() as u64 {
            marks.push(gone / 3_000_000);
            gone = 0;
        }
        true
    };
    let pace = Pace { push: 48 << 20, round: u64::MAX };
    let sent = send(&|f| f(&mut pc.db.borrow_mut()), &mut pc.music, &songs, &pc.this, pace, &mut watch).unwrap();
    let speed = |bytes: u64, since: std::time::Instant| bytes as f64 / 1e6 / since.elapsed().as_secs_f64();
    println!("sent {} songs, {:.1} MB/s, by 3 s: {marks:?}", sent.songs, speed(sent.bytes, began));
    assert_eq!((sent.songs, sent.failed), (songs.len(), vec![]));
    pc.sync();
    phone.sync();
    let away = phone.standing().away;
    let mut left = &away[..];
    while !left.is_empty() {
        let began = std::time::Instant::now();
        let taken = phone.take(left, &mut yes).unwrap();
        println!("came {} songs, {:.1} MB/s", taken.songs, speed(taken.bytes, began));
        assert_eq!((taken.songs, taken.failed), (taken.looked_at, vec![]));
        left = &left[taken.looked_at..];
    }
    // Not told in full, should they differ.
    assert!(phone.files() == pc.files());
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
fn two_songs_of_one_name_come_together() {
    let server = Server::new();
    let (mut pc, mut other) = (Player::new(&server, "PC"), Player::new(&server, "Other"));
    let mut phone = Player::new(&server, "Phone");
    pc.has("Song.wav", 1, "One");
    other.has("song.wav", 2, "Two");
    pc.send(u64::MAX);
    pc.sync();
    other.send(u64::MAX);
    other.sync();
    phone.sync();
    let away = phone.standing().away;
    assert_eq!(phone.take(&away, &mut yes).unwrap().looked_at, 1);
    assert_eq!(phone.take(&away[1..], &mut yes).unwrap().songs, 1);
    let mut came: Vec<Vec<u8>> = phone.files().into_values().collect();
    let mut sent = vec![std::fs::read(pc.at("Song.wav")).unwrap(), std::fs::read(other.at("song.wav")).unwrap()];
    came.sort();
    sent.sort();
    assert!(came == sent);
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

/// What wants to come in under the name of a song, with nothing but its last step still to be done.
#[test]
fn only_music_is_taken_for_music() {
    let folder = std::env::temp_dir().join(format!("nemora-genuine-{}", crate::ids::random()));
    std::fs::create_dir_all(&folder).unwrap();
    let file = folder.join("Song.wav");
    let of = |bytes: &[u8], path: &str| {
        std::fs::write(&file, bytes).unwrap();
        super::genuine::check(&file, path)
    };
    wav(&file, 1);
    tag(&file, "A song");
    let song = std::fs::read(&file).unwrap();
    assert_eq!(of(&song, "Song.wav"), Ok(()));
    // The same sound under a name that something would start.
    for path in ["Song.exe", "Song.wav.exe", "Song.bat", "Song.wav.lnk", "Song.scr", "Song", "Song.wav."] {
        assert!(of(&song, path).is_err(), "{path}");
    }
    let mut program = b"MZ\x90\0\x03\0\0\0".to_vec();
    program.resize(200_000, 0x5A);
    assert!(of(&program, "Song.mp3").is_err());
    // A program with a song after it, and one after a tag, as readers that look for the first frame like it.
    let frames: Vec<u8> = {
        // 128 kbit/s, 44.1 kHz: 417 bytes to a frame.
        let mut frame = vec![0xFF, 0xFB, 0x90, 0x00];
        frame.resize(417, 0x55);
        frame.repeat(2000)
    };
    assert_eq!(of(&frames, "Song.mp3"), Ok(()));
    assert!(of(&[&program[..], &frames].concat(), "Song.mp3").is_err());
    let tag = b"ID3\x03\0\0\0\0\0\x0A\0\0\0\0\0\0\0\0\0\0";
    assert_eq!(of(&[&tag[..], &frames].concat(), "Song.mp3"), Ok(()));
    assert!(of(&[&tag[..], &program, &frames].concat(), "Song.mp3").is_err());
    // Something large behind the sound, and in a picture's place.
    let archive = [&b"PK\x03\x04"[..], &[0x33; 3 << 20]].concat();
    assert!(of(&[&frames[..], &archive].concat(), "Song.mp3").is_err());
    let mut picture = b"\0image/png\0\x03\0".to_vec();
    let words = picture.len();
    picture.extend(&archive);
    let tagged = |picture: &[u8]| {
        let len = (picture.len() as u32).to_be_bytes();
        let safe = |n: usize| [21, 14, 7, 0].map(|shift| (n >> shift & 127) as u8);
        [&b"ID3\x03\0\0"[..], &safe(picture.len() + 10), b"APIC", &len, &[0, 0], picture, &frames].concat()
    };
    assert!(of(&tagged(&picture), "Song.mp3").is_err());
    picture[words..words + 8].copy_from_slice(b"\x89PNG\r\n\x1a\n");
    assert_eq!(of(&tagged(&picture), "Song.mp3"), Ok(()));
    for nothing in [&b""[..], b"RIFF", b"fLaC", b"OggS", b"ID3", &[0; 100_000], &archive, b"\0\0\0\x18ftypM4A "] {
        assert!(of(nothing, "Song.m4a").is_err());
    }
    // Damaged anywhere, it is refused or taken, and never ends the application.
    let mut noise = 7u32;
    for file in [&song, &tagged(&picture)] {
        for _ in 0..60 {
            let mut bytes = file[..file.len().min(400_000)].to_vec();
            for _ in 0..20 {
                noise = noise.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                let at = (noise >> 8) as usize % 600;
                bytes[at] = noise as u8;
            }
            let _ = of(&bytes, "Song.mp3");
        }
    }
    let _ = std::fs::remove_dir_all(&folder);
}

/// Somebody else has written into the library's picture of the storage, past all other guards.
#[test]
fn a_song_told_with_another_name_or_another_sound_does_no_harm() {
    let server = Server::new();
    let (mut pc, mut phone) = (Player::new(&server, "PC"), Player::new(&server, "Phone"));
    pc.has("One.wav", 1, "One");
    pc.scan();
    pc.send(u64::MAX);
    pc.sync();
    phone.sync();
    let song = pc.song("One");
    let tell = |path: &str| {
        phone.db.borrow().conn().execute("UPDATE sync_music SET path = ?1", [path]).unwrap();
    };
    let away = [Away { song: song.clone(), size: 1 }];
    tell("One.exe");
    let taken = {
        let folder = PlainFolder::new(phone.root.join("Music"));
        take(&|f| f(&mut phone.db.borrow_mut()), &mut phone.music, &away, &folder, &mut yes).unwrap()
    };
    assert_eq!((taken.songs, taken.failed.len(), phone.files().len()), (0, 1, 0));

    // The sound of a song that is here is never fetched, whatever the storage has for it.
    std::fs::copy(pc.at("One.wav"), phone.at("One.wav")).unwrap();
    tag(&phone.at("One.wav"), "One, as the phone has it");
    phone.db.borrow().conn().execute("UPDATE sync_music SET path = 'One.wav'", []).unwrap();
    let different = phone.standing().different;
    settle(&mut phone.db.borrow_mut(), &different, false).unwrap();
    let recipe: String = phone.db.borrow().conn().query_row("SELECT recipe FROM sync_music", [], |r| r.get(0)).unwrap();
    let mut other: pieces::Recipe = serde_json::from_str(&recipe).unwrap();
    let sound = other.parts.iter().position(|part| part.is_audio()).unwrap();
    other.parts[sound].0 = format!("audio/{}", crate::ids::encode(&[9; 16]));
    let put = |recipe: &str| phone.db.borrow().conn().execute("UPDATE sync_music SET recipe = ?1", [recipe]).unwrap();
    let before = phone.files();
    put(&serde_json::to_string(&other).unwrap());
    let songs = phone.standing().to_change;
    assert_eq!(songs.len(), 1);
    let changed = {
        let replace =
            |file: &Path, make: &mut dyn FnMut(&Path) -> crate::Result<()>| crate::safe_file::change(file, make);
        change(&|f| f(&mut phone.db.borrow_mut()), &mut phone.music, &songs, &replace, &mut yes).unwrap()
    };
    assert_eq!((changed.songs, changed.failed.len()), (0, 1));
    assert_eq!(phone.files(), before);
}

#[test]
fn a_name_from_elsewhere_ends_as_it_is_shown() {
    let safe = |path: &str| safe_path(path).to_string_lossy().replace('\\', "/");
    assert_eq!(safe("song\u{202E}3pm.wav"), "song_3pm.wav");
    assert_eq!(safe("COM\u{b9}.mp3"), "_COM\u{b9}.mp3");
    assert_eq!(safe("CONOUT$ .mp3"), "_CONOUT$ .mp3");
    assert_eq!(safe("a.mp3:evil.exe"), "a.mp3_evil.exe");
}
