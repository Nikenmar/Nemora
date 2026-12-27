//! The music between devices of one listener: when it moves, when it does not, and what is told of it.

use std::io::{Read, Write};

use nemora_core::covers::CoverStore;
use nemora_core::sync::music::{Coming, Piece, PlainFolder, Watch};

use super::super::music::{Load, Moving, Way, Weighed};
use super::*;

/// A folder on a disk that has so much room.
pub struct Drive(pub PathBuf, pub Option<u64>);

impl Folder for Drive {
    fn begin(&self, path: &str, size: u64) -> std::io::Result<Box<dyn Coming>> {
        PlainFolder::new(self.0.clone()).begin(path, size)
    }
    fn has(&self, path: &str, song: &str) -> bool {
        PlainFolder::new(self.0.clone()).has(path, song)
    }
    fn room(&self) -> Option<u64> {
        self.1
    }
}

pub fn scan(db: &mut Db, root: &Path) {
    let covers = CoverStore::new(root.join("covers"));
    nemora_core::scan::scan_folders(db, &covers, &[root.join("Music")]).unwrap();
}

pub struct Shelf(pub super::Shelf);

impl Pieces for Shelf {
    fn there(&mut self) -> Result<HashMap<String, String>, SyncError> {
        Ok(self.0.hub()?.pieces.keys().map(|name| (name.clone(), name.clone())).collect())
    }

    fn put(&mut self, _: &str, pieces: &[Piece], _: &str, watch: Watch) -> Result<bool, SyncError> {
        let mut hub = self.0.hub()?;
        let mut read = Vec::new();
        for piece in pieces {
            if !watch(piece.len) {
                return Err(SyncError::Stopped);
            }
            let mut bytes = Vec::new();
            piece.open()?.read_to_end(&mut bytes)?;
            read.push((piece.name.clone(), bytes));
        }
        hub.pieces.extend(read);
        hub.puts += 1;
        Ok(true)
    }

    fn lanes(&mut self) -> Vec<&mut (dyn Pieces + Send)> {
        vec![self]
    }

    fn drop(&mut self, pieces: &dyn Fn(&str, i64) -> bool, _: &str) -> Result<usize, SyncError> {
        let mut hub = self.0.hub()?;
        let before = hub.pieces.len();
        hub.pieces.retain(|name, _| !pieces(name, i64::MAX));
        Ok(before - hub.pieces.len())
    }

    fn small(&mut self, ids: &[&str]) -> Result<HashMap<String, Vec<u8>>, SyncError> {
        let hub = self.0.hub()?;
        Ok(ids.iter().map(|id| ((*id).to_owned(), hub.pieces[*id][16..].to_vec())).collect())
    }

    fn get(&mut self, id: &str, to: &mut dyn Write, watch: Watch) -> Result<(), SyncError> {
        let (bytes, happens) = {
            let mut hub = self.0.hub()?;
            (hub.pieces[id].clone(), hub.in_the_middle.take())
        };
        let (first, second) = bytes[16..].split_at(bytes.len() / 2);
        to.write_all(first)?;
        if let Some(happens) = happens {
            happens();
            // A real one takes longer than it takes to hear of it.
            for _ in 0..500 {
                if !watch(0) {
                    return Err(SyncError::Stopped);
                }
                std::thread::sleep(Duration::from_millis(10));
            }
        }
        if !watch(first.len() as u64) {
            return Err(SyncError::Stopped);
        }
        to.write_all(second)?;
        watch(second.len() as u64);
        Ok(())
    }
}

/// How long the sound of a song here is.
const SOUND: usize = 200_000;

fn wav(seed: u32) -> Vec<u8> {
    let mut bytes = b"RIFF".to_vec();
    bytes.extend((36 + SOUND as u32).to_le_bytes());
    bytes.extend(b"WAVEfmt \x10\0\0\0\x01\0\x01\0\x44\xac\0\0\x88\x58\x01\0\x02\0\x10\0data");
    bytes.extend((SOUND as u32).to_le_bytes());
    let mut noise = seed.wrapping_mul(2_654_435_761) | 1;
    for _ in 0..SOUND / 2 {
        noise ^= noise << 13;
        noise ^= noise >> 17;
        noise ^= noise << 5;
        bytes.extend((noise as u16).to_le_bytes());
    }
    bytes
}

