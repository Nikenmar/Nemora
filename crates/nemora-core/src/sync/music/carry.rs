//! Songs on their way: from this device's files into the storage and back.

use std::collections::{HashMap, HashSet};
use std::fs::File;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use super::pieces::{Part, Piece, Recipe, build, sliced};
use super::standing::{Away, Mine, is_as_scanned, note_sent, recipe_of};
use super::{Library, Pieces, Watch};
use crate::identity::identify_path;
use crate::sync::record::FileIs;
use crate::sync::{Device, Result, SyncError, TRIES, Trouble};

/// What is held of the small pieces of songs that are fetched together.
const HELD: u64 = 32 << 20;
/// Songs whose small pieces are asked for with one question.
const TOGETHER: usize = 24;

/// What one batch came to.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Carried {
    /// How many songs from the front of the list are done with, one way or the other.
    pub looked_at: usize,
    pub songs: usize,
    pub bytes: u64,
    /// Those that did not go, and why. The others go on without them.
    pub failed: Vec<(String, String)>,
}

/// Sends songs from the front of `songs`, about `budget` bytes of them: what does not make it before
/// a break is sent again. A song is told to the other devices only when all of it is there.
pub fn send(
    library: Library,
    storage: &mut dyn Pieces,
    songs: &[Mine],
    this: &Device,
    budget: u64,
    watch: Watch,
) -> Result<Carried> {
    let mut there = storage.there()?;
    let mut out = Carried::default();
    let (mut ready, mut new): (Vec<(&Mine, Recipe)>, Vec<Piece>) = (Vec::new(), Vec::new());
    let mut planned: HashSet<String> = HashSet::new();
    for mine in songs {
        if out.bytes >= budget {
            break;
        }
        if !watch(0) {
            return Err(SyncError::Stopped);
        }
        out.looked_at += 1;
        let is_same = || is_as_scanned(&mine.file, mine.size, mine.mtime);
        match sliced(&mine.file) {
            Ok((recipe, pieces)) if is_same() => {
                for piece in pieces {
                    if !there.contains_key(&piece.name) && planned.insert(piece.name.clone()) {
                        out.bytes += piece.len;
                        new.push(piece);
                    }
                }
                ready.push((mine, recipe));
            }
            Ok(_) => out.failed.push((mine.song.clone(), "the file is being changed".into())),
            Err(e) => out.failed.push((mine.song.clone(), e.to_string())),
        }
    }
    let mut device = String::new();
    library(&mut |db| {
        device = db.device_id()?;
        Ok(())
    })?;
    let message = message(this, &ready);
    let mut tries = 0;
    while !new.is_empty() {
        // One long mix may be more than a break should cost.
        let mut len = 0;
        let fits = |piece: &&Piece| {
            len += piece.len;
            len <= budget
        };
        let n = new.iter().take_while(fits).count().max(1);
        if storage.put(&device, &new[..n], &message, watch)? {
            new.drain(..n);
            tries = 0;
            continue;
        }
        tries += 1;
        if tries == TRIES {
            return Err(SyncError::Busy);
        }
        there = storage.there()?;
        new.retain(|piece| !there.contains_key(&piece.name));
    }
    library(&mut |db| {
        db.with_write_tx_in(|db| {
            for (mine, recipe) in &ready {
                note_sent(db, &mine.song, &FileIs { path: mine.path.clone(), recipe: recipe.clone() })?;
            }
            Ok(())
        })
    })?;
    out.songs = ready.len();
    Ok(out)
}

/// "PC: 24 songs", and which.
fn message(this: &Device, songs: &[(&Mine, Recipe)]) -> String {
    let plain = |text: &str| text.chars().filter(|c| !c.is_control()).take(120).collect::<String>();
    let count = if songs.len() == 1 { "1 song".to_owned() } else { format!("{} songs", songs.len()) };
    let names: Vec<String> = songs.iter().map(|(mine, _)| plain(&mine.name)).collect();
    format!("{}: {count}\n\n{}", plain(&this.name), names.join("\n"))
}

/// Where the files that come are put.
pub trait Folder {
    /// A new file of this size for a song that was at `path` in its music folder elsewhere.
    fn begin(&self, path: &str, size: u64) -> io::Result<Box<dyn Coming>>;
}

/// A file that is not all there yet. The library does not see it, and dropped it leaves nothing.
pub trait Coming: Write {
    fn file(&self) -> &Path;
    /// It is whole: gives it its name.
    fn keep(self: Box<Self>) -> io::Result<()>;
}

