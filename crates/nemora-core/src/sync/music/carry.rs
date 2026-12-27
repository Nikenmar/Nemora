//! Songs on their way: from this device's files into the storage and back.

use std::collections::{HashMap, HashSet, VecDeque};
use std::ffi::{OsStr, OsString};
use std::fs::File;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use super::genuine::{check, flaw};
use super::pieces::{Part, Piece, Recipe, build, sliced};
use super::standing::{Away, Mine, is_as_scanned, note_sent, recipe_of};
use super::{Library, Pieces, Watch};
use crate::identity::identify_path;
use crate::safe_file::SUFFIX;
use crate::sync::record::FileIs;
use crate::sync::{Device, Result, SyncError, TRIES, Trouble};

/// What is held of the small pieces of songs that are fetched together.
const HELD: u64 = 32 << 20;
/// Songs whose small pieces are asked for with one question.
const TOGETHER: usize = 96;
/// Files that are read at the same time to be sent next.
const READERS: usize = 4;
/// What one push takes, by the speed it has: GitHub advises six a minute, and a break costs one.
const PUSH: Duration = Duration::from_secs(60);
const LEAST: u64 = 8 << 20;
/// GitHub takes 2 GB at once.
const MOST: u64 = 1 << 30;

/// What one batch came to.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Carried {
    /// How many songs from the front of the list are done with, one way or the other.
    pub looked_at: usize,
    pub songs: usize,
    pub bytes: u64,
    /// Those that did not go, and why. The others go on without them.
    pub failed: Vec<(String, String)>,
    /// What one push should take next time, by how fast these went; `None`: they do not tell.
    pub push: Option<u64>,
}

/// How much goes at once.
#[derive(Debug, Clone, Copy)]
pub struct Pace {
    /// About so many bytes in one push. It follows the speed from there.
    pub push: u64,
    /// No more songs are begun after so many bytes.
    pub round: u64,
}

/// What the threads of one round tell and hear without waiting.
#[derive(Default)]
struct Signs {
    gone: AtomicU64,
    is_over: AtomicBool,
}

impl Signs {
    fn goes_on(&self, more: u64) -> bool {
        self.gone.fetch_add(more, Ordering::Relaxed);
        !self.is_over.load(Ordering::Relaxed)
    }

    fn end(&self) {
        self.is_over.store(true, Ordering::Relaxed);
    }
}

enum Said {
    /// A file was read through, or could not be.
    Read(usize, std::result::Result<(Recipe, Vec<Piece>), String>),
    /// By which lane, what, and in what time.
    Put(usize, Vec<Piece>, Result<()>, Duration),
}

/// A song whose pieces are not all there yet.
struct Open {
    song: usize,
    recipe: Recipe,
    missing: HashSet<String>,
}

/// Sends songs from the front of `songs` over every lane of the storage at once, while the next files
/// are read. What a break catches on its way is sent again; what was taken before it stays. A song is
/// told to the other devices only when all of it is there.
pub fn send(
    library: Library,
    storage: &mut dyn Pieces,
    songs: &[Mine],
    this: &Device,
    pace: Pace,
    watch: Watch,
) -> Result<Carried> {
    let there = storage.there()?.into_keys().collect();
    let mut device = String::new();
    library(&mut |db| {
        device = db.device_id()?;
        Ok(())
    })?;
    let lanes = storage.lanes();
    let signs = Signs::default();
    std::thread::scope(|scope| {
        let (say, heard) = channel();
        let (read, files) = channel::<usize>();
        let files = std::sync::Arc::new(Mutex::new(files));
        for _ in 0..READERS.min(songs.len()) {
            let (say, files, signs) = (say.clone(), files.clone(), &signs);
            scope.spawn(move || read_files(songs, &files, signs, &say));
        }
        let mut puts = Vec::new();
        for (n, lane) in lanes.into_iter().enumerate() {
            let (put, batches) = channel::<(Vec<Piece>, String)>();
            let (say, signs, device) = (say.clone(), &signs, device.as_str());
            scope.spawn(move || {
                for (pieces, message) in batches {
                    let began = Instant::now();
                    let done = put_all(lane, device, &pieces, &message, signs);
                    if say.send(Said::Put(n, pieces, done, began.elapsed())).is_err() {
                        return;
                    }
                }
            });
            puts.push(put);
        }
        let sending = Sending {
            library,
            songs,
            this,
            pace,
            signs: &signs,
            free: (0..puts.len()).collect(),
            puts,
            read,
            heard,
            there,
            planned: HashSet::new(),
            next: 0,
            begun: 0,
            ahead: in_round(songs, pace.round),
            reading: 0,
            waiting: VecDeque::new(),
            waiting_len: 0,
            open: Vec::new(),
            out: Carried::default(),
        };
        // Whatever ends it, also an error of the library, ends the threads: they are waited for.
        let done = sending.run(watch);
        signs.end();
        done
    })
}

