//! The music of Nemora Cloud Sync: what this device gives and what it takes, when, and how far it is.
//! How a file gets there and back is `nemora_core::sync::music`.
//!
//! It has a thread of its own, for a batch takes half a minute and a whole library hours, and what was
//! played should not wait for that. It moves only when the other thread has just heard from the
//! storage, so it never sends what is known to be there, and it stops within a moment when the user
//! says something else. A batch that did not end is begun again, nothing else is lost.

use std::collections::{HashMap, HashSet, VecDeque};
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use nemora_core::db::Db;
use nemora_core::settings;
use nemora_core::sync::SyncError;
pub use nemora_core::sync::music::Kept as Stored;
use nemora_core::sync::music::{self, Away, Carried, Mine, Pace, Pieces, Wish};
use serde::{Deserialize, Serialize};

use super::access::Access;
use super::{Home, Message, OpenMusic, Order, Problem, STEP, Status, Worker, now_ms, say, with_open};

/// `settings_device` key of what the user chose.
const KEPT: &str = "cloud.music";
const MINUTE: i64 = 60_000;
/// The library is left to be quiet for so long before its files are looked at, but not longer.
const QUIET: i64 = MINUTE;
const LONGEST: i64 = 5 * MINUTE;
/// What the others said may be so old when music moves.
const FRESH: i64 = 15 * MINUTE;
/// On a long way the others are told this often what is there already.
const TOLD: i64 = 10 * MINUTE;
const AGAIN: [i64; 5] = [MINUTE, 2 * MINUTE, 5 * MINUTE, 10 * MINUTE, 30 * MINUTE];
/// A song that did not go is not tried again before this, unless the user asks.
const FAILED: i64 = 60 * MINUTE;
/// What one push takes as long as no speed is known.
const FIRST: u64 = 48 << 20;
/// At the end of a round the line is not full, and a new token begins one anew.
const ROUND: u64 = 16 << 30;
/// What nobody needs in the storage is looked for this often.
const TIDY: i64 = 24 * 60 * MINUTE;
/// Stays free on the disk.
const SPARE: u64 = 1 << 30;
/// How many of the songs that did not go are named.
const NAMED: usize = 50;

/// What the thread of the music is told.
pub(super) enum Errand {
    Order(Order),
    /// The storage has just been heard. `has_new`: there are other files in it. `is_asked`: the user
    /// wants everything done now.
    Synced {
        has_new: bool,
        is_asked: bool,
    },
    /// The account and the repository are forgotten.
    Left,
    /// Nobody looks and nothing plays.
    Rest,
    Finish(Sender<()>),
}

impl Errand {
    /// Whether a batch that is under way has to be dropped for it.
    fn stops(&self) -> bool {
        match self {
            Self::Synced { .. } => false,
            Self::Left | Self::Rest | Self::Finish(_) => true,
            Self::Order(order) => match order {
                Order::SendMusic(_)
                | Order::TakeMusic(_)
                | Order::MusicInto(_)
                | Order::Settle { .. }
                | Order::Carry
                | Order::PauseMusic(_)
                | Order::DeleteEverywhere(_)
                | Order::DeleteHere(_)
                | Order::Restore(_)
                | Order::EmptyBin(_)
                | Order::Leave => true,
                Order::SetAutomatic(is_automatic) => !is_automatic,
                _ => false,
            },
        }
    }
}

/// So many songs, and what they weigh.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Load {
    pub songs: usize,
    pub bytes: u64,
}

/// More songs than this in a day are not deleted by the word of another device alone.
const MANY: usize = 20;

impl Load {
    /// Of songs that only have other tags the sound does not move, and the rest is next to nothing.
    fn to_send(songs: &[Mine]) -> Self {
        Self { songs: songs.len(), bytes: songs.iter().map(Mine::new_len).sum() }
    }

    fn away(songs: &[Away]) -> Self {
        Self { songs: songs.len(), bytes: songs.iter().map(|away| away.size).sum() }
    }
}

/// How the files here and in the storage stand to each other.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Weighed {
    pub same: usize,
    /// New ones and those with tags that were edited here.
    pub to_send: Load,
    /// Their tags were edited on another device.
    pub to_change: usize,
    /// The tags are not the same and never were: the user says which are right.
    pub different: usize,
    /// In the storage and not here, and what of it is wanted here.
    pub away: Load,
    pub wanted: Load,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Way {
    /// The files here are read, to know what they are.
    Looking,
    Sending,
    Taking,
    /// Files that are here get other tags.
    Changing,
}

