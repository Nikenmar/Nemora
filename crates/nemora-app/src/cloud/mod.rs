//! Nemora Cloud Sync as an application has it: signing in, the repository, the first meeting, and
//! from then on a sync now and again. What the libraries do with each other is `nemora_core::sync`.
//!
//! All of it happens on two threads of its own: one for what is known of the music, which is little
//! and urgent, and one for the [`music`] itself. The application gives them a [`Home`] (the library, a
//! place for the token, ears) and [`Order`]s, and shows their [`Status`].

mod access;
pub mod github;
pub mod music;
pub mod rhythm;
#[cfg(test)]
mod tests;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use nemora_core::covers::CoverStore;
use nemora_core::db::Db;
use nemora_core::settings;
pub use nemora_core::sync::music::Wish;
use nemora_core::sync::music::{Folder, Pieces};
use nemora_core::sync::{self, Device, Git, GitMusic, Report, Storage, SyncError, Trouble};
use serde::{Deserialize, Serialize};

use access::Access;
use github::{Answer, Code, GitHub, Repository};
use music::{Carrier, Errand, Moving, Music};
use rhythm::{Rhythm, Turn};

/// `settings_device` key of what is kept between the starts. The token is not in it.
const KEPT: &str = "cloud";
/// How many of the last syncs are shown.
const PAST: usize = 20;
/// The library's changes are looked at this often.
const STEP: Duration = Duration::from_secs(5);
/// While the user makes a repository and gives access to it, GitHub is asked about it this often, and
/// not longer than this.
const CHOOSING: (i64, i64) = (5_000, 30 * 60_000);

/// What the application is for the cloud.
pub trait Home: Send + Sync + 'static {
    /// Lends the library for writing.
    fn library(&self, work: &mut dyn FnMut(&mut Db) -> Result<(), SyncError>) -> Result<(), SyncError>;
    /// Where the library keeps its pictures.
    fn covers(&self) -> CoverStore;
    /// Grows with every change of the library that somebody could notice.
    fn revision(&self) -> u64;
    /// Copies the library aside, before it meets others for the first time.
    fn back_up(&self) -> Result<(), String>;
    /// The token, kept where only this user of this device can read it.
    fn secret(&self) -> Option<String>;
    fn keep_secret(&self, secret: Option<&str>) -> Result<(), String>;
    fn device(&self) -> Device;
    /// For how long after the start, in ms, everything else goes first.
    fn settles_in(&self) -> i64 {
        5_000
    }
    /// The status is another one.
    fn told(&self);
    /// Something came: what is on the screen is to be read again.
    fn came(&self, report: &Report);
    /// Where the music that comes is put: into this folder, or into the usual one when none was chosen
    /// or it is no folder of the library any more. `None`: there is no place for it.
    fn music_folder(&self, chosen: Option<&Path>) -> Option<(PathBuf, Box<dyn Folder>)>;
    /// Files of songs came or have other tags: the library is to look at its folders, if it does not
    /// by itself.
    fn music_came(&self) {}
    /// Which of these music files may not be changed before the user has allowed it to the system.
    fn locked(&self, _files: &[PathBuf]) -> Vec<PathBuf> {
        Vec::new()
    }
    /// Puts in the place of a music file what a function writes beside it.
    fn replace_file(&self, file: &Path, make: &mut MakeFile) -> nemora_core::Result<()> {
        nemora_core::safe_file::change(file, make)
    }
    /// Deletes music files, to where the user can find them again if there is such a place. What did not
    /// go is still there and is asked for another time.
    fn delete_files(&self, files: &[PathBuf]);
    /// Whether the connection is one for gigabytes.
    fn may_carry(&self) -> bool {
        true
    }
}

/// Writes a file at the path it is given.
pub type MakeFile<'a> = dyn FnMut(&Path) -> nemora_core::Result<()> + 'a;