/// About how many bytes the songs of one round have.
fn in_round(songs: &[Mine], round: u64) -> u64 {
    songs.iter().fold(0, |sum: u64, mine| if sum < round { sum + mine.new_len() } else { sum })
}

fn read_files(songs: &[Mine], files: &Mutex<Receiver<usize>>, signs: &Signs, say: &Sender<Said>) {
    loop {
        let Ok(n) = files.lock().unwrap_or_else(PoisonError::into_inner).recv() else { return };
        let mine = &songs[n];
        let read = match sliced(&mine.file) {
            _ if !signs.goes_on(0) => Err(String::new()),
            Ok(read) if is_as_scanned(&mine.file, mine.size, mine.mtime) => {
                // What the others would refuse is not sent to them either.
                let wrong = flaw(&mine.path, &read.0).map_or(Ok(()), |why| Err(why.to_owned()));
                wrong.and_then(|()| check(&mine.file, &mine.path)).map(|()| read)
            }
            Ok(_) => Err("the file is being changed".into()),
            Err(e) => Err(e.to_string()),
        };
        if say.send(Said::Read(n, read)).is_err() {
            return;
        }
    }
}

/// A connection that breaks is made again, and only its own push is lost; the others go on meanwhile.
fn put_all(lane: &mut (dyn Pieces + Send), device: &str, pieces: &[Piece], message: &str, signs: &Signs) -> Result<()> {
    let mut left = pieces.to_vec();
    for _ in 0..TRIES {
        if left.is_empty() {
            return Ok(());
        }
        match lane.put(device, &left, message, &mut |more| signs.goes_on(more)) {
            Ok(true) => return Ok(()),
            Ok(false) => {}
            Err(SyncError::Storage(Trouble::Away(_))) if signs.goes_on(0) => std::thread::sleep(Duration::from_secs(1)),
            Err(why) => return Err(why),
        }
        let there = lane.there()?;
        left.retain(|piece| !there.contains_key(&piece.name));
    }
    Err(SyncError::Busy)
}

struct Sending<'a> {
    library: Library<'a>,
    songs: &'a [Mine],
    this: &'a Device,
    pace: Pace,
    signs: &'a Signs,
    /// To every lane, and those that have nothing to do.
    puts: Vec<Sender<(Vec<Piece>, String)>>,
    free: Vec<usize>,
    /// To those who read files, by the number of the song.
    read: Sender<usize>,
    heard: Receiver<Said>,
    there: HashSet<String>,
    planned: HashSet<String>,
    next: usize,
    /// About how many bytes the songs begun so far have.
    begun: u64,
    /// The same of those of this round that are still to be read.
    ahead: u64,
    reading: usize,
    /// Pieces that wait for a lane, each with its song.
    waiting: VecDeque<(Piece, usize)>,
    waiting_len: u64,
    open: Vec<Open>,
    out: Carried,
}