/// What moves at this moment.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Moving {
    pub way: Way,
    pub done: Load,
    pub all: Load,
    /// Bytes a second, as of late; 0 while nobody can say.
    pub speed: u64,
}

impl Moving {
    pub(super) fn looking() -> Self {
        Self { way: Way::Looking, done: Load::default(), all: Load::default(), speed: 0 }
    }
}

/// What the page shows of the music.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Music {
    pub sends: bool,
    pub wish: Wish,
    /// Where what comes is put; `None` when the library has no folder.
    pub folder: Option<PathBuf>,
    pub is_paused: bool,
    /// `None` until the files were looked at.
    pub weighed: Option<Weighed>,
    pub moving: Option<Moving>,
    /// There is something to do, and the connection is not one for gigabytes.
    pub waits: bool,
    pub problem: Option<Problem>,
    /// Songs that did not go, and why.
    pub failed: Vec<(String, String)>,
    /// Files that would get other tags if the user allowed it ([`Order::Carry`]).
    pub locked: Arc<[PathBuf]>,
    /// Files of songs that were deleted everywhere, which go when the user allows it to the system.
    pub to_delete: Arc<[PathBuf]>,
    /// So many songs were deleted on another device that the user is asked first ([`Order::DeleteHere`]).
    pub doubted: usize,
    /// All songs in the storage.
    pub stored: Load,
    /// Those of them that are on no device.
    pub alone: Arc<[Stored]>,
    /// Deleted everywhere, and still to be had.
    pub bin: Arc<[Stored]>,
}

/// What the user chose, between the starts.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct Kept {
    sends: bool,
    wish: Wish,
    /// When: what is deleted here later does not come back by itself.
    chosen_at: i64,
    folder: Option<PathBuf>,
    is_paused: bool,
    /// The user took the others' tags, though nothing else is taken here, and not all are here yet.
    takes_tags: bool,
    /// When what nobody needs was last taken out of the storage.
    tidied_at: i64,
    /// Songs deleted here by the word of other devices, and since when they are counted.
    obeyed: (i64, usize),
}

/// The way under way: what is told of it, and whether somebody wants it to stop.
struct Road {
    home: Arc<dyn Home>,
    status: Arc<Mutex<Status>>,
    errands: Receiver<Errand>,
    /// What came in while something moved.
    put_off: VecDeque<Errand>,
    moving: Moving,
    /// Bytes that have gone by in this batch, beyond those that are done, and what the songs that are
    /// next weigh.
    batch: u64,
    ahead: Vec<u64>,
    shown: Instant,
    looked: Instant,
    /// Bytes that have gone by since the way began, and how many there were when, for the speed.
    gone: u64,
    marks: VecDeque<(Instant, u64)>,
}

impl Road {
    fn begin(&mut self, way: Way, all: Load) {
        self.moving = Moving { way, done: Load::default(), all, speed: 0 };
        (self.batch, self.gone, self.shown) = (0, 0, Instant::now());
        self.marks = VecDeque::from([(self.shown, 0)]);
        self.ahead.clear();
        // Looking is mostly over before anybody could read what it says.
        if way != Way::Looking {
            self.show();
        }
    }

    fn show(&mut self) {
        self.shown = Instant::now();
        let mut moving = self.moving.clone();
        moving.done.bytes = (moving.done.bytes + self.batch).min(moving.all.bytes);
        let mut left = self.batch;
        let is_whole = |size: &&u64| left.checked_sub(**size).map(|rest| left = rest).is_some();
        moving.done.songs += self.ahead.iter().take_while(is_whole).count();
        say(&self.status, self.home.as_ref(), |status| status.music.moving = Some(moving));
    }

    /// So many songs of the batch are done with, and so much of what was to go.
    fn batch_is_done(&mut self, done: Load) {
        self.moving.done.songs += done.songs;
        self.moving.done.bytes += done.bytes;
        self.batch = 0;
        self.ahead.drain(..done.songs.min(self.ahead.len()));
        self.show();
    }