impl Pc {
    /// Songs `1.wav` and so on, that sound of their number.
    fn has(&self, songs: impl IntoIterator<Item = u32>) {
        let folder = self.root.join("Music");
        std::fs::create_dir_all(&folder).unwrap();
        for n in songs {
            std::fs::write(folder.join(format!("{n}.wav")), wav(n)).unwrap();
        }
        settings::add_music_folder(&self.db.lock().unwrap(), &folder).unwrap();
        self.scan();
    }

    fn scan(&self) {
        scan(&mut self.db.lock().unwrap(), &self.root);
    }

    fn files(&self) -> Vec<String> {
        let Ok(found) = std::fs::read_dir(self.root.join("Music")) else { return Vec::new() };
        let mut files: Vec<_> = found.map(|entry| entry.unwrap().file_name().into_string().unwrap()).collect();
        files.sort();
        files
    }

    fn music(&self) -> Music {
        self.status().music
    }

    fn weighed(&self) -> Weighed {
        self.music().weighed.unwrap()
    }

    fn tag(&self, song: u32, title: &str) {
        let path = self.root.join(format!("Music/{song}.wav"));
        let edit = nemora_core::tags::TagEdit { title: title.into(), ..Default::default() };
        nemora_core::tags::write_tags(&path, &edit).unwrap();
        self.scan();
    }
}

fn load(songs: usize) -> Load {
    Load { songs, bytes: songs as u64 * (SOUND as u64 + 44) }
}

/// Two devices that have met already, the first with so many songs.
fn two(songs: u32) -> (Shared<Hub>, Pc, Pc) {
    let hub = hub();
    // The library notes with the real clock when a file is gone: this one stays behind it.
    CLOCK.set(now_ms() - 24 * 60 * MINUTE);
    let (mut a, mut b) = (Pc::new("A", &hub), Pc::new("B", &hub));
    a.has(1..=songs);
    b.has([]);
    a.join();
    b.join();
    a.carry();
    b.carry();
    (hub, a, b)
}

#[test]
fn music_goes_when_the_user_says_so_and_comes_where_it_is_wanted() {
    let (hub, mut a, mut b) = two(3);
    assert_eq!(a.weighed(), Weighed { to_send: load(3), ..Weighed::default() });
    a.run(30 * MINUTE);
    assert!(hub.lock().unwrap().pieces.is_empty(), "nobody has asked for it");

    a.ask(Order::SendMusic(true));
    // What is before the sound is the same in all three.
    assert_eq!((hub.lock().unwrap().pieces.len(), a.weighed().same), (4, 3));
    assert_eq!((a.music().moving, a.music().problem), (None, None));
    assert_eq!(a.status().past[0].went["file"], 3, "the others can know at once");

    b.run(6 * MINUTE);
    assert_eq!(b.weighed(), Weighed { away: load(3), ..Weighed::default() });
    b.ask(Order::TakeMusic(Wish::All));
    assert_eq!(b.files(), ["1.wav", "2.wav", "3.wav"]);
    b.run(2 * MINUTE);
    assert_eq!(b.weighed(), Weighed { same: 3, ..Weighed::default() });

    // By itself from now on, also after another start.
    a.has([4]);
    let mut a = a.again(&hub);
    a.run(3 * MINUTE);
    b.run(6 * MINUTE);
    assert_eq!(b.files().len(), 4);
    // What the owner of this device deletes stays deleted.
    std::fs::remove_file(b.root.join("Music/2.wav")).unwrap();
    b.scan();
    b.run(10 * MINUTE);
    assert_eq!((b.files().len(), b.weighed().away, b.weighed().wanted), (3, load(1), load(0)));
    let puts = hub.lock().unwrap().puts;
    a.run(60 * MINUTE);
    assert_eq!(hub.lock().unwrap().puts, puts);
    wait(2 * 24 * 60 * MINUTE);
    b.ask(Order::Sync);
    b.ask(Order::TakeMusic(Wish::All));
    assert_eq!(b.files().len(), 4, "chosen anew it comes again");
    // The library sees it for the first time when it is about to go.
    std::fs::write(b.root.join("scans later"), "").unwrap();
    for _ in 0..2 {
        b.scan();
        std::fs::remove_file(b.root.join("Music/2.wav")).unwrap();
        b.scan();
        wait(1);
        b.ask(Order::TakeMusic(Wish::All));
        assert_eq!(b.files().len(), 4, "also when it was deleted as soon as it came");
    }
    std::fs::remove_file(b.root.join("scans later")).unwrap();
    b.scan();

    b.ask(Order::Leave);
    b.run(MINUTE);
    assert_eq!((b.music(), b.files().len()), (Music::default(), 4));
}