/// What the user asks for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Order {
    SignIn,
    /// Out of signing in, choosing or meeting, back to how it was.
    Cancel,
    /// Look for repositories again.
    Again,
    /// Takes the repository of this name.
    Choose(String),
    /// Begins to sync with the repository that was looked at.
    Join,
    Sync,
    /// Tells what a sync would do, and does nothing.
    Look,
    SetAutomatic(bool),
    /// Forgets the account and the repository; the library stays as it is on both sides.
    Leave,
    /// The user is back at the window.
    Woke,
    /// The screens are gone, but music goes on: what is played goes out, what is new elsewhere can
    /// wait until somebody looks.
    Hidden,
    /// Whether the music of this device goes into the storage.
    SendMusic(bool),
    /// What comes from there. What was deleted here before comes again.
    TakeMusic(Wish),
    /// The folder it is put into.
    MusicInto(PathBuf),
    /// About songs whose tags were never the same: these of this device are right, or the others.
    Settle {
        is_mine: bool,
    },
    /// What there is to do with the music is to be done now: the user has allowed the files of
    /// [`Music::locked`] to be changed, or the system gives its time for what the user began.
    Carry,
    PauseMusic(bool),
    /// Deletes songs on every device and in the storage, where they are kept in a bin for a while.
    DeleteEverywhere(Vec<String>),
    /// The user's word on [`Music::doubted`]: they go here too, or they stay.
    DeleteHere(bool),
    /// Takes songs out of that bin: they come back to the devices that had them.
    Restore(Vec<String>),
    /// Gives up songs of the bin for good.
    EmptyBin(Vec<String>),
}

enum Message {
    Order(Order),
    /// Music has gone or come: the others are to know of it, and it is to know of the others.
    Carried,
    /// Nobody looks and nothing plays; answered with whether something still waits to go out.
    Rest(Sender<bool>),
    /// The last sync before the application goes.
    Finish(Sender<()>),
}

#[derive(Debug, Clone, PartialEq)]
pub enum Stage {
    Off,
    /// The user types this code on GitHub.
    Code {
        code: String,
        page: String,
    },
    /// Signed in; a repository is to be chosen, or made and opened to Nemora first.
    Choosing {
        repositories: Vec<Repository>,
        new_repository: String,
        give_access: String,
    },
    /// What there is and what would come and go; `None` while it is looked at.
    Meeting {
        seen: Option<Seen>,
    },
    On,
}

/// What is being done at this moment.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Doing {
    Asking,
    Looking,
    Syncing,
}

/// Why something did not go; [`Problem::key`] names the words for it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Problem {
    /// The network, or GitHub is not itself.
    Away(String),
    SignIn,
    NoAccess(String),
    Refused(String),
    Odd(String),
    /// The repository holds something else.
    NotOurs,
    /// Another device has a newer Nemora.
    TooNew,
    Broken(String),
    Behind,
    Busy,
    /// The library itself.
    Library(String),
    /// The user said no on GitHub, or the code has ended.
    Denied,
    TooLate,
    /// The library has no folder the music could be put into.
    NoFolder,
    /// So many bytes are missing on the disk.
    NoRoom(u64),
    /// Somebody wanted it to stop: nothing is wrong, and nobody is told.
    Stopped,
}

impl Problem {
    pub fn key(&self) -> &'static str {
        match self {
            Self::Away(_) => "away",
            Self::SignIn => "signIn",
            Self::NoAccess(_) => "noAccess",
            Self::Refused(_) => "refused",
            Self::Odd(_) => "odd",
            Self::NotOurs => "notOurs",
            Self::TooNew => "tooNew",
            Self::Broken(_) => "broken",
            Self::Behind => "behind",
            Self::Busy => "busy",
            Self::Library(_) => "library",
            Self::Denied => "denied",
            Self::TooLate => "tooLate",
            Self::NoFolder => "noFolder",
            Self::NoRoom(_) => "noRoom",
            Self::Stopped => "away",
        }
    }

    /// What the other side said, in its own words.
    pub fn said(&self) -> Option<&str> {
        match self {
            Self::Away(said) | Self::NoAccess(said) | Self::Refused(said) | Self::Odd(said) => Some(said.as_str()),
            Self::Broken(said) | Self::Library(said) => Some(said.as_str()),
            _ => None,
        }
        .filter(|said| !said.is_empty())
    }

    /// Whether it may be gone the next time, without the user.
    pub fn will_pass(&self) -> bool {
        matches!(self, Self::Away(_) | Self::Odd(_) | Self::Behind | Self::Busy | Self::Library(_) | Self::NoRoom(_))
    }
}

impl From<Trouble> for Problem {
    fn from(trouble: Trouble) -> Self {
        match trouble {
            Trouble::Away(said) => Self::Away(said),
            Trouble::SignIn => Self::SignIn,
            Trouble::NoAccess(said) => Self::NoAccess(said),
            Trouble::Refused(said) => Self::Refused(said),
            Trouble::Odd(said) => Self::Odd(said),
        }
    }
}

impl From<SyncError> for Problem {
    fn from(error: SyncError) -> Self {
        match error {
            SyncError::Storage(trouble) => trouble.into(),
            SyncError::Library(error) => Self::Library(error.to_string()),
            SyncError::NotOurs => Self::NotOurs,
            SyncError::TooNew => Self::TooNew,
            broken @ SyncError::Broken { .. } => Self::Broken(broken.to_string()),
            SyncError::Behind => Self::Behind,
            SyncError::Busy => Self::Busy,
            SyncError::Stopped => Self::Stopped,
        }
    }
}