    /// More bytes have gone by. Whether to go on.
    fn goes_on(&mut self, more: u64) -> bool {
        const SHOWN_EVERY: Duration = Duration::from_millis(400);
        const LOOKED_EVERY: Duration = Duration::from_secs(2);
        const REMEMBERED: Duration = Duration::from_secs(15);
        const MUCH: u64 = 32 << 20;
        self.put_off.extend(self.errands.try_iter());
        if self.put_off.iter().any(Errand::stops) {
            return false;
        }
        self.batch += more;
        self.gone += more;
        let now = Instant::now();
        if self.moving.way != Way::Looking && now - self.looked >= LOOKED_EVERY {
            self.looked = now;
            if !self.home.may_carry() {
                return false;
            }
        }
        if now - self.shown >= SHOWN_EVERY {
            self.marks.push_back((now, self.gone));
            while self.marks.len() > 2 && now - self.marks[0].0 > REMEMBERED {
                self.marks.pop_front();
            }
            let (first, before) = self.marks[0];
            let seconds = (now - first).as_secs_f64();
            // A way begins with small questions and slow connections, which say nothing of its speed.
            if seconds >= 12.0 || seconds >= 4.0 && self.gone >= MUCH {
                self.moving.speed = ((self.gone - before) as f64 / seconds) as u64;
            }
            self.show();
        }
        true
    }
}

pub(super) struct Carrier {
    home: Arc<dyn Home>,
    access: Arc<Access>,
    status: Arc<Mutex<Status>>,
    open: OpenMusic,
    /// To the other thread.
    data: Sender<Message>,
    kept: Kept,
    road: Road,
    /// With the address and the token it was opened with.
    storage: Option<((String, String), Box<dyn Pieces + Send>)>,
    /// The library's revision, and the first and the last change that was not looked at yet.
    revision: u64,
    changed: Option<(i64, i64)>,
    /// When to look next; `None`: when something happens.
    due: Option<i64>,
    /// When the storage was last heard, and whether it was asked for that.
    heard: Option<i64>,
    waits_to_hear: bool,
    /// There was something to carry, and the connection was not one for it.
    waits_for_road: bool,
    is_asked: bool,
    is_resting: bool,
    /// The user's word on the songs that are different, to be done.
    settled: Option<bool>,
    /// Songs that are not whole in the storage.
    lacking: HashSet<String>,
    /// Songs that came and that the library has not seen yet.
    came: HashSet<String>,
    /// Songs deleted elsewhere that wait for the user's word, and those it was given for.
    doubted: HashSet<String>,
    allowed: HashSet<String>,
    failed: HashMap<String, i64>,
    failures: usize,
    /// Bytes for one push, as the last ones went.
    push: u64,
    told: i64,
    pub(super) now: fn() -> i64,
}

/// Why a way ended before its end.
enum End {
    /// Somebody said something, or the connection is another one.
    Stopped,
    Problem(Problem),
}

impl From<Problem> for End {
    fn from(problem: Problem) -> Self {
        match problem {
            Problem::Stopped => Self::Stopped,
            problem => Self::Problem(problem),
        }
    }
}

impl From<SyncError> for End {
    fn from(error: SyncError) -> Self {
        Problem::from(error).into()
    }
}

impl Carrier {
    pub fn new(worker: &Worker, open: OpenMusic, data: Sender<Message>, errands: Receiver<Errand>) -> Self {
        let (home, status) = (Arc::clone(&worker.home), Arc::clone(&worker.status));
        let mut kept = Kept::default();
        let read = home.library(&mut |db| {
            kept = settings::device(db, KEPT)?.and_then(|v| serde_json::from_value(v).ok()).unwrap_or_default();
            Ok(())
        });
        if let Err(error) = read {
            log::warn!("cloud music: what was kept: {error}");
        }
        let now = Instant::now();
        let road = Road {
            home: Arc::clone(&home),
            status: Arc::clone(&status),
            errands,
            put_off: VecDeque::new(),
            moving: Moving::looking(),
            batch: 0,
            ahead: Vec::new(),
            shown: now,
            looked: now,
            gone: 0,
            marks: VecDeque::new(),
        };
        let carrier = Self {
            revision: home.revision(),
            // Everything else that begins with the application goes first.
            due: Some(now_ms() + home.settles_in() + MINUTE),
            home,
            access: Arc::clone(&worker.access),
            status,
            open,
            data,
            kept,
            road,
            storage: None,
            changed: None,
            heard: None,
            waits_to_hear: false,
            waits_for_road: false,
            is_asked: false,
            is_resting: false,
            settled: None,
            lacking: HashSet::new(),
            came: HashSet::new(),
            doubted: HashSet::new(),
            allowed: HashSet::new(),
            failed: HashMap::new(),
            failures: 0,
            push: FIRST,
            told: 0,
            now: now_ms,
        };
        carrier.show_choice();
        carrier
    }