#[test]
fn a_word_of_the_user_stops_it_at_once_and_it_goes_on_from_there() {
    let (hub, mut a, mut b) = two(5);
    a.ask(Order::SendMusic(true));
    b.ask(Order::Sync);
    let (errands, seen) = (b.errands.clone(), Arc::clone(&b.worker.status));
    let told = Arc::new(Mutex::new(None));
    let kept = Arc::clone(&told);
    hub.lock().unwrap().in_the_middle = Some(Box::new(move || {
        *kept.lock().unwrap() = seen.lock().unwrap().music.moving.clone();
        errands.send(Errand::Synced { has_new: true, is_asked: false }).unwrap();
        errands.send(Errand::Order(Order::PauseMusic(true))).unwrap();
    }));
    b.ask(Order::TakeMusic(Wish::All));
    let begun = Moving { way: Way::Taking, done: load(0), all: load(5), speed: 0 };
    assert_eq!(told.lock().unwrap().clone(), Some(begun));
    assert_eq!((b.files().len(), b.music().is_paused, b.music().moving), (0, true, None));
    b.run(20 * MINUTE);
    assert_eq!((b.files().len(), b.weighed().wanted), (0, load(5)));
    let mut b = b.again(&hub);
    b.run(5 * MINUTE);
    assert!(b.files().is_empty() && b.music().is_paused, "also after another start");
    b.ask(Order::PauseMusic(false));
    b.run(5_000);
    assert_eq!(b.files().len(), 5);
}

#[test]
fn it_waits_for_room_for_a_folder_and_for_a_better_connection() {
    let (_hub, mut a, mut b) = two(2);
    a.ask(Order::SendMusic(true));
    b.ask(Order::Sync);
    *b.has_wifi.lock().unwrap() = false;
    *b.room.lock().unwrap() = Some(1 << 30);
    b.ask(Order::TakeMusic(Wish::All));
    assert!(b.music().waits && b.files().is_empty());
    b.run(MINUTE);
    assert!(b.music().waits);
    *b.has_wifi.lock().unwrap() = true;
    b.run(5_000);
    assert_eq!((b.music().waits, b.music().problem), (false, Some(Problem::NoRoom(load(2).bytes))));
    *b.room.lock().unwrap() = Some(1 << 40);
    b.run(MINUTE);
    assert_eq!((b.files().len(), b.music().problem), (2, None));
}