/// How many of each kind of the storage's records; `doc` stands for playlists, tierlists and settings.
pub type Counts = BTreeMap<String, usize>;

/// What the user knows these kinds as, in the order they are told (`cloudSync.kinds` of the
/// catalogues), each with those of the storage.
const NAMED: [(&str, &[&str]); 10] = [
    ("plays", &["play", "day"]),
    ("edits", &["doc"]),
    ("favorites", &["heart"]),
    ("hidden", &["hidden"]),
    ("lyrics", &["lyrics"]),
    ("versions", &["version", "sound"]),
    ("duels", &["duel"]),
    ("rounds", &["guess"]),
    ("songs", &["song", "lost", "found"]),
    ("music", &["file"]),
];

/// The counts by the names the user knows, without those that are nothing.
pub fn named(counts: &Counts) -> Vec<(&'static str, usize)> {
    let of = |kinds: &[&str]| kinds.iter().filter_map(|kind| counts.get(*kind)).sum::<usize>();
    NAMED.iter().map(|(name, kinds)| (*name, of(kinds))).filter(|(_, count)| *count > 0).collect()
}

/// Copies the library into the profile's `backups`, for [`Home::back_up`].
pub fn back_up(db: &Db, profile: &Path) -> Result<(), String> {
    let folder = profile.join("backups");
    std::fs::create_dir_all(&folder).map_err(|error| error.to_string())?;
    let day = nemora_core::time::local_day(nemora_core::time::now_ms(), 0);
    let names = std::iter::once(String::new()).chain((2..).map(|n| format!("-{n}")));
    let path = names.map(|n| folder.join(format!("nemora-before-sync-{day}{n}.db"))).find(|path| !path.exists());
    path.map_or(Ok(()), |path| db.backup_to(&path).map_err(|error| error.to_string()))
}

/// What was found in the storage, before a sync or instead of one.
#[derive(Debug, Clone, PartialEq)]
pub struct Seen {
    /// This device would be the first.
    pub is_empty: bool,
    pub devices: Vec<Member>,
    pub came: Counts,
    pub went: Counts,
}

/// Another device that takes part.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Member {
    pub name: String,
    /// `desktop` or `phone`.
    pub kind: String,
    /// When it last gave something.
    pub last: i64,
}

/// A sync that brought or sent something, or was asked for.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Past {
    pub at: i64,
    pub came: Counts,
    pub went: Counts,
    /// The playlists and tierlists that both sides had changed.
    #[serde(default)]
    pub merged: Vec<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Status {
    pub stage: Stage,
    pub doing: Option<Doing>,
    pub problem: Option<Problem>,
    pub login: Option<String>,
    pub repository: Option<Repository>,
    pub is_automatic: bool,
    /// When both sides were last found alike.
    pub synced_at: Option<i64>,
    /// The latest first.
    pub past: Vec<Past>,
    /// The answer to [`Order::Look`], until the next sync.
    pub seen: Option<Seen>,
    pub devices: Vec<Member>,
    /// This build can sign in.
    pub is_possible: bool,
    pub music: Music,
}

/// What is kept between the starts.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct Kept {
    login: String,
    repository: Option<Repository>,
    is_automatic: bool,
    synced_at: Option<i64>,
    past: Vec<Past>,
}

impl Default for Kept {
    fn default() -> Self {
        Self { login: String::new(), repository: None, is_automatic: true, synced_at: None, past: Vec::new() }
    }
}

/// Opens the storage at an address with a token.
type Open = Box<dyn Fn(&str, &str) -> Box<dyn Storage + Send> + Send>;
/// Opens the music of the storage.
type OpenMusic = Box<dyn Fn(&str, &str) -> Box<dyn Pieces + Send> + Send>;

pub struct Cloud {
    orders: Sender<Message>,
    errands: Sender<Errand>,
    status: Arc<Mutex<Status>>,
}

impl Cloud {
    pub fn start(home: impl Home, github: GitHub) -> std::io::Result<Self> {
        let open = Box::new(|url: &str, token: &str| Box::new(Git::new(url, token)) as Box<dyn Storage + Send>);
        let music = Box::new(|url: &str, token: &str| Box::new(GitMusic::new(url, token)) as Box<dyn Pieces + Send>);
        let ((orders, asked), (errands, sent)) = (channel(), channel());
        let worker = Worker::new(Arc::new(home), github, open, errands.clone());
        let carrier = Carrier::new(&worker, music, orders.clone(), sent);
        let status = Arc::clone(&worker.status);
        std::thread::Builder::new().name("cloud-sync".into()).spawn(move || worker.run(&asked))?;
        std::thread::Builder::new().name("cloud-music".into()).spawn(move || carrier.run())?;
        Ok(Self { orders, errands, status })
    }