impl Sending<'_> {
    fn run(mut self, watch: Watch) -> Result<Carried> {
        let mut broke = None;
        loop {
            if broke.is_none() {
                self.hand_out();
            }
            let is_resting = self.reading == 0 && self.free.len() == self.puts.len();
            if is_resting && (broke.is_some() || self.waiting.is_empty()) {
                break;
            }
            match self.heard.recv_timeout(Duration::from_millis(100)) {
                Ok(Said::Read(n, read)) => self.has_read(n, read),
                Ok(Said::Put(lane, pieces, done, took)) => {
                    self.free.push(lane);
                    match done {
                        Ok(()) => self.has_put(&pieces, took),
                        // Those that stop because of the first say only that they stopped.
                        Err(why) => {
                            self.signs.end();
                            broke.get_or_insert(why);
                        }
                    }
                }
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return Err(SyncError::Stopped),
            }
            self.note_whole()?;
            let gone = self.signs.gone.swap(0, Ordering::Relaxed);
            if broke.is_none() && !watch(gone) {
                self.signs.end();
                broke = Some(SyncError::Stopped);
            }
        }
        match broke {
            Some(why) => Err(why),
            None => Ok(self.out),
        }
    }

    fn hand_out(&mut self) {
        let lanes = self.puts.len() as u64;
        let enough = self.pace.push.saturating_mul(lanes);
        while self.next < self.songs.len()
            && self.begun < self.pace.round
            && self.reading < 2 * READERS
            && self.waiting_len < enough
        {
            let mine = &self.songs[self.next];
            self.begun = self.begun.saturating_add(mine.new_len());
            if self.read.send(self.next).is_err() {
                return;
            }
            self.reading += 1;
            self.next += 1;
            self.out.looked_at += 1;
        }
        let is_all_read = self.reading == 0;
        while !self.waiting.is_empty() {
            // Nobody takes more than its part of what is left, or the last ones go over one lane alone.
            let part = (self.ahead + self.waiting_len).div_ceil(lanes).max(LEAST);
            let most = self.pace.push.min(part);
            if !is_all_read && self.waiting_len < most {
                return;
            }
            let Some(lane) = self.free.pop() else { return };
            let (mut len, mut pieces, mut songs) = (0, Vec::new(), Vec::new());
            while let Some((piece, song)) = self.waiting.pop_front_if(|(piece, _)| len == 0 || len + piece.len <= most)
            {
                len += piece.len;
                pieces.push(piece);
                if songs.last() != Some(&song) {
                    songs.push(song);
                }
            }
            self.waiting_len -= len;
            let _ = self.puts[lane].send((pieces, message(self.this, self.songs, &songs)));
        }
    }

    fn has_read(&mut self, song: usize, read: std::result::Result<(Recipe, Vec<Piece>), String>) {
        self.reading -= 1;
        self.ahead -= self.songs[song].new_len();
        let (recipe, pieces) = match read {
            Ok(read) => read,
            Err(why) => return self.out.failed.push((self.songs[song].song.clone(), why)),
        };
        let mut missing = HashSet::new();
        for piece in pieces.into_iter().filter(|piece| !self.there.contains(&piece.name)) {
            missing.insert(piece.name.clone());
            // Another song may have brought the same cover already.
            if self.planned.insert(piece.name.clone()) {
                self.out.bytes += piece.len;
                self.waiting_len += piece.len;
                self.waiting.push_back((piece, song));
            }
        }
        self.open.push(Open { song, recipe, missing });
    }

    fn has_put(&mut self, pieces: &[Piece], took: Duration) {
        let mut len = 0;
        for piece in pieces {
            len += piece.len;
            self.there.insert(piece.name.clone());
            for open in &mut self.open {
                open.missing.remove(&piece.name);
            }
        }
        if len >= LEAST / 2 {
            let speed = len as f64 / took.as_secs_f64().max(0.001);
            self.pace.push = ((speed * PUSH.as_secs_f64()) as u64).clamp(LEAST, MOST);
            self.out.push = Some(self.pace.push);
        }
    }

    /// Tells the library of the songs that are all there.
    fn note_whole(&mut self) -> Result<()> {
        let whole: Vec<Open> = self.open.extract_if(.., |open| open.missing.is_empty()).collect();
        if whole.is_empty() {
            return Ok(());
        }
        (self.library)(&mut |db| {
            db.with_write_tx_in(|db| {
                for open in &whole {
                    let mine = &self.songs[open.song];
                    note_sent(db, &mine.song, &FileIs { path: mine.path.clone(), recipe: open.recipe.clone() })?;
                }
                Ok(())
            })
        })?;
        self.out.songs += whole.len();
        Ok(())
    }
}

/// "PC: 24 songs", and which.
fn message(this: &Device, songs: &[Mine], which: &[usize]) -> String {
    let plain = |text: &str| text.chars().filter(|c| !c.is_control()).take(120).collect::<String>();
    let count = if which.len() == 1 { "1 song".to_owned() } else { format!("{} songs", which.len()) };
    let names: Vec<String> = which.iter().map(|n| plain(&songs[*n].name)).collect();
    format!("{}: {count}\n\n{}", plain(&this.name), names.join("\n"))
}