/// Fetches songs from the front of `songs`. Their files appear whole or not at all.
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
        for away in songs.iter().take(TOGETHER) {
            // One the storage has no more is done with too.
            if let Some((path, recipe)) = recipe_of(db, &away.song)? {
                held += recipe.parts.iter().filter(|part| !part.is_audio()).map(|part| part.2).sum::<u64>();
                if held > HELD && !recipes.is_empty() {
                    break;
                }
                recipes.push((away, path, recipe));
            }
            out.looked_at += 1;
        }
        Ok(())
    })?;
    let there = storage.there()?;
    let small: HashSet<&str> = recipes
        .iter()
        .flat_map(|(.., recipe)| recipe.parts.iter().filter(|part| !part.is_audio()))
        .filter_map(|part| there.get(&part.0).map(String::as_str))
        .collect();
    let small: Vec<&str> = small.into_iter().collect();
    let held = if small.is_empty() { HashMap::new() } else { storage.small(&small)? };
    for (away, path, recipe) in &recipes {
        match fetch(storage, &there, &held, away, path, recipe, folder, watch) {
            Ok(()) => {
                out.songs += 1;
                out.bytes += recipe.size;
            }
            // Of this song only: the others may be all right.
            Err(error @ (SyncError::Broken { .. } | SyncError::Storage(Trouble::Odd(_)))) => {
                out.failed.push((away.song.clone(), error.to_string()));
            }
            Err(error) => return Err(error),
        }
    }
    Ok(out)
}

#[allow(clippy::too_many_arguments)]
fn fetch(
    storage: &mut dyn Pieces,
    there: &HashMap<String, String>,
    held: &HashMap<String, Vec<u8>>,
    away: &Away,
    path: &str,
    recipe: &Recipe,
    folder: &dyn Folder,
    watch: Watch,
) -> Result<()> {
    let broken = |reason: String| SyncError::Broken { path: path.to_owned(), reason };
    if let Some(part) = recipe.parts.iter().find(|part| !there.contains_key(&part.0)) {
        return Err(broken(format!("{} is not there", part.0)));
    }
    let mut coming = folder.begin(path, recipe.size)?;
    let done = build::<SyncError>(recipe, &mut *coming, |Part(piece, at, len), to| {
        let id = &there[piece];
        if let Some(bytes) = held.get(id) {
            let bytes = usize::try_from(*at).ok().and_then(|at| bytes.get(at..)?.get(..usize::try_from(*len).ok()?));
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
            return Err(broken(e.to_string()));
        }
        done => done?,
    }
    coming.flush()?;
    let is = identify_path(coming.file()).map_err(|e| broken(e.to_string()))?.song_id.to_string();
    if is != away.song {
        return Err(broken("it is another song".into()));
    }
    Ok(coming.keep()?)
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
pub struct PlainFolder(pub PathBuf);

struct PlainFile {
    part: PathBuf,
    place: PathBuf,
    file: io::BufWriter<File>,
    is_kept: bool,
}

impl Folder for PlainFolder {
    fn begin(&self, path: &str, _: u64) -> io::Result<Box<dyn Coming>> {
        let place = self.0.join(safe_path(path));
        std::fs::create_dir_all(place.parent().unwrap_or(&self.0))?;
        let mut part = place.file_name().unwrap_or_default().to_owned();
        part.push(crate::safe_file::SUFFIX);
        let part = place.with_file_name(part);
        let file = io::BufWriter::with_capacity(1 << 20, File::create(&part)?);
        Ok(Box::new(PlainFile { part, place, file, is_kept: false }))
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
        let place = free_name(&self.place);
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

/// `Song.flac`, or `Song (2).flac` when that is somebody else's: nothing is ever written over.
fn free_name(place: &Path) -> PathBuf {
    let (stem, extension) = (place.file_stem().unwrap_or_default(), place.extension());
    let numbered = |n: u32| {
        let mut name = stem.to_owned();
        name.push(format!(" ({n})"));
        if let Some(extension) = extension {
            name.push(".");
            name.push(extension);
        }
        place.with_file_name(name)
    };
    std::iter::once(place.to_owned()).chain((2..).map(numbered)).find(|path| !path.exists()).unwrap_or_default()
}

/// A path from another system as one that is allowed here and stays inside its folder.
pub fn safe_path(path: &str) -> PathBuf {
    let steps: Vec<String> = path.split('/').map(safe_name).filter(|step| !step.is_empty()).collect();
    if steps.is_empty() { PathBuf::from("song") } else { steps.iter().collect() }
}

fn safe_name(name: &str) -> String {
    const NOT_IN_WINDOWS: [&str; 6] = ["con", "prn", "aux", "nul", "com", "lpt"];
    /// Bytes: 255 are the most a name may have, and a number or an ending may still come to it.
    const LONGEST: usize = 200;
    let plain = |c: char| if c.is_control() || r#"<>:"|?*\"#.contains(c) { '_' } else { c };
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
    let first = stem.split('.').next().unwrap_or("").trim_end_matches(|c: char| c.is_ascii_digit()).to_lowercase();
    let before = if NOT_IN_WINDOWS.contains(&first.as_str()) { "_" } else { "" };
    format!("{before}{}{extension}", &stem[..len])
}