    pub fn status(&self) -> Status {
        self.status.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }

    pub fn order(&self, order: Order) {
        // What was chosen shows at once, though the thread may still have to come to an end somewhere.
        match &order {
            Order::SendMusic(sends) => self.choose(|music| music.sends = *sends),
            Order::TakeMusic(wish) => self.choose(|music| music.wish = wish.clone()),
            Order::MusicInto(folder) => self.choose(|music| music.folder = Some(folder.clone())),
            Order::PauseMusic(is_paused) => self.choose(|music| music.is_paused = *is_paused),
            _ => {}
        }
        // The music is told first: it may have to stop before the other thread changes something.
        let _ = self.errands.send(Errand::Order(order.clone()));
        let _ = self.orders.send(Message::Order(order));
    }

    fn choose(&self, change: impl FnOnce(&mut Music)) {
        let mut status = self.status.lock().unwrap_or_else(PoisonError::into_inner);
        change(&mut status.music);
        // What was counted for the choice before says nothing of this one.
        status.music.moving.get_or_insert(Moving::looking());
    }

    /// Sends what is left and then asks GitHub for nothing until [`Order::Woke`] or [`Order::Hidden`].
    /// Waits no longer than this. Whether something still waits, and would go at a better moment.
    pub fn rest(&self, within: Duration) -> bool {
        let (done, is_done) = channel();
        let _ = self.errands.send(Errand::Rest);
        self.orders.send(Message::Rest(done)).is_ok() && is_done.recv_timeout(within).unwrap_or(true)
    }

    /// Sends what is left, if there is anything, and waits no longer than this. What does not make it
    /// goes with the next start.
    pub fn finish(&self, within: Duration) {
        /// For a file that is half here to be taken away; it is a few milliseconds.
        const STOPS_IN: Duration = Duration::from_millis(500);
        let ((stop, is_stopped), (done, is_done)) = (channel(), channel());
        let is_told = self.errands.send(Errand::Finish(stop)).is_ok();
        if self.orders.send(Message::Finish(done)).is_ok() {
            let _ = is_done.recv_timeout(within);
        }
        if is_told {
            let _ = is_stopped.recv_timeout(STOPS_IN);
        }
    }
}

/// A code that waits for the user.
struct Waiting {
    code: Code,
    ends: i64,
    ask_at: i64,
}

struct Worker {
    home: Arc<dyn Home>,
    access: Arc<Access>,
    open: Open,
    status: Arc<Mutex<Status>>,
    /// To the thread of the music.
    errands: Sender<Errand>,
    kept: Kept,
    waiting: Option<Waiting>,
    /// Since when a repository is being chosen, and when GitHub was last asked about them.
    choosing: Option<(i64, i64)>,
    /// The repository that is being met, not yet kept.
    meeting: Option<Repository>,
    /// Repositories that were looked at and hold something else.
    not_ours: Vec<String>,
    /// With the address and the token it was opened with.
    storage: Option<((String, String), Box<dyn Storage + Send>)>,
    rhythm: Rhythm,
    /// Nobody looks at the screens.
    is_hidden: bool,
    /// Nor does anything play: it sleeps.
    is_resting: bool,
    /// What came with syncs that broke off later; it is told with the next that does not.
    brought: Report,
    now: fn() -> i64,
}

fn now_ms() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64)
}

impl Worker {
    fn new(home: Arc<dyn Home>, github: GitHub, open: Open, errands: Sender<Errand>) -> Self {
        let mut kept = Kept::default();
        let mut devices = Vec::new();
        let read = home.library(&mut |db| {
            let saved = settings::device(db, KEPT)?.and_then(|v| serde_json::from_value(v).ok());
            kept = saved.unwrap_or_default();
            devices = members(sync::devices(db)?);
            Ok(())
        });
        if let Err(error) = read {
            log::warn!("cloud sync: what was kept: {error}");
        }
        let is_possible = github.is_known();
        let place = kept.repository.as_ref().map(|repository| repository.url.clone());
        let access = Access::new(github, Arc::clone(&home), place);
        let is_on = kept.repository.is_some();
        let status = Status {
            stage: if is_on { Stage::On } else { Stage::Off },
            doing: None,
            problem: (is_on && !access.is_signed_in()).then_some(Problem::SignIn),
            login: is_on.then(|| kept.login.clone()),
            repository: kept.repository.clone(),
            is_automatic: kept.is_automatic,
            synced_at: kept.synced_at,
            past: kept.past.clone(),
            seen: None,
            devices,
            is_possible,
            music: Music::default(),
        };
        let rhythm = Rhythm::new(now_ms(), home.revision(), home.settles_in());
        Self {
            home,
            access: Arc::new(access),
            open,
            status: Arc::new(Mutex::new(status)),
            errands,
            kept,
            waiting: None,
            choosing: None,
            meeting: None,
            not_ours: Vec::new(),
            storage: None,
            rhythm,
            is_hidden: false,
            is_resting: false,
            brought: Report::default(),
            now: now_ms,
        }
    }