    pub fn run(mut self) {
        loop {
            let next = match self.road.put_off.pop_front() {
                Some(errand) => Ok(errand),
                None if self.is_idle() => self.road.errands.recv().map_err(|_| RecvTimeoutError::Disconnected),
                None => self.road.errands.recv_timeout(STEP),
            };
            match next {
                Ok(Errand::Finish(done)) => {
                    let _ = done.send(());
                    return;
                }
                Ok(errand) => self.obey(errand),
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return,
            }
            // Several words of the user, one after another, are one.
            if self.road.put_off.is_empty() {
                self.step();
            }
        }
    }

    /// Who does not sync costs nothing.
    fn is_idle(&self) -> bool {
        self.is_resting || self.access.place().is_none() || !self.access.is_signed_in()
    }

    fn say(&self, change: impl FnOnce(&mut Music)) {
        say(&self.status, self.home.as_ref(), |status| change(&mut status.music));
    }

    fn show_choice(&self) {
        let folder = self.home.music_folder(self.kept.folder.as_deref()).map(|(path, _)| path);
        self.say(|music| {
            (music.sends, music.wish, music.is_paused) = (self.kept.sends, self.kept.wish.clone(), self.kept.is_paused);
            music.folder = folder;
        });
    }

    fn keep(&mut self, change: impl FnOnce(&mut Kept)) {
        change(&mut self.kept);
        let kept = serde_json::to_value(&self.kept).unwrap_or_default();
        if let Err(error) = self.home.library(&mut |db| Ok(settings::set_device(db, KEPT, &kept)?)) {
            log::warn!("cloud music: the choice was not kept: {error}");
        }
    }

    /// Keeps what the user has just said and does it at once.
    fn choose(&mut self, change: impl FnOnce(&mut Kept)) {
        self.keep(change);
        self.show_choice();
        self.say(|music| music.moving = None);
        self.failed.clear();
        self.due = Some((self.now)());
    }

    pub fn obey(&mut self, errand: Errand) {
        let now = (self.now)();
        match errand {
            Errand::Order(order) => match order {
                Order::SendMusic(sends) => self.choose(|kept| kept.sends = sends),
                Order::TakeMusic(wish) => {
                    // One that came a moment ago may be deleted already; one that is there is not fetched twice.
                    self.came.clear();
                    self.choose(|kept| (kept.wish, kept.chosen_at) = (wish, now));
                }
                Order::MusicInto(folder) => self.choose(|kept| kept.folder = Some(folder)),
                Order::PauseMusic(is_paused) => self.choose(|kept| kept.is_paused = is_paused),
                Order::Settle { is_mine } => (self.settled, self.due) = (Some(is_mine), Some(now)),
                Order::Carry => (self.is_asked, self.waits_to_hear, self.due) = (true, false, Some(now)),
                Order::DeleteEverywhere(songs) => self.change_bin(|db| music::discard(db, &songs)),
                Order::DeleteHere(goes) => {
                    let songs = std::mem::take(&mut self.doubted);
                    match goes {
                        true => {
                            self.allowed.extend(songs);
                            self.due = Some(now);
                        }
                        false => self.change_bin(|db| music::keep_here(db, &songs)),
                    }
                    self.say(|music| music.doubted = 0);
                }
                Order::Restore(songs) => {
                    self.is_asked = true;
                    self.change_bin(|db| music::restore(db, &songs));
                }
                Order::EmptyBin(songs) => {
                    self.change_bin(|db| music::empty(db, &songs));
                    // The pieces go when the others can know of it.
                    self.waits_to_hear = true;
                    self.keep(|kept| kept.tidied_at = 0);
                }
                Order::SetAutomatic(_) => self.due = Some(now),
                Order::Woke => {
                    self.is_resting = false;
                    if self.failures > 0 {
                        self.due = Some(now);
                    }
                }
                Order::Hidden => self.is_resting = false,
                // Until it is done.
                Order::Leave => self.due = None,
                _ => {}
            },
            Errand::Synced { has_new, is_asked } => {
                self.heard = Some(now);
                self.is_asked |= is_asked;
                let is_first = self.is_unweighed();
                if std::mem::take(&mut self.waits_to_hear) || has_new || is_asked || is_first {
                    self.due = Some(now);
                }
            }
            Errand::Left => {
                self.choose(|kept| *kept = Kept::default());
                (self.storage, self.due, self.heard, self.settled) = (None, None, None, None);
                self.lacking.clear();
                self.came.clear();
                self.doubted.clear();
                self.allowed.clear();
                self.say(|music| *music = Music::default());
            }
            Errand::Rest => self.is_resting = true,
            Errand::Finish(_) => {}
        }
    }

