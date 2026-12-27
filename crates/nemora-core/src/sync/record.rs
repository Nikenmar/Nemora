//! One line of a facts file: something that happened, or the newest state of one thing. Names hold
//! on every device: songs by their audio, versions by `uid`, songs not found yet by where they came
//! from, never by a row number.

use serde::{Deserialize, Serialize};

use super::music::Recipe;

/// When a state was made and by which device. The later one wins; two of one time go by the device,
/// so every device decides alike.
#[derive(Debug, Clone, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub(crate) struct Stamp {
    pub at: i64,
    pub by: String,
}

fn no(value: &bool) -> bool {
    !value
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "t", rename_all = "snake_case")]
pub(crate) enum Record {
    /// A song with one set of tags, for the devices that have not its file.
    Song(Song),
    /// Imported history whose file nobody has shown yet.
    Lost(Lost),
    /// The song such history turned out to be.
    Found {
        lost: String,
        song: String,
    },
    Version(Version),
    Play(Play),
    Duel(Duel),
    Guess(Guess),
    /// One day of a 1.x install's counters.
    Day(Day),
    Heart(Switch),
    Hidden(Switch),
    Lyrics(Lyrics),
    Sound(Sound),
    /// A song's file, whose pieces are in the storage.
    File(File),
    /// Whether a device has the file of a song.
    Have(Have),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct Song {
    pub id: String,
    pub codec: String,
    pub rate: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bits: Option<i64>,
    pub channels: i64,
    pub ms: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bitrate: Option<i64>,
    /// When the device first and last saw it.
    pub first: i64,
    pub last: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tags: Option<Tags>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct Tags {
    pub signature: String,
    pub title: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub artists: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub album_artists: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub genres: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub album: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub year: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub track: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub disc: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct Lost {
    /// `<source>:<the id it had there>`.
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// JSON array, as the library keeps it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub artists: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ms: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct Version {
    pub id: String,
    #[serde(flatten)]
    pub stamp: Stamp,
    /// `None`: it was removed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub is: Option<VersionIs>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct VersionIs {
    pub song: String,
    pub name: String,
    pub semitones: f64,
    pub keep_pitch: bool,
    pub reverb: f64,
    pub size: String,
    pub created: i64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct Play {
    /// `<device>:<number>`.
    pub id: String,
    pub song: String,
    pub start: i64,
    pub end: i64,
    /// Minutes from UTC where it was heard.
    pub zone: i64,
    pub heard: i64,
    pub ms: i64,
    pub furthest: i64,
    pub ended: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hot: Option<String>,
    /// From `play_details`; none for plays older than those.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub began: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seeks: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct Duel {
    /// `<device>:<number>`; none for one of 1.x, which is told by its time and its songs.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    pub at: i64,
    pub a: String,
    pub b: String,
    pub outcome: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub skipped: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub moved_a: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub moved_b: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct Guess {
    pub id: String,
    pub device: String,
    pub song: String,
    pub at: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub attempts: Option<i64>,
    #[serde(default, skip_serializing_if = "no")]
    pub gave_up: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pool: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct Day {
    /// The install that counted.
    pub source: String,
    pub day: String,
    #[serde(flatten)]
    pub stamp: Stamp,
    pub songs: Vec<Counted>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct Counted {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub song: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lost: Option<String>,
    pub listens: i64,
    pub full: i64,
    pub skips: i64,
    /// JSON, as 1.x wrote it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hours: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct Switch {
    pub song: String,
    pub on: bool,
    #[serde(flatten)]
    pub stamp: Stamp,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct Lyrics {
    pub song: String,
    #[serde(flatten)]
    pub stamp: Stamp,
    /// `None`: they were removed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub is: Option<LyricsAre>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct LyricsAre {
    pub text: String,
    pub source: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub language: Option<String>,
    #[serde(default, skip_serializing_if = "no")]
    pub synced: bool,
    /// The user's own words are never lost to found ones.
    #[serde(default, skip_serializing_if = "no")]
    pub edited: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct Sound {
    pub song: String,
    pub version: i64,
    pub energy: f64,
    pub brightness: f64,
    pub dynamics: f64,
    pub at: i64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct File {
    pub song: String,
    #[serde(flatten)]
    pub stamp: Stamp,
    /// `None`: it was deleted on every device.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub is: Option<FileIs>,
    /// What it was then: for so long as its pieces are kept, it can come back.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bin: Option<FileIs>,
    /// The bin was emptied.
    #[serde(default, skip_serializing_if = "no")]
    pub over: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct FileIs {
    /// Inside a music folder, with `/`.
    pub path: String,
    #[serde(flatten)]
    pub recipe: Recipe,
}

/// `by` is the device it speaks of.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct Have {
    pub song: String,
    pub on: bool,
    #[serde(flatten)]
    pub stamp: Stamp,
}

pub(crate) mod kind {
    pub const SONG: &str = "song";
    pub const LOST: &str = "lost";
    pub const FOUND: &str = "found";
    pub const VERSION: &str = "version";
    pub const PLAY: &str = "play";
    pub const DUEL: &str = "duel";
    pub const GUESS: &str = "guess";
    pub const DAY: &str = "day";
    pub const HEART: &str = "heart";
    pub const HIDDEN: &str = "hidden";
    pub const LYRICS: &str = "lyrics";
    pub const SOUND: &str = "sound";
    pub const FILE: &str = "file";
    pub const HAVE: &str = "have";
}

/// Whoever can write to the storage can write anything into it. What no Nemora would have written is
/// left there: a number that no sum can hold, a time after which nobody could change anything any more,
/// a name that is a book.
mod limits {
    /// The year 2100.
    pub const LATEST: i64 = 4_102_444_800_000;
    /// A year in ms: no song and no listen is so long.
    pub const LONG: i64 = 31_536_000_000;
    pub const COUNT: i64 = 100_000_000;
    pub const NAME: usize = 64 << 10;
    pub const TEXT: usize = 4 << 20;
    pub const SEMITONES: f64 = 120.0;
    pub const NUMBER: f64 = 1e9;
}
pub(crate) use limits::LATEST;

fn is_time(at: i64) -> bool {
    (0..=LATEST).contains(&at)
}

fn is_long(ms: i64) -> bool {
    (-limits::LONG..=limits::LONG).contains(&ms)
}

fn is_count(n: i64) -> bool {
    (-limits::COUNT..=limits::COUNT).contains(&n)
}

fn is_number(n: f64) -> bool {
    n.abs() <= limits::NUMBER
}

fn is_name(name: &str) -> bool {
    name.len() <= limits::NAME
}

fn is_text(text: Option<&String>) -> bool {
    text.is_none_or(|text| text.len() <= limits::TEXT)
}

impl Tags {
    fn is_sane(&self) -> bool {
        let names = [&self.artists, &self.album_artists, &self.genres];
        let few = names.iter().all(|names| names.len() <= 1000 && names.iter().all(|name| is_name(name)));
        let numbers = [self.year, self.track, self.disc].into_iter().flatten().all(is_count);
        few && numbers && is_name(&self.signature) && is_name(&self.title) && self.album.as_deref().is_none_or(is_name)
    }
}

impl Record {
    /// Whether the library can take it in without harm.
    pub fn is_sane(&self) -> bool {
        // Ids of songs become names of files.
        let is_song = |id: &str| crate::ids::decode(id).is_some();
        let stamp = self.stamp();
        if !is_time(stamp.at)
            || !is_name(&stamp.by)
            || !is_name(&self.key().1)
            || !self.songs().into_iter().all(is_song)
        {
            return false;
        }
        match self {
            Record::Song(s) => {
                is_song(&s.id)
                    && is_name(&s.codec)
                    && [Some(s.rate), s.bits, Some(s.channels), s.bitrate].into_iter().flatten().all(is_count)
                    && is_long(s.ms)
                    && is_time(s.first)
                    && is_time(s.last)
                    && s.tags.as_ref().is_none_or(Tags::is_sane)
            }
            Record::Lost(l) => {
                l.ms.is_none_or(is_long)
                    && is_text(l.file.as_ref())
                    && is_text(l.title.as_ref())
                    && is_text(l.artists.as_ref())
            }
            Record::Found { .. } | Record::Heart(_) | Record::Hidden(_) | Record::Have(_) => true,
            Record::Version(v) => v.is.as_ref().is_none_or(|v| {
                let is_heard = v.semitones.abs() <= limits::SEMITONES && (0.0..=1.0).contains(&v.reverb);
                is_heard && is_time(v.created) && is_name(&v.name) && is_name(&v.size)
            }),
            Record::Play(p) => {
                let words = [Some(&p.ended), p.from.as_ref(), p.from_id.as_ref(), p.hot.as_ref(), p.began.as_ref()];
                is_time(p.start)
                    && is_time(p.end)
                    && [p.zone, p.heard, p.ms, p.furthest].into_iter().all(is_long)
                    && words.into_iter().chain([p.seeks.as_ref()]).all(is_text)
            }
            Record::Duel(d) => {
                is_time(d.at)
                    && is_name(&d.outcome)
                    && d.skipped.as_deref().is_none_or(is_name)
                    && [d.moved_a, d.moved_b].into_iter().flatten().all(is_number)
            }
            Record::Guess(g) => {
                is_time(g.at)
                    && is_name(&g.device)
                    && g.attempts.is_none_or(is_count)
                    && g.pool.as_deref().is_none_or(is_name)
            }
            Record::Day(d) => d
                .songs
                .iter()
                .all(|c| [c.listens, c.full, c.skips].into_iter().all(is_count) && is_text(c.hours.as_ref())),
            Record::Lyrics(l) => l.is.as_ref().is_none_or(|l| {
                is_text(Some(&l.text)) && is_name(&l.source) && l.language.as_deref().is_none_or(is_name)
            }),
            Record::Sound(s) => is_time(s.at) && [s.energy, s.brightness, s.dynamics].into_iter().all(is_number),
            Record::File(f) => {
                [&f.is, &f.bin].into_iter().flatten().all(|is| super::music::flaw(&is.path, &is.recipe).is_none())
            }
        }
    }
}

impl Duel {
    /// Its name; 1.x's duels have no id that holds between installs. A pair skipped in the moment it
    /// was judged is two entries.
    pub fn name(&self) -> String {
        let what = if self.outcome == "skip" { "skip" } else { "old" };
        self.id.clone().unwrap_or_else(|| format!("{what}:{}:{}:{}", self.at, self.a, self.b))
    }
}

impl Lost {
    /// Its place in [`Record::order`]: from here on every song is told.
    pub const ORDER: u8 = 1;
}

impl Day {
    pub fn mark(&self) -> String {
        let sum = |f: fn(&Counted) -> i64| self.songs.iter().map(f).sum::<i64>();
        day_mark(sum(|c| c.listens), sum(|c| c.full), sum(|c| c.skips))
    }
}

impl Record {
    /// Its row in `sync_known`.
    pub fn key(&self) -> (&'static str, String) {
        match self {
            Record::Song(s) => {
                (kind::SONG, format!("{}/{}", s.id, s.tags.as_ref().map_or("", |t| t.signature.as_str())))
            }
            Record::Lost(l) => (kind::LOST, l.id.clone()),
            Record::Found { lost, .. } => (kind::FOUND, lost.clone()),
            Record::Version(v) => (kind::VERSION, v.id.clone()),
            Record::Play(p) => (kind::PLAY, p.id.clone()),
            Record::Duel(d) => (kind::DUEL, d.name()),
            Record::Guess(g) => (kind::GUESS, g.id.clone()),
            Record::Day(d) => (kind::DAY, format!("{}/{}", d.source, d.day)),
            Record::Heart(s) => (kind::HEART, s.song.clone()),
            Record::Hidden(s) => (kind::HIDDEN, s.song.clone()),
            Record::Lyrics(l) => (kind::LYRICS, l.song.clone()),
            Record::Sound(s) => (kind::SOUND, s.song.clone()),
            Record::File(f) => (kind::FILE, f.song.clone()),
            Record::Have(h) => (kind::HAVE, format!("{}/{}", h.song, h.stamp.by)),
        }
    }

    pub fn stamp(&self) -> Stamp {
        match self {
            Record::Version(v) => v.stamp.clone(),
            Record::Day(d) => d.stamp.clone(),
            Record::Heart(s) | Record::Hidden(s) => s.stamp.clone(),
            Record::Lyrics(l) => l.stamp.clone(),
            Record::File(f) => f.stamp.clone(),
            Record::Have(h) => h.stamp.clone(),
            Record::Sound(s) => Stamp { at: s.version, by: String::new() },
            _ => Stamp::default(),
        }
    }

    /// The state it tells is that the thing was removed.
    pub fn is_gone(&self) -> bool {
        matches!(
            self,
            Record::Version(Version { is: None, .. })
                | Record::Lyrics(Lyrics { is: None, .. })
                | Record::File(File { is: None, .. })
                | Record::Have(Have { on: false, .. })
        )
    }

    /// What it was, for a state without a stamp of its own.
    pub fn mark(&self) -> String {
        match self {
            Record::Day(d) => d.mark(),
            _ => String::new(),
        }
    }

    /// Songs and what stands for one come before what speaks of them.
    pub fn order(&self) -> u8 {
        match self {
            Record::Song(_) => 0,
            Record::Lost(_) => Lost::ORDER,
            Record::Found { .. } => 2,
            Record::Version(_) => 3,
            // An imported copy of a duel first, so that the duel itself takes its place.
            Record::Duel(Duel { id: None, .. }) => 4,
            Record::Play(_) | Record::Duel(_) | Record::Guess(_) | Record::Day(_) => 5,
            _ => 6,
        }
    }

    /// The songs the library must have before it can take this.
    pub fn songs(&self) -> Vec<&str> {
        match self {
            Record::Song(_) | Record::Lost(_) => Vec::new(),
            Record::Found { song, .. } => vec![song],
            Record::Version(v) => v.is.iter().map(|v| v.song.as_str()).collect(),
            Record::Play(p) => vec![&p.song],
            Record::Duel(d) => vec![&d.a, &d.b],
            Record::Guess(g) => vec![&g.song],
            Record::Day(d) => d.songs.iter().filter_map(|c| c.song.as_deref()).collect(),
            Record::Heart(s) | Record::Hidden(s) => vec![&s.song],
            Record::Lyrics(l) => vec![&l.song],
            Record::Sound(s) => vec![&s.song],
            Record::File(f) => vec![&f.song],
            Record::Have(h) => vec![&h.song],
        }
    }
}

/// Imported days have no stamp: their sums tell whether more was imported. They stay the same when
/// history finds its song, which only moves it.
pub(crate) fn day_mark(listens: i64, full: i64, skips: i64) -> String {
    format!("{listens}:{full}:{skips}")
}