    fn run(mut self, orders: &Receiver<Message>) {
        loop {
            // Who does not sync costs nothing.
            let is_asleep = self.is_resting || !self.is_running();
            let is_idle = is_asleep && self.waiting.is_none() && self.choosing.is_none();
            let next = if is_idle {
                orders.recv().map_err(|_| RecvTimeoutError::Disconnected)
            } else {
                orders.recv_timeout(self.pause())
            };
            match next {
                Ok(Message::Order(order)) => self.obey(order),
                Ok(Message::Carried) => self.carried(),
                Ok(Message::Rest(done)) => {
                    let _ = done.send(self.rest());
                }
                Ok(Message::Finish(done)) => {
                    if self.is_running() && self.unsent().is_some() {
                        self.sync(false);
                    }
                    let _ = done.send(());
                    return;
                }
                Err(RecvTimeoutError::Timeout) => self.step(),
                Err(RecvTimeoutError::Disconnected) => return,
            }
        }
    }

    /// Until the next step: sooner where GitHub may be asked sooner whether the code was typed.
    fn pause(&self) -> Duration {
        let ask_in = self.waiting.as_ref().map(|waiting| waiting.ask_at - (self.now)());
        ask_in.map_or(STEP, |ms| Duration::from_millis(ms.max(0) as u64).min(STEP))
    }

    fn is_on(&self) -> bool {
        self.kept.repository.is_some()
    }

    /// It syncs by itself.
    fn is_running(&self) -> bool {
        self.is_on() && self.kept.is_automatic && self.access.is_signed_in()
    }

    fn say(&self, change: impl FnOnce(&mut Status)) {
        say(&self.status, self.home.as_ref(), change);
    }

    /// Goes to a stage, with whatever was wrong before forgotten.
    fn go(&self, stage: Stage) {
        self.say(|status| {
            status.stage = stage;
            status.doing = None;
            status.problem = None;
        });
    }

    fn fail(&self, problem: Problem) {
        log::warn!("cloud sync: {problem:?}");
        self.say(|status| {
            status.doing = None;
            status.problem = Some(problem);
        });
    }

    fn begin(&self, doing: Doing) {
        self.say(|status| {
            status.doing = Some(doing);
            status.problem = None;
        });
    }

    fn keep(&self) {
        let kept = serde_json::to_value(&self.kept).unwrap_or_default();
        let saved = self.home.library(&mut |db| Ok(settings::set_device(db, KEPT, &kept)?));
        if let Err(error) = saved {
            log::warn!("cloud sync: its state was not kept: {error}");
        }
        self.say(|status| {
            status.login = Some(self.kept.login.clone()).filter(|login| !login.is_empty());
            status.repository = self.kept.repository.clone();
            status.is_automatic = self.kept.is_automatic;
            status.synced_at = self.kept.synced_at;
            status.past = self.kept.past.clone();
        });
    }

    // ----- what the user asks --------------------------------------------------------------------