    /// The user's word on what is in the storage; the others hear of it at once.
    fn change_bin(&mut self, change: impl Fn(&mut Db) -> Result<(), SyncError>) {
        match self.home.library(&mut |db| change(db)) {
            Ok(()) => {
                self.due = Some((self.now)());
                let _ = self.data.send(Message::Carried);
            }
            Err(error) => self.say(|music| music.problem = Some(error.into())),
        }
    }

    /// Everything that was said meanwhile.
    #[cfg(test)]
    pub fn hear(&mut self) {
        let mut said = std::mem::take(&mut self.road.put_off);
        said.extend(self.road.errands.try_iter());
        for errand in said {
            self.obey(errand);
        }
    }

    /// The application was started at this moment.
    #[cfg(test)]
    pub fn begin_at(&mut self, now: i64) {
        self.due = Some(now + MINUTE);
    }

    fn is_unweighed(&self) -> bool {
        self.status.lock().unwrap_or_else(PoisonError::into_inner).music.weighed.is_none()
    }

    pub fn step(&mut self) {
        if self.is_idle() {
            return;
        }
        let (now, revision) = ((self.now)(), self.home.revision());
        if revision != self.revision {
            self.revision = revision;
            self.changed = Some((self.changed.map_or(now, |(first, _)| first), now));
        }
        // The clock was set back.
        if self.changed.is_some_and(|(first, last)| now < first || now < last) {
            self.changed = Some((now, now));
        }
        if self.changed.is_some_and(|(first, last)| now - last >= QUIET || now - first >= LONGEST) {
            self.due = Some(self.due.map_or(now, |due| due.min(now)));
        }
        if self.waits_for_road && self.home.may_carry() {
            self.due = Some(now);
        }
        let is_due = self.due.is_some_and(|due| now >= due || due - now > AGAIN[AGAIN.len() - 1]);
        if !is_due {
            return;
        }
        (self.due, self.changed, self.waits_for_road) = (None, None, false);
        match self.pass() {
            Ok(()) => {
                self.failures = 0;
                self.say(|music| (music.moving, music.problem) = (None, None));
            }
            Err(End::Stopped) => {
                self.due = Some(now);
                self.say(|music| music.moving = None);
            }
            Err(End::Problem(problem)) => {
                log::warn!("cloud music: {problem:?}");
                if problem.will_pass() {
                    self.due = Some((self.now)() + AGAIN[self.failures.min(AGAIN.len() - 1)]);
                    self.failures += 1;
                }
                self.say(|music| (music.moving, music.problem) = (None, Some(problem)));
            }
        }
    }