#[test]
fn a_connection_that_breaks_is_tried_again_and_a_lost_sign_in_is_not() {
    let (hub, mut a, _b) = two(2);
    hub.lock().unwrap().is_away = true;
    a.ask(Order::SendMusic(true));
    assert!(matches!(a.music().problem, Some(Problem::Away(_))));
    hub.lock().unwrap().is_away = false;
    a.run(MINUTE);
    assert_eq!((a.music().problem, a.weighed().same), (None, 2));

    hub.lock().unwrap().tokens.clear();
    a.has([3]);
    a.run(3 * MINUTE);
    assert_eq!(a.status().problem, Some(Problem::SignIn));
    hub.lock().unwrap().asked.clear();
    a.run(30 * MINUTE);
    assert!(hub.lock().unwrap().asked.is_empty());
    a.ask(Order::SignIn);
    a.run(5_000);
    assert_eq!((a.status().problem, a.music().problem, a.weighed().same), (None, None, 3));
}

#[test]
fn a_token_that_ended_is_renewed_by_one_of_the_two() {
    let hub = hub();
    hub.lock().unwrap().holds = 8 * 3600;
    let mut a = Pc::new("A", &hub);
    a.has([1]);
    a.join();
    a.ask(Order::SendMusic(true));
    for hours in 1..=3 {
        wait(8 * 3600 * 1000);
        a.has([hours + 1]);
        a.run(3 * MINUTE);
        assert_eq!((a.status().problem, a.music().problem, a.weighed().same), (None, None, hours as usize + 1));
    }
    assert_eq!(hub.lock().unwrap().given, 4);
}

#[test]
fn edited_tags_follow_and_different_ones_wait_for_a_word() {
    let (hub, mut a, mut b) = two(2);
    b.has([1, 2]);
    b.tag(2, "Mine");
    a.ask(Order::SendMusic(true));
    b.ask(Order::Sync);
    assert_eq!(b.weighed(), Weighed { same: 1, different: 1, ..Weighed::default() });
    b.ask(Order::TakeMusic(Wish::All));
    b.run(5 * MINUTE);
    assert_eq!(b.weighed().different, 1, "nobody can say which are better");
    b.ask(Order::Settle { is_mine: false });
    let bytes = |pc: &Pc, song: &str| std::fs::read(pc.root.join("Music").join(song)).unwrap();
    assert_eq!(bytes(&a, "2.wav"), bytes(&b, "2.wav"));

    a.tag(1, "Edited");
    a.run(3 * MINUTE);
    b.run(6 * MINUTE);
    b.run(2 * MINUTE);
    assert_eq!(bytes(&a, "1.wav"), bytes(&b, "1.wav"));
    assert_eq!(b.weighed(), Weighed { same: 2, ..Weighed::default() });
    assert_eq!(hub.lock().unwrap().pieces.len(), 4, "the sound went once");

    // Whoever takes nothing keeps its files as they are.
    b.ask(Order::TakeMusic(Wish::Nothing));
    a.tag(1, "Edited again");
    a.run(3 * MINUTE);
    b.run(6 * MINUTE);
    assert_eq!(b.weighed(), Weighed { same: 1, to_change: 1, ..Weighed::default() });
    b.ask(Order::Settle { is_mine: true });
    assert_eq!(b.weighed().to_send.songs, 1);
}

#[test]
fn a_locked_file_waits_for_its_user_and_the_others_do_not() {
    let (hub, mut a, mut b) = two(3);
    a.ask(Order::SendMusic(true));
    b.has([1, 2]);
    b.tag(1, "Mine");
    b.tag(2, "Mine too");
    b.locked.lock().unwrap().push("2.wav");
    b.ask(Order::Sync);
    b.ask(Order::Settle { is_mine: false });
    let is_as_a = |b: &Pc, song: &str| {
        let bytes = |pc: &Pc| std::fs::read(pc.root.join("Music").join(song)).unwrap();
        bytes(&a) == bytes(b)
    };
    assert_eq!((is_as_a(&b, "1.wav"), is_as_a(&b, "2.wav")), (true, false));
    assert_eq!((&*b.music().locked, b.music().problem), (&[b.root.join("Music/2.wav")][..], None));
    // Nothing else is taken here, and it is known all the same after another start.
    let mut b = b.again(&hub);
    b.locked.lock().unwrap().push("2.wav");
    b.run(3 * MINUTE);
    assert_eq!((b.music().locked.len(), is_as_a(&b, "2.wav")), (1, false));
    b.locked.lock().unwrap().clear();
    b.ask(Order::Carry);
    assert!(is_as_a(&b, "2.wav"));
    assert_eq!((b.music().locked.len(), b.weighed().same, b.files().len()), (0, 2, 2));
}