    fn obey(&mut self, order: Order) {
        match order {
            Order::SignIn => self.sign_in(),
            Order::Cancel => self.cancel(),
            Order::Again => self.choose(),
            Order::Choose(name) => {
                let known = match &self.status.lock().unwrap_or_else(PoisonError::into_inner).stage {
                    Stage::Choosing { repositories, .. } => {
                        repositories.iter().find(|r| r.name == name && r.is_private).cloned()
                    }
                    _ => None,
                };
                if let Some(repository) = known {
                    self.meet(repository);
                }
            }
            Order::Join => self.join(),
            Order::Sync if self.is_on() => self.sync(true),
            Order::Look if self.is_on() => self.look(),
            Order::SetAutomatic(is_automatic) => {
                self.kept.is_automatic = is_automatic;
                self.keep();
                self.rhythm = Rhythm::new((self.now)(), self.home.revision(), 0);
            }
            Order::Leave => {
                self.access.set_place(None);
                self.access.keep(None);
                let _ = self.errands.send(Errand::Left);
                self.storage = None;
                self.kept = Kept::default();
                self.brought = Report::default();
                self.keep();
                self.say(|status| status.seen = None);
                self.cancel();
            }
            Order::Woke => {
                (self.is_hidden, self.is_resting) = (false, false);
                match self.choosing {
                    Some(_) => self.choose(),
                    None => {
                        self.rhythm.wake((self.now)());
                        self.step();
                    }
                }
            }
            Order::Hidden => (self.is_hidden, self.is_resting) = (true, false),
            Order::Sync | Order::Look => {}
            // The other thread's.
            Order::SendMusic(_)
            | Order::TakeMusic(_)
            | Order::MusicInto(_)
            | Order::Settle { .. }
            | Order::Carry
            | Order::PauseMusic(_)
            | Order::DeleteEverywhere(_)
            | Order::DeleteHere(_)
            | Order::Restore(_)
            | Order::EmptyBin(_) => {}
        }
    }

    fn cancel(&mut self) {
        (self.waiting, self.choosing, self.meeting) = (None, None, None);
        self.not_ours.clear();
        if self.is_on() {
            self.go(Stage::On);
            if !self.access.is_signed_in() {
                self.say(|status| status.problem = Some(Problem::SignIn));
            }
        } else {
            self.access.keep(None);
            self.go(Stage::Off);
        }
    }

    fn sign_in(&mut self) {
        self.begin(Doing::Asking);
        match self.access.github.code() {
            Ok(code) => {
                let now = (self.now)();
                self.go(Stage::Code { code: code.user.clone(), page: code.page.clone() });
                let (ends, ask_at) = (now + code.seconds * 1000, now + code.interval * 1000);
                self.waiting = Some(Waiting { code, ends, ask_at });
            }
            Err(trouble) => self.fail(trouble.into()),
        }
    }

    /// Whether the user has typed the code by now.
    fn ask_about_code(&mut self) {
        let now = (self.now)();
        let Some(waiting) = self.waiting.as_mut().filter(|w| now >= w.ask_at) else { return };
        let ended = |worker: &mut Self, problem| {
            worker.cancel();
            worker.fail(problem);
        };
        match self.access.github.answer(&waiting.code, now) {
            Ok(Answer::NotYet(_)) if now >= waiting.ends => ended(self, Problem::TooLate),
            Ok(Answer::NotYet(seconds)) => waiting.ask_at = now + seconds * 1000,
            // The network may come back before the code ends.
            Err(Trouble::Away(_)) if now < waiting.ends => waiting.ask_at = now + waiting.code.interval * 1000,
            Ok(Answer::Yes(token)) => {
                self.waiting = None;
                // The code goes first: the library may be busy for long, with a scan of new music.
                self.go(if self.is_on() { Stage::On } else { self.choice(Vec::new()) });
                self.begin(Doing::Asking);
                self.access.keep(Some(token));
                self.signed_in();
            }
            Ok(Answer::No) => ended(self, Problem::Denied),
            Ok(Answer::TooLate) => ended(self, Problem::TooLate),
            Err(trouble) => ended(self, trouble.into()),
        }
    }

    fn signed_in(&mut self) {
        let login = self.with_token(|github, token| github.login(token));
        match login {
            Ok(login) => self.kept.login = login,
            Err(problem) => {
                self.cancel();
                return self.fail(problem);
            }
        }
        if self.is_on() {
            // Signed in again: everything else is as it was.
            self.keep();
            self.go(Stage::On);
            self.sync(true);
        } else {
            self.say(|status| status.login = Some(self.kept.login.clone()));
            self.choose();
        }
    }

    fn choice(&self, repositories: Vec<Repository>) -> Stage {
        let (new_repository, give_access) = (self.access.github.new_repository(), self.access.github.give_access());
        Stage::Choosing { repositories, new_repository, give_access }
    }

    /// Looks what repositories Nemora may use. One that is alone is taken without a question; one that
    /// anybody can read never is, for what is listened to is nobody's business.
    fn choose(&mut self) {
        let now = (self.now)();
        self.choosing = Some((self.choosing.map_or(now, |(since, _)| since), now));
        self.meeting = None;
        match self.with_token(|github, token| github.repositories(token)) {
            Ok(mut found) if found.len() == 1 && found[0].is_private && !self.not_ours.contains(&found[0].name) => {
                self.meet(found.remove(0));
            }
            Ok(found) => {
                let stage = self.choice(found);
                self.say(|status| {
                    // What was wrong stays on the screen until something is different.
                    if status.stage != stage || !matches!(status.problem, Some(Problem::NotOurs)) {
                        status.problem = None;
                    }
                    (status.stage, status.doing, status.repository) = (stage, None, None);
                });
            }
            Err(problem) => self.fail(problem),
        }
    }