/// Where the files that come are put.
pub trait Folder: Sync {
    /// A new file of this size for a song that was at `path` in its music folder elsewhere.
    fn begin(&self, path: &str, size: u64) -> io::Result<Box<dyn Coming>>;

    /// Whether this song already lies where it would be put: the library may not have seen it yet.
    fn has(&self, _path: &str, _song: &str) -> bool {
        false
    }

    /// How many bytes still fit, where that is known.
    fn room(&self) -> Option<u64> {
        None
    }
}

/// A file that is not all there yet. The library does not see it, and dropped it leaves nothing.
pub trait Coming: Write {
    fn file(&self) -> &Path;
    /// It is whole: gives it its name.
    fn keep(self: Box<Self>) -> io::Result<()>;
}

/// Fetches songs from the front of `songs`, over every lane of the storage at once. Their files appear
/// whole or not at all.
pub fn take(
    library: Library,
    storage: &mut dyn Pieces,
    songs: &[Away],
    folder: &dyn Folder,
    watch: Watch,
) -> Result<Carried> {
    let mut out = Carried::default();
    let mut recipes: Vec<(&Away, String, Recipe)> = Vec::new();
    library(&mut |db| {
        let mut held = 0;
        let mut paths = HashSet::new();
        for away in songs.iter().take(TOGETHER) {
            // One the storage has no more is done with too.
            if let Some((path, recipe)) = recipe_of(db, &away.song)? {
                held += recipe.parts.iter().filter(|part| !part.is_audio()).map(|part| part.2).sum::<u64>();
                // Two songs of one name would be written to one place at the same time.
                let is_first = paths.insert(path.to_lowercase());
                if (held > HELD || !is_first) && !recipes.is_empty() {
                    break;
                }
                recipes.push((away, path, recipe));
            }
            out.looked_at += 1;
        }
        Ok(())
    })?;
    let shelf = Shelf::open(storage, recipes.iter().map(|(.., recipe)| recipe))?;
    let (signs, next) = (Signs::default(), AtomicUsize::new(0));
    let one = |lane: &mut dyn Pieces, watch: Watch, n: usize| -> Result<u64> {
        let (away, path, recipe) = &recipes[n];
        if folder.has(path, &away.song) {
            return Ok(0);
        }
        is_sound(path, recipe)?;
        shelf.whole(path, recipe)?;
        let mut coming = folder.begin(path, recipe.size)?;
        shelf.build(lane, path, recipe, &[], &mut *coming, watch)?;
        coming.flush()?;
        is_music(coming.file(), &away.song, path)?;
        coming.keep()?;
        Ok(recipe.size)
    };
    let mut done: Vec<(usize, Result<u64>)> = Vec::new();
    let mut is_stopped = false;
    std::thread::scope(|scope| {
        let (say, heard) = channel();
        for lane in storage.lanes() {
            let (say, signs, next, one, count) = (say.clone(), &signs, &next, &one, recipes.len());
            scope.spawn(move || {
                while signs.goes_on(0) {
                    let n = next.fetch_add(1, Ordering::Relaxed);
                    if n >= count {
                        return;
                    }
                    let came = one(lane, &mut |more| signs.goes_on(more), n);
                    if came.as_ref().is_err_and(|why| !is_of_one(why)) {
                        signs.end();
                    }
                    if say.send((n, came)).is_err() {
                        return;
                    }
                }
            });
        }
        drop(say);
        loop {
            let said = heard.recv_timeout(Duration::from_millis(100));
            let is_over = matches!(said, Err(RecvTimeoutError::Disconnected));
            done.extend(said);
            if !is_stopped && !watch(signs.gone.swap(0, Ordering::Relaxed)) {
                is_stopped = true;
                signs.end();
            }
            if is_over {
                break;
            }
        }
    });
    // The error that ended it, not those of the lanes that stopped because of it.
    let is_end = |(_, came): &(usize, Result<u64>)| came.as_ref().is_err_and(|why| !is_of_one(why));
    if let Some(at) = done.iter().position(is_end) {
        done.swap(0, at);
        done.swap_remove(0).1?;
    }
    if is_stopped {
        return Err(SyncError::Stopped);
    }
    done.sort_by_key(|(n, _)| *n);
    for (n, came) in done {
        out.count(&recipes[n].0.song, came)?;
    }
    Ok(out)
}

/// Whether only this song is wrong, and the others can go on.
fn is_of_one(why: &SyncError) -> bool {
    matches!(why, SyncError::Broken { .. } | SyncError::Storage(Trouble::Odd(_)))
}