    /// Looks what there is to do, and does it.
    fn pass(&mut self) -> Result<(), End> {
        let (is_automatic, is_known) = {
            let status = self.status.lock().unwrap_or_else(PoisonError::into_inner);
            (status.is_automatic, status.synced_at.is_some())
        };
        // What the storage has is not known yet.
        if !is_known {
            return Ok(());
        }
        let todo = self.weigh()?;
        let is_asked = std::mem::take(&mut self.is_asked);
        if todo.is_empty() && !self.kept.is_paused && (is_automatic || is_asked) {
            self.tidy()?;
        }
        if todo.is_empty() || self.kept.is_paused || !(is_automatic || is_asked) {
            self.say(|music| music.waits = false);
            return Ok(());
        }
        let (now, may_carry) = ((self.now)(), self.home.may_carry());
        self.say(|music| music.waits = !may_carry);
        if !may_carry {
            (self.waits_for_road, self.is_asked) = (true, is_asked);
            return Ok(());
        }
        if self.heard.is_none_or(|heard| now < heard || now - heard > FRESH) {
            self.is_asked = is_asked;
            if !std::mem::replace(&mut self.waits_to_hear, true) {
                let _ = self.data.send(Message::Carried);
            }
            return Ok(());
        }
        self.told = now;
        self.say(|music| music.failed.clear());
        let done = self.carry(todo);
        // Also when it ended early: what is there is there.
        let _ = self.data.send(Message::Carried);
        if matches!(done, Err(End::Stopped)) {
            self.is_asked = is_asked;
        }
        done?;
        self.lacking.clear();
        self.weigh()?;
        // By then the library has looked at what came.
        if !self.came.is_empty() {
            self.due = Some((self.now)() + MINUTE);
        }
        Ok(())
    }

    /// Once a day, when nothing else is to do: takes out of the storage what nobody needs, and looks
    /// whether everything else is there.
    fn tidy(&mut self) -> Result<(), End> {
        let now = (self.now)();
        let is_heard = self.heard.is_some_and(|heard| (0..=FRESH).contains(&(now - heard)));
        if !is_heard || (0..TIDY).contains(&(now - self.kept.tidied_at)) {
            return Ok(());
        }
        let place = self.access.place().ok_or(End::Stopped)?;
        let home = Arc::clone(&self.home);
        let library = |work: &mut dyn FnMut(&mut _) -> _| home.library(work);
        let (gone, lacking) = with_open(&self.access, now, &place, &mut self.storage, self.open.as_ref(), |storage| {
            Ok((music::clean(&library, storage.as_mut())?, music::lacking(&library, storage.as_mut())?))
        })?;
        if gone + lacking.len() > 0 {
            log::info!("cloud music: {gone} pieces nobody needs are gone, {} songs are not whole", lacking.len());
        }
        self.keep(|kept| kept.tidied_at = now);
        if !lacking.is_empty() {
            self.due = Some(now);
        }
        self.lacking = lacking;
        Ok(())
    }

    /// What of the songs deleted everywhere may go without a question. A storage that was spoiled, or a
    /// device in wrong hands, does not empty the folders of all the others.
    fn undoubted(&mut self, mut songs: Vec<Mine>, by_others: &HashSet<String>) -> Vec<Mine> {
        let now = (self.now)();
        let (since, before) = self.kept.obeyed;
        let is_today = (0..TIDY).contains(&(now - since));
        let before = if is_today { before } else { 0 };
        self.allowed.retain(|song| by_others.contains(song));
        let asks = |mine: &Mine| by_others.contains(&mine.song) && !self.allowed.contains(&mine.song);
        let told: HashSet<String> = songs.iter().filter(|mine| asks(mine)).map(|mine| mine.song.clone()).collect();
        if told.len() + before > MANY {
            songs.retain(|mine| !told.contains(&mine.song));
            self.doubted = told;
            return songs;
        }
        self.doubted.clear();
        if !told.is_empty() {
            // Files that wait for the system's word are not counted again when it comes.
            let count = before + told.len();
            self.allowed.extend(told);
            self.keep(|kept| kept.obeyed = (if is_today { since } else { now }, count));
        }
        songs
    }

    /// Deletes what the user has deleted everywhere; what waits for a word to the system.
    fn delete(&mut self, files: &[Mine]) -> Vec<PathBuf> {
        let files: Vec<PathBuf> = files.iter().map(|mine| mine.file.clone()).filter(|file| file.exists()).collect();
        if files.is_empty() {
            return files;
        }
        let locked = self.home.locked(&files);
        let is_locked: HashSet<&PathBuf> = locked.iter().collect();
        let free: Vec<PathBuf> = files.into_iter().filter(|file| !is_locked.contains(file)).collect();
        if !free.is_empty() {
            self.home.delete_files(&free);
            self.home.music_came();
            // One that is open somewhere cannot go yet.
            if free.iter().any(|file| file.exists()) {
                self.due = Some((self.now)() + AGAIN[2]);
            }
        }
        locked
    }