    /// Looks into a repository before anything is done with it.
    fn meet(&mut self, repository: Repository) {
        self.choosing = None;
        self.go(Stage::Meeting { seen: None });
        self.say(|status| status.repository = Some(repository.clone()));
        self.begin(Doing::Looking);
        self.meeting = Some(repository.clone());
        match self.look_into() {
            Ok(seen) => self.go(Stage::Meeting { seen: Some(seen) }),
            Err(Problem::NotOurs) => {
                // Back to the choice, with this one not taken again by itself.
                self.not_ours.push(repository.name);
                self.choose();
                self.say(|status| status.problem = Some(Problem::NotOurs));
            }
            Err(problem) => self.fail(problem),
        }
    }

    fn join(&mut self) {
        let Some(repository) = self.meeting.clone() else { return };
        self.begin(Doing::Syncing);
        if let Err(error) = self.home.back_up() {
            return self.fail(Problem::Library(error));
        }
        self.access.set_place(Some(repository.url.clone()));
        self.kept.repository = Some(repository);
        self.meeting = None;
        self.keep();
        self.go(Stage::On);
        self.sync(true);
    }

    fn look(&mut self) {
        self.begin(Doing::Looking);
        match self.look_into() {
            Ok(seen) => self.say(|status| {
                status.doing = None;
                status.seen = Some(seen);
            }),
            Err(problem) => self.fail(problem),
        }
    }

    // ----- by itself -----------------------------------------------------------------------------

    fn step(&mut self) {
        self.ask_about_code();
        let now = (self.now)();
        match self.choosing {
            Some((since, _)) if now - since > CHOOSING.1 => self.choosing = None,
            Some((_, asked)) if now - asked >= CHOOSING.0 => self.choose(),
            _ => {}
        }
        if self.is_resting || !self.is_running() {
            return;
        }
        match self.rhythm.turn(now, self.home.revision()) {
            Turn::Rest => {}
            Turn::Ask if self.is_hidden => {}
            Turn::Count => {
                let unsent = self.unsent();
                self.rhythm.counted(unsent);
            }
            Turn::Ask => {
                let known = self.storage.as_ref().and_then(|(_, s)| s.seen_at()).map(str::to_owned);
                match self.with_storage(|storage, _, _| storage.snapshot()) {
                    Ok(at) if Some(&at.revision) == known.as_ref() => {
                        self.rhythm.asked(now);
                        self.tell_music(false, false);
                    }
                    Ok(_) => self.sync(false),
                    Err(problem) => self.missed(problem),
                }
            }
            Turn::Sync => self.sync(false),
        }
    }

    /// The last sync for now. Whether it left something that would go at a better moment.
    fn rest(&mut self) -> bool {
        self.is_resting = true;
        let problem = |worker: &Self| worker.status.lock().unwrap_or_else(PoisonError::into_inner).problem.clone();
        if !self.is_running() || problem(self).is_some_and(|problem| !problem.will_pass()) || self.unsent().is_none() {
            return false;
        }
        self.sync(false);
        problem(self).is_some_and(|problem| problem.will_pass())
    }

    /// `None` when everything is sent; otherwise whether the user's own work waits, and not only what
    /// was played and found.
    fn unsent(&self) -> Option<bool> {
        let mut unsent = Counts::new();
        let counted = self.home.library(&mut |db| {
            unsent = sync::unsent(db)?;
            Ok(())
        });
        if let Err(error) = counted {
            log::warn!("cloud sync: what is unsent: {error}");
        }
        let is_slow =
            |kind: &String| ["play", "song", "sound", "day", "lost", "found", "file", "have"].contains(&kind.as_str());
        (!unsent.is_empty()).then(|| !unsent.keys().all(is_slow))
    }

    /// The music has moved, or is about to.
    fn carried(&mut self) {
        if self.is_on() {
            self.sync(false);
        }
    }

    fn missed(&mut self, problem: Problem) {
        self.rhythm.failed((self.now)(), problem.will_pass());
        self.fail(problem);
    }

    /// Everything the others said is known here now.
    fn tell_music(&self, has_new: bool, is_asked: bool) {
        let _ = self.errands.send(Errand::Synced { has_new, is_asked });
    }