#[test]
fn without_the_automatic_it_goes_with_the_user() {
    let (hub, mut a, _b) = two(1);
    a.ask(Order::SetAutomatic(false));
    a.ask(Order::SendMusic(true));
    a.run(30 * MINUTE);
    assert!(hub.lock().unwrap().pieces.is_empty());
    a.ask(Order::Sync);
    assert_eq!((hub.lock().unwrap().puts, a.weighed().same), (1, 1));
    // What was begun goes on in a process the system starts for it.
    a.has([2]);
    let mut a = a.again(&hub);
    a.ask(Order::Hidden);
    a.ask(Order::Carry);
    assert_eq!((hub.lock().unwrap().puts, a.weighed().same), (2, 2));
}

#[test]
fn a_song_that_does_not_go_is_named_and_left_alone_for_a_while() {
    let (hub, mut a, mut b) = two(2);
    a.ask(Order::SendMusic(true));
    b.ask(Order::Sync);
    let lost = hub.lock().unwrap().pieces.keys().find(|name| name.starts_with("audio/")).unwrap().clone();
    let piece = hub.lock().unwrap().pieces.remove(&lost).unwrap();
    b.ask(Order::TakeMusic(Wish::All));
    let failed = b.music().failed;
    assert!(b.files().len() == 1 && failed.len() == 1 && ["1", "2"].contains(&failed[0].0.as_str()), "{failed:?}");
    hub.lock().unwrap().pieces.insert(lost, piece);
    b.create("Road");
    b.run(10 * MINUTE);
    assert_eq!(b.files().len(), 1);
    b.ask(Order::Sync);
    assert_eq!((b.files().len(), b.music().failed), (2, vec![]));
}