/// Gives files of this device the tags and pictures that the storage has for their songs; their own
/// sound stays and is not fetched. `replace` puts what is written beside a file in its place
/// ([`crate::safe_file::change`]).
pub fn change(
    library: Library,
    storage: &mut dyn Pieces,
    songs: &[Mine],
    replace: &Replace,
    watch: Watch,
) -> Result<Carried> {
    let mut out = Carried::default();
    let mut recipes: Vec<(&Mine, String, Recipe)> = Vec::new();
    library(&mut |db| {
        for mine in songs.iter().take(TOGETHER) {
            recipes.extend(recipe_of(db, &mine.song)?.map(|(path, recipe)| (mine, path, recipe)));
            out.looked_at += 1;
        }
        Ok(())
    })?;
    let shelf = Shelf::open(storage, recipes.iter().map(|(.., recipe)| recipe))?;
    for (mine, path, recipe) in &recipes {
        if !watch(0) {
            return Err(SyncError::Stopped);
        }
        let done = is_sound(path, recipe).and_then(|()| shelf.whole(path, recipe)).and_then(|()| {
            let (_, own) = sliced(&mine.file)?;
            // The id of a song is that of its first minutes. Nobody puts another sound after them.
            let is_own = |part: &Part| own.iter().any(|piece| piece.name == part.0);
            if !recipe.parts.iter().filter(|part| part.is_audio()).all(is_own) {
                return Err(SyncError::Broken { path: path.clone(), reason: "its sound is another there".into() });
            }
            if !is_as_scanned(&mine.file, mine.size, mine.mtime) {
                return Err(SyncError::Broken { path: path.clone(), reason: "the file is being changed".into() });
            }
            let mut built = Ok(());
            let replaced = replace(&mine.file, &mut |copy| {
                built = (|| {
                    let mut to = io::BufWriter::with_capacity(1 << 20, File::create(copy)?);
                    shelf.build(storage, path, recipe, &own, &mut to, watch)?;
                    to.flush()?;
                    is_music(copy, &mine.song, path)
                })();
                // What it was is told below.
                if built.is_ok() { Ok(()) } else { Err(crate::Error::Tags("it was not written".into())) }
            });
            built.and_then(|()| replaced.map_err(|e| SyncError::Broken { path: path.clone(), reason: e.to_string() }))
        });
        out.count(&mine.song, done.map(|()| recipe.size))?;
    }
    Ok(out)
}

/// Puts in the place of a file what a function writes at the path it is given, or leaves the file as
/// it was.
pub type Replace<'a> = dyn Fn(&Path, &mut dyn FnMut(&Path) -> crate::Result<()>) -> crate::Result<()> + 'a;

/// Whether a song can be asked for at all, before anything of it is.
fn is_sound(path: &str, recipe: &Recipe) -> Result<()> {
    let broken = |reason: &str| Err(SyncError::Broken { path: path.to_owned(), reason: reason.to_owned() });
    flaw(path, recipe).map_or(Ok(()), broken)
}

/// Whether what came is this song, and a music file and nothing else.
fn is_music(file: &Path, song: &str, path: &str) -> Result<()> {
    let broken = |reason: String| SyncError::Broken { path: path.to_owned(), reason };
    check(file, path).map_err(broken)?;
    let is = identify_path(file).map_err(|e| broken(e.to_string()))?.song_id.to_string();
    if is == song { Ok(()) } else { Err(broken("it is another song".into())) }
}

impl Carried {
    /// Notes how it went with one song. What is wrong with this one only does not stop the others.
    fn count(&mut self, song: &str, done: Result<u64>) -> Result<()> {
        match done {
            Ok(size) => {
                self.songs += 1;
                self.bytes += size;
            }
            Err(why) if is_of_one(&why) => self.failed.push((song.to_owned(), why.to_string())),
            Err(why) => return Err(why),
        }
        Ok(())
    }
}

/// What the storage has, and of what some songs need the small pieces themselves.
struct Shelf {
    there: HashMap<String, String>,
    held: HashMap<String, Vec<u8>>,
}