    /// `is_asked`: the user wants to see that it was done, even when there was nothing to do.
    fn sync(&mut self, is_asked: bool) {
        self.begin(Doing::Syncing);
        let revision = self.home.revision();
        let mut report = Report::default();
        let covers = self.home.covers();
        let done = self.with_storage(|storage, home, this| {
            sync::sync_into(|f| home.library(f), &covers, storage, this, &mut report)
        });
        if !report.came.is_empty() {
            self.home.came(&report);
        }
        self.brought.add(report);
        if let Err(problem) = done {
            return self.missed(problem);
        }
        let report = std::mem::take(&mut self.brought);
        if report.left_out > 0 {
            log::warn!("cloud sync: {} lines no Nemora would have written were left out", report.left_out);
        }
        let has_new = report.came.contains_key("file");
        let now = (self.now)();
        self.rhythm.synced(now, revision);
        self.kept.synced_at = Some(now);
        if is_asked || !report.came.is_empty() || !report.went.is_empty() {
            let merged = report.merged.iter().map(|m| m.name.clone()).filter(|name| !name.is_empty()).collect();
            self.kept.past.insert(0, Past { at: now, came: report.came, went: report.went, merged });
            self.kept.past.truncate(PAST);
        }
        let mut devices = Vec::new();
        let read = self.home.library(&mut |db| {
            devices = members(sync::devices(db)?);
            Ok(())
        });
        if let Err(error) = read {
            log::warn!("cloud sync: the devices: {error}");
        }
        self.keep();
        self.say(|status| {
            status.doing = None;
            status.problem = None;
            status.seen = None;
            status.devices = devices;
        });
        // Only now does the status say that the storage is known.
        self.tell_music(has_new, is_asked);
    }

    fn look_into(&mut self) -> Result<Seen, Problem> {
        let look = self.with_storage(|storage, home, this| sync::look(|f| home.library(f), storage, this))?;
        let (came, went) = (look.report.came, look.report.went);
        Ok(Seen { is_empty: look.is_empty, devices: members(look.devices), came, went })
    }

    // ----- the way to GitHub ---------------------------------------------------------------------

    /// Does `work` with a token, and once more with a new one if it was refused.
    fn with_token<T>(&self, work: impl Fn(&GitHub, &str) -> Result<T, Trouble>) -> Result<T, Problem> {
        let now = (self.now)();
        let token = self.access.token(now, None)?;
        match work(&self.access.github, &token) {
            Err(Trouble::SignIn) => {
                let token = self.access.token(now, Some(&token))?;
                Ok(work(&self.access.github, &token)?)
            }
            done => Ok(done?),
        }
    }

    fn with_storage<T>(
        &mut self,
        mut work: impl FnMut(&mut dyn Storage, &dyn Home, &Device) -> Result<T, SyncError>,
    ) -> Result<T, Problem> {
        let repository = self.meeting.as_ref().or(self.kept.repository.as_ref());
        let repository = repository.ok_or_else(|| Problem::NoAccess("no repository is chosen".into()))?;
        let (url, this) = (repository.url.clone(), self.home.device());
        let (storage, open) = (&mut self.storage, &self.open);
        let home = self.home.as_ref();
        with_open(&self.access, (self.now)(), &url, storage, open, |storage| work(storage.as_mut(), home, &this))
    }
}

/// Does `work` with a storage that was opened with a token that holds, and once more with a new token
/// if that one was refused.
fn with_open<S, T>(
    access: &Access,
    now: i64,
    url: &str,
    opened: &mut Option<((String, String), S)>,
    open: &dyn Fn(&str, &str) -> S,
    mut work: impl FnMut(&mut S) -> Result<T, SyncError>,
) -> Result<T, Problem> {
    let mut refused: Option<String> = None;
    loop {
        let with = (url.to_owned(), access.token(now, refused.as_deref())?);
        if opened.as_ref().is_none_or(|(was, _)| *was != with) {
            *opened = Some((with.clone(), open(&with.0, &with.1)));
        }
        let Some((_, storage)) = opened else { return Err(Problem::SignIn) };
        match work(storage) {
            Err(SyncError::Storage(Trouble::SignIn)) if refused.is_none() => refused = Some(with.1),
            done => return Ok(done?),
        }
    }
}

fn say(status: &Mutex<Status>, home: &dyn Home, change: impl FnOnce(&mut Status)) {
    {
        let mut status = status.lock().unwrap_or_else(PoisonError::into_inner);
        let before = status.clone();
        change(&mut status);
        if *status == before {
            return;
        }
    }
    home.told();
}

fn members(devices: Vec<(String, String, i64)>) -> Vec<Member> {
    let mut members: Vec<Member> = devices.into_iter().map(|(name, kind, last)| Member { name, kind, last }).collect();
    members.sort_by_key(|m| std::cmp::Reverse(m.last));
    members
}