/// The whole service with its threads, the clock and GitHub as they are: songs of a folder go out from
/// one device and come to another. `NEMORA_SYNC_URL`, `NEMORA_SYNC_TOKEN`, `NEMORA_MUSIC`.
#[test]
#[ignore = "needs a repository of its own and real music"]
fn real_music_goes_through_a_real_repository() {
    let of = |name| std::env::var(name).unwrap();
    let start = |name: &'static str, music: Option<&Path>| {
        let root = std::env::temp_dir().join(format!("nemora-real-{}", nemora_core::ids::random()));
        let folder = music.map_or_else(|| root.join("Music"), Path::to_owned);
        std::fs::create_dir_all(&folder).unwrap();
        let mut db = Db::open_in_memory().unwrap();
        settings::add_music_folder(&db, &folder).unwrap();
        let covers = CoverStore::new(root.join("covers"));
        nemora_core::scan::scan_folders(&mut db, &covers, std::slice::from_ref(&folder)).unwrap();
        let repository = Repository { name: "test".into(), url: of("NEMORA_SYNC_URL"), is_private: true };
        let kept = Kept { repository: Some(repository), ..Kept::default() };
        settings::set_device(&db, KEPT, &serde_json::to_value(kept).unwrap()).unwrap();
        let house = House {
            name,
            root: root.clone(),
            room: Arc::default(),
            has_wifi: Arc::new(Mutex::new(true)),
            locked: Arc::default(),
            db: Arc::new(Mutex::new(db)),
            secret: Arc::new(Mutex::new(Some(serde_json::json!({ "access": of("NEMORA_SYNC_TOKEN") }).to_string()))),
            told: Arc::default(),
            page: Arc::default(),
        };
        let cloud = Cloud::start(house, GitHub::new(|_| panic!("nobody signs in here"))).unwrap();
        (cloud, Root(root))
    };
    let until = |cloud: &Cloud, what: &str, is_done: &dyn Fn(&Status) -> bool| {
        let began = std::time::Instant::now();
        let mut said = String::new();
        loop {
            let status = cloud.status();
            let line = format!("{:?} {:?} {:?}", status.music.moving, status.problem, status.music.problem);
            if line != said && began.elapsed().as_millis() % 2000 < 150 {
                println!("{what} {:>5.1} s: {line}", began.elapsed().as_secs_f64());
                said = line;
            }
            if is_done(&status) {
                println!("{what}: {:.1} s, {:?}", began.elapsed().as_secs_f64(), status.music.weighed);
                return;
            }
            assert!(began.elapsed() < Duration::from_secs(900), "{status:?}");
            std::thread::sleep(Duration::from_millis(100));
        }
    };
    let music = PathBuf::from(of("NEMORA_MUSIC"));
    let (a, _at_a) = start("A", Some(&music));
    until(&a, "A knows", &|status| status.music.weighed.is_some());
    a.order(Order::SendMusic(true));
    let is_still = |status: &Status| status.music.moving.is_none() && status.doing.is_none();
    until(&a, "A sends", &|status| is_still(status) && status.music.weighed.as_ref().unwrap().to_send.songs == 0);
    assert!(a.status().music.failed.is_empty(), "{:?}", a.status().music.failed);
    // The others are told by the other thread.
    std::thread::sleep(Duration::from_secs(4));
    until(&a, "A tells", &|status| status.doing.is_none());

    let (b, at_b) = start("B", None);
    until(&b, "B knows", &|status| status.music.weighed.is_some());
    b.order(Order::TakeMusic(Wish::All));
    let is_here = |status: &Status| status.music.weighed.as_ref().is_some_and(|w| w.away.songs == 0);
    until(&b, "B takes", &|status| is_still(status) && is_here(status));
    let mut files = 0;
    for entry in std::fs::read_dir(&music).unwrap() {
        let path = entry.unwrap().path();
        let came = std::fs::read(at_b.join("Music").join(path.file_name().unwrap())).unwrap();
        assert!(came == std::fs::read(&path).unwrap(), "{}", path.display());
        files += 1;
    }
    println!("{files} files are the same to the byte");
    let began = std::time::Instant::now();
    a.finish(Duration::from_secs(10));
    b.finish(Duration::from_secs(10));
    println!("closed in {:.1} s", began.elapsed().as_secs_f64());
}

#[test]
fn many_songs_deleted_elsewhere_go_only_with_the_users_word() {
    let (_hub, mut a, mut b) = two(23);
    for pc in [&mut a, &mut b] {
        pc.ask(Order::SendMusic(true));
        pc.ask(Order::TakeMusic(Wish::All));
        pc.ask(Order::Sync);
    }
    b.run(2 * MINUTE);
    a.run(6 * MINUTE);
    b.run(6 * MINUTE);
    assert_eq!((a.files().len(), b.files().len()), (23, 23));
    let songs: Vec<String> = {
        use nemora_core::library::{SongScope, SongSort, songs};
        let rows = songs(&a.db.lock().unwrap(), &SongScope::All, &SongSort::TitleAsc, 0, 50).unwrap().rows;
        rows.into_iter().map(|row| row.song_id).collect()
    };

    // A few go by themselves; those after them are too many for one day.
    a.ask(Order::DeleteEverywhere(songs[..2].to_vec()));
    b.run(6 * MINUTE);
    assert_eq!((b.files().len(), b.music().doubted), (21, 0));
    a.ask(Order::DeleteEverywhere(songs[2..22].to_vec()));
    // Where the user said so, nobody asks.
    assert_eq!((a.files().len(), a.music().doubted), (1, 0));
    b.run(6 * MINUTE);
    assert_eq!((b.files().len(), b.music().doubted), (21, 20));

    // They stay, and come back to the device that has lost them.
    b.ask(Order::DeleteHere(false));
    b.run(6 * MINUTE);
    assert_eq!((b.files().len(), b.music().doubted, b.music().stored.songs), (21, 0, 21));
    a.run(6 * MINUTE);
    assert_eq!(a.files().len(), 21);

    a.ask(Order::DeleteEverywhere(songs[2..22].to_vec()));
    b.run(6 * MINUTE);
    assert_eq!((b.files().len(), b.music().doubted), (21, 20));
    b.ask(Order::DeleteHere(true));
    assert_eq!((b.files().len(), b.music().doubted), (1, 0));
}