    fn weigh(&mut self) -> Result<Todo, End> {
        let road = &mut self.road;
        road.begin(Way::Looking, Load::default());
        let home = Arc::clone(&self.home);
        music::look_at_files(&|work| home.library(work), &mut |more| road.goes_on(more))?;
        let settled = self.settled.take();
        let (mut standing, mut wanted): (music::Standing, Vec<Away>) = Default::default();
        let (mut stored, mut alone, mut bin) = Default::default();
        let mut by_others = HashSet::new();
        self.home.library(&mut |db| {
            standing = music::standing(db, &self.lacking)?;
            if let Some(is_mine) = settled {
                let songs = [&standing.different[..], &standing.to_change[..]].concat();
                music::settle(db, &songs, is_mine)?;
                standing = music::standing(db, &self.lacking)?;
            }
            wanted = music::wanted(db, standing.away.clone(), &self.kept.wish, self.kept.chosen_at)?;
            stored = music::stored(db)?;
            by_others = music::deleted_by_others(db)?;
            (alone, bin) = (music::on_no_device(db)?, music::in_bin(db)?);
            Ok(())
        })?;
        let goes = self.undoubted(standing.to_delete, &by_others);
        let to_delete = self.delete(&goes);
        let doubted = self.doubted.len();
        let takes_tags = settled.map_or(self.kept.takes_tags, |is_mine| !is_mine) && !standing.to_change.is_empty();
        if takes_tags != self.kept.takes_tags {
            self.keep(|kept| kept.takes_tags = takes_tags);
        }
        let to_change = standing.to_change.len();
        if !takes_tags && self.kept.wish == Wish::Nothing {
            standing.to_change.clear();
        }
        let files: Vec<PathBuf> = standing.to_change.iter().map(|mine| mine.file.clone()).collect();
        let locked = if files.is_empty() { files } else { self.home.locked(&files) };
        let is_locked: HashSet<&PathBuf> = locked.iter().collect();
        standing.to_change.retain(|mine| !is_locked.contains(&mine.file));
        let away: HashSet<&str> = standing.away.iter().map(|away| away.song.as_str()).collect();
        self.came.retain(|song| away.contains(song.as_str()));
        wanted.retain(|away: &Away| !self.came.contains(&away.song));
        let weighed = Weighed {
            same: standing.same,
            to_send: Load::to_send(&standing.to_send),
            to_change,
            different: standing.different.len(),
            away: Load::away(&standing.away),
            wanted: Load::away(&wanted),
        };
        self.show_choice();
        self.say(|music| {
            (music.weighed, music.moving, music.locked) = (Some(weighed), None, locked.into());
            (music.to_delete, music.alone, music.bin) = (to_delete.into(), alone.into(), bin.into());
            music.doubted = doubted;
            music.stored = Load { songs: stored.0, bytes: stored.1 };
        });
        let now = (self.now)();
        self.failed.retain(|_, at| (0..FAILED).contains(&(now - *at)));
        let goes = |song: &String| self.is_asked || !self.failed.contains_key(song);
        Ok(Todo {
            change: standing.to_change.into_iter().filter(|mine| goes(&mine.song)).collect(),
            take: wanted.into_iter().filter(|away| goes(&away.song)).collect(),
            send: standing.to_send.into_iter().filter(|mine| self.kept.sends && goes(&mine.song)).collect(),
        })
    }