impl Shelf {
    fn open<'r>(storage: &mut dyn Pieces, recipes: impl Iterator<Item = &'r Recipe>) -> Result<Self> {
        let there = storage.there()?;
        let small: HashSet<&str> = recipes
            .flat_map(|recipe| recipe.parts.iter().filter(|part| !part.is_audio()))
            .filter_map(|part| there.get(&part.0).map(String::as_str))
            .collect();
        let small: Vec<&str> = small.into_iter().collect();
        let held = if small.is_empty() { HashMap::new() } else { storage.small(&small)? };
        Ok(Self { there, held })
    }

    /// Whether every piece of a song is there.
    fn whole(&self, path: &str, recipe: &Recipe) -> Result<()> {
        match recipe.parts.iter().find(|part| !self.there.contains_key(&part.0)) {
            Some(part) => {
                let reason = format!("{} is not there", part.0);
                Err(SyncError::Broken { path: path.to_owned(), reason })
            }
            None => Ok(()),
        }
    }

    /// Writes the file of a recipe, from pieces of a file that is here where they are the same.
    fn build(
        &self,
        storage: &mut dyn Pieces,
        path: &str,
        recipe: &Recipe,
        own: &[Piece],
        to: &mut dyn Write,
        watch: Watch,
    ) -> Result<()> {
        let broken = |reason: String| SyncError::Broken { path: path.to_owned(), reason };
        let done = build::<SyncError>(recipe, to, |Part(piece, at, len), to| {
            if let Some(own) = own.iter().find(|own| own.name == *piece) {
                io::copy(&mut own.content(*at)?.take(*len), to)?;
                return Ok(());
            }
            let id = &self.there[piece];
            if let Some(bytes) = self.held.get(id) {
                let stretch = usize::try_from(*at).ok().zip(usize::try_from(*len).ok());
                let bytes = stretch.and_then(|(at, len)| bytes.get(at..)?.get(..len));
                let bytes = bytes.ok_or_else(|| broken(format!("{piece} is too short")))?;
                watch(*len);
                return Ok(to.write_all(bytes)?);
            }
            let mut window = Window { skip: *at, left: *len, to };
            storage.get(id, &mut window, watch)
        });
        match done {
            // The pieces came and are not what the recipe says.
            Err(SyncError::Library(crate::Error::Io(e))) if e.kind() == io::ErrorKind::InvalidData => {
                Err(broken(e.to_string()))
            }
            done => done,
        }
    }
}

/// A stretch of what is written goes on, the rest is dropped.
struct Window<'a> {
    skip: u64,
    left: u64,
    to: &'a mut dyn Write,
}

impl Write for Window<'_> {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        let skipped = self.skip.min(bytes.len() as u64);
        self.skip -= skipped;
        let rest = &bytes[skipped as usize..];
        let rest = &rest[..self.left.min(rest.len() as u64) as usize];
        self.to.write_all(rest)?;
        self.left -= rest.len() as u64;
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        self.to.flush()
    }
}

/// A plain folder: the file is written beside its place and takes it in one rename.
pub struct PlainFolder {
    root: PathBuf,
    is_hidden: bool,
}

impl PlainFolder {
    pub fn new(root: PathBuf) -> Self {
        Self { root, is_hidden: false }
    }

    /// For Android, which takes nothing into its folder for music that is not called like music: a
    /// file on its way is hidden there by the beginning of its name.
    pub fn hidden(root: PathBuf) -> Self {
        Self { root, is_hidden: true }
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    /// What a file is called while it is on its way.
    fn part(&self, name: &OsStr) -> OsString {
        let mut part = OsString::new();
        match self.is_hidden {
            true => part.extend([OsStr::new(SUFFIX), OsStr::new("-"), name]),
            false => part.extend([name, OsStr::new(SUFFIX)]),
        }
        part
    }

    /// Takes away what a process that was ended left on its way.
    pub fn sweep(&self) {
        fn sweep(folder: &Path, is_part: &dyn Fn(&[u8]) -> bool) {
            for entry in std::fs::read_dir(folder).into_iter().flatten().flatten() {
                match entry.file_type() {
                    Ok(kind) if kind.is_dir() => sweep(&entry.path(), is_part),
                    Ok(kind) if kind.is_file() && is_part(entry.file_name().as_encoded_bytes()) => {
                        let _ = std::fs::remove_file(entry.path());
                    }
                    _ => {}
                }
            }
        }
        let is_hidden = self.is_hidden;
        sweep(&self.root, &|name| match is_hidden {
            true => name.starts_with(SUFFIX.as_bytes()),
            false => name.ends_with(SUFFIX.as_bytes()),
        });
    }
}

struct PlainFile {
    part: PathBuf,
    place: PathBuf,
    file: io::BufWriter<File>,
    is_kept: bool,
}

impl Folder for PlainFolder {
    fn begin(&self, path: &str, _: u64) -> io::Result<Box<dyn Coming>> {
        let place = self.root.join(safe_path(path));
        std::fs::create_dir_all(place.parent().unwrap_or(&self.root))?;
        let part = place.with_file_name(self.part(place.file_name().unwrap_or_default()));
        let file = io::BufWriter::with_capacity(1 << 20, File::create(&part)?);
        Ok(Box::new(PlainFile { part, place, file, is_kept: false }))
    }