#[test]
fn a_song_deleted_everywhere_goes_from_all_devices_and_from_the_storage() {
    let (hub, mut a, mut b) = two(3);
    a.ask(Order::SendMusic(true));
    b.ask(Order::TakeMusic(Wish::All));
    b.ask(Order::Sync);
    b.run(2 * MINUTE);
    a.run(6 * MINUTE);
    assert_eq!((a.music().stored, b.music().stored), (load(3), load(3)));
    // 1, 2 and 3, as the storage names them.
    let songs = {
        use nemora_core::library::{SongScope, SongSort, songs};
        let rows = songs(&a.db.lock().unwrap(), &SongScope::All, &SongSort::TitleAsc, 0, 10).unwrap().rows;
        let mut rows: Vec<_> = rows.into_iter().map(|row| (row.title, row.song_id)).collect();
        rows.sort();
        rows.into_iter().map(|(_, song)| song).collect::<Vec<_>>()
    };

    // The system of B asks its user first about one of the two.
    b.locked.lock().unwrap().push("2.wav");
    a.ask(Order::DeleteEverywhere(songs[..2].to_vec()));
    assert_eq!((a.files(), a.music().bin.len(), a.music().stored), (vec!["3.wav".to_owned()], 2, load(1)));
    b.run(6 * MINUTE);
    assert_eq!((b.files().len(), b.music().to_delete.len(), b.music().bin.len()), (2, 1, 2));
    b.locked.lock().unwrap().clear();
    b.ask(Order::Carry);
    assert_eq!((b.files().len(), b.music().to_delete.len()), (1, 0));

    // One of them was a mistake; A takes no music, but this is its own.
    let pieces = hub.lock().unwrap().pieces.len();
    b.ask(Order::Restore(songs[..1].to_vec()));
    a.run(6 * MINUTE);
    assert_eq!((a.files().len(), b.files().len(), hub.lock().unwrap().pieces.len()), (2, 2, pieces));

    // The other goes for good.
    a.ask(Order::EmptyBin(songs[1..2].to_vec()));
    assert_eq!((a.music().bin.len(), hub.lock().unwrap().pieces.len()), (0, pieces - 1));
    b.run(6 * MINUTE);
    assert_eq!((b.music().bin.len(), b.music().stored, b.music().problem), (0, load(2), None));

    // A piece is lost: who has the song sends it again within a day.
    let lost = hub.lock().unwrap().pieces.keys().find(|name| name.starts_with("audio")).unwrap().clone();
    hub.lock().unwrap().pieces.remove(&lost);
    wait(25 * 60 * MINUTE);
    a.ask(Order::Sync);
    a.run(MINUTE);
    assert!(hub.lock().unwrap().pieces.contains_key(&lost));
}

#[test]
fn songs_that_are_on_no_device_are_told_of_and_stay() {
    let (hub, mut a, mut b) = two(2);
    a.ask(Order::SendMusic(true));
    std::fs::remove_file(a.root.join("Music/1.wav")).unwrap();
    a.scan();
    a.ask(Order::Sync);
    b.run(6 * MINUTE);
    for pc in [&a, &b] {
        assert_eq!((pc.music().alone.len(), pc.music().stored), (1, load(2)));
    }
    let pieces = hub.lock().unwrap().pieces.len();
    wait(40 * 24 * 60 * MINUTE);
    a.ask(Order::Sync);
    assert_eq!((a.music().alone.len(), hub.lock().unwrap().pieces.len()), (1, pieces));
}
