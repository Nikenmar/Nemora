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
        PlainFolder(self.0.clone()).begin(path, size)
    }
    fn has(&self, path: &str, song: &str) -> bool {
        PlainFolder(self.0.clone()).has(path, song)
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
    *b.has_wifi.lock().unwrap() = true;
    b.run(MINUTE);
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
fn without_the_automatic_it_goes_with_the_user() {
    let (hub, mut a, _b) = two(1);
    a.ask(Order::SetAutomatic(false));
    a.ask(Order::SendMusic(true));
    a.run(30 * MINUTE);
    assert!(hub.lock().unwrap().pieces.is_empty());
    a.ask(Order::Sync);
    assert_eq!((hub.lock().unwrap().puts, a.weighed().same), (1, 1));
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