    /// Moves everything there is to move. What is waited for here goes before what others wait for.
    fn carry(&mut self, todo: Todo) -> Result<(), End> {
        let place = self.access.place().ok_or(End::Stopped)?;
        if !todo.change.is_empty() {
            self.road.begin(Way::Changing, Load { songs: todo.change.len(), bytes: 0 });
            let home = Arc::clone(&self.home);
            let replace = |file: &std::path::Path, make: &mut super::MakeFile| home.replace_file(file, make);
            let song = |mine: &Mine| (mine.song.clone(), 0);
            self.batches(&place, &todo.change, song, |library, storage, songs, _, watch| {
                music::change(library, storage, songs, &replace, watch)
            })?;
            self.home.music_came();
        }
        if !todo.take.is_empty() {
            let all = Load::away(&todo.take);
            let found = self.home.music_folder(self.kept.folder.as_deref());
            let (_, folder) = found.ok_or(End::Problem(Problem::NoFolder))?;
            if let Some(room) = folder.room().filter(|room| *room < all.bytes + SPARE) {
                return Err(End::Problem(Problem::NoRoom(all.bytes + SPARE - room)));
            }
            self.road.begin(Way::Taking, all);
            let song = |away: &Away| (away.song.clone(), away.size);
            self.batches(&place, &todo.take, song, |library, storage, songs, _, watch| {
                music::take(library, storage, songs, folder.as_ref(), watch)
            })?;
        }
        if !todo.send.is_empty() {
            self.road.begin(Way::Sending, Load::to_send(&todo.send));
            let this = self.home.device();
            let song = |mine: &Mine| (mine.song.clone(), mine.new_len());
            self.batches(&place, &todo.send, song, |library, storage, songs, pace, watch| {
                music::send(library, storage, songs, &this, pace, watch)
            })?;
        }
        Ok(())
    }

    /// Does `work` with the songs from the front until none is left. `song` tells the id of one and how
    /// much it adds to the way.
    fn batches<T>(
        &mut self,
        place: &str,
        songs: &[T],
        song: impl Fn(&T) -> (String, u64),
        work: impl Fn(music::Library, &mut dyn Pieces, &[T], Pace, music::Watch) -> Result<Carried, SyncError>,
    ) -> Result<(), End> {
        let way = self.road.moving.way;
        if self.road.moving.all.bytes > 0 {
            self.road.ahead = songs.iter().map(|one| song(one).1).collect();
        }
        let mut left = songs;
        while !left.is_empty() {
            let (home, road, now) = (Arc::clone(&self.home), &mut self.road, self.now);
            let (told, data) = (&mut self.told, &self.data);
            let pace = Pace { push: self.push, round: ROUND };
            let carried =
                with_open(&self.access, (self.now)(), place, &mut self.storage, self.open.as_ref(), |storage| {
                    let library = |work: &mut dyn FnMut(&mut _) -> _| home.library(work);
                    work(&library, storage.as_mut(), left, pace, &mut |more| {
                        if now() - *told >= TOLD {
                            *told = now();
                            let _ = data.send(Message::Carried);
                        }
                        road.goes_on(more)
                    })
                });
            let carried = match carried {
                Err(Problem::Stopped) if way == Way::Taking => {
                    // Some of the batch may be whole already.
                    self.home.music_came();
                    return Err(End::Stopped);
                }
                carried => carried?,
            };
            let (done, rest) = left.split_at(carried.looked_at.clamp(1, left.len()));
            left = rest;
            let bytes = done.iter().map(|one| song(one).1).sum();
            self.road.batch_is_done(Load { songs: done.len(), bytes });
            self.push = carried.push.unwrap_or(self.push);
            self.note_failed(&carried.failed);
            if way == Way::Taking {
                let came = done.iter().map(|one| song(one).0).filter(|song| !self.failed.contains_key(song));
                self.came.extend(came);
                self.home.music_came();
            }
        }
        Ok(())
    }

    fn note_failed(&mut self, failed: &[(String, String)]) {
        if failed.is_empty() {
            return;
        }
        let now = (self.now)();
        let mut named = Vec::new();
        let read = self.home.library(&mut |db| {
            named.clear();
            for (song, reason) in failed {
                named.push((music::name_of(db, song)?, reason.clone()));
            }
            Ok(())
        });
        if let Err(error) = read {
            log::warn!("cloud music: the names of songs: {error}");
        }
        for (name, reason) in &named {
            log::warn!("cloud music: {name}: {reason}");
        }
        self.failed.extend(failed.iter().map(|(song, _)| (song.clone(), now)));
        self.say(|music| {
            music.failed.append(&mut named);
            music.failed.truncate(NAMED);
        });
    }
}

struct Todo {
    change: Vec<Mine>,
    take: Vec<Away>,
    send: Vec<Mine>,
}

impl Todo {
    fn is_empty(&self) -> bool {
        self.change.is_empty() && self.take.is_empty() && self.send.is_empty()
    }
}