    fn has(&self, path: &str, song: &str) -> bool {
        let place = self.root.join(safe_path(path));
        let is_it = |file: &PathBuf| identify_path(file).is_ok_and(|is| is.song_id.to_string() == song);
        names(&place).take_while(|file| file.exists()).any(|file| is_it(&file))
    }
}

impl Write for PlainFile {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.file.write(bytes)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.file.flush()
    }
}

impl Coming for PlainFile {
    fn file(&self) -> &Path {
        &self.part
    }

    fn keep(mut self: Box<Self>) -> io::Result<()> {
        self.file.flush()?;
        // A name on a file whose bytes are not on the disk yet would outlive a power cut without them.
        self.file.get_ref().sync_all()?;
        // Nothing is ever written over, also when two files look for a place at the same time.
        static PLACE: Mutex<()> = Mutex::new(());
        let _place = PLACE.lock().unwrap_or_else(PoisonError::into_inner);
        let place = names(&self.place).find(|path| !path.exists()).unwrap_or_default();
        std::fs::rename(&self.part, place)?;
        self.is_kept = true;
        Ok(())
    }
}

impl Drop for PlainFile {
    fn drop(&mut self) {
        if !self.is_kept {
            let _ = std::fs::remove_file(&self.part);
        }
    }
}

/// `Song.flac`, then `Song (2).flac` for when that is somebody else's, and so on.
fn names(place: &Path) -> impl Iterator<Item = PathBuf> + '_ {
    let (stem, extension) = (place.file_stem().unwrap_or_default(), place.extension());
    let numbered = move |n: u32| {
        let mut name = stem.to_owned();
        name.push(format!(" ({n})"));
        if let Some(extension) = extension {
            name.push(".");
            name.push(extension);
        }
        place.with_file_name(name)
    };
    std::iter::once(place.to_owned()).chain((2..).map(numbered))
}

/// A path from another system as one that is allowed here and stays inside its folder.
pub fn safe_path(path: &str) -> PathBuf {
    let steps: Vec<String> = path.split('/').map(safe_name).filter(|step| !step.is_empty()).collect();
    if steps.is_empty() { PathBuf::from("song") } else { steps.iter().collect() }
}

fn safe_name(name: &str) -> String {
    const NOT_IN_WINDOWS: [&str; 8] = ["con", "prn", "aux", "nul", "com", "lpt", "conin$", "conout$"];
    /// Bytes: 255 are the most a name may have, and a number or an ending may still come to it.
    const LONGEST: usize = 200;
    // Signs that turn the direction of writing would show a name with another ending than it has.
    let is_turn = |c: char| matches!(c, '\u{200E}' | '\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}');
    let plain = |c: char| if c.is_control() || is_turn(c) || r#"<>:"|?*\"#.contains(c) { '_' } else { c };
    let name: String = name.chars().map(plain).collect();
    // Windows drops points and spaces at the end; ".." is nothing but such.
    let name = name.trim_start().trim_end_matches(['.', ' ']);
    let (stem, extension) = match name.rfind('.') {
        Some(at) if name.len() - at <= 8 => name.split_at(at),
        _ => (name, ""),
    };
    let mut len = stem.len().min(LONGEST);
    while !stem.is_char_boundary(len) {
        len -= 1;
    }
    let first =
        stem.split('.').next().unwrap_or("").trim_end_matches(|c: char| c.is_ascii_digit() || "¹²³".contains(c));
    let first = first.trim_end().to_lowercase();
    let before = if NOT_IN_WINDOWS.contains(&first.as_str()) { "_" } else { "" };
    format!("{before}{}{extension}", &stem[..len])
}
