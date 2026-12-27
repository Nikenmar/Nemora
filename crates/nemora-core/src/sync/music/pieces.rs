//! A music file as pieces in the storage, and the pieces as a file again.
//!
//! A piece is named by its content, so one that is there already is never sent again: the sound stays
//! while tags are edited, and a cover is there once for a whole album. A [`Recipe`] tells what pieces a
//! file is put together of, to the byte.

use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use sha1::{Digest, Sha1};

use super::layout::{Kind, Span, layout};
use crate::ids;

/// No piece is longer: GitHub takes no file above 100 MiB.
const LONGEST: u64 = 95 << 20;
const VERSION: u8 = 1;
/// Before the content of a piece: `NMC`, a version, the kind, three zeros and the length.
pub(crate) const HEAD: usize = 16;

impl Kind {
    fn folder(self) -> &'static str {
        match self {
            Kind::Audio => "audio",
            Kind::Cover => "cover",
            Kind::Tags => "tags",
        }
    }
}

/// So many bytes of a piece, from there: `["audio/<name>", 0, 31457280]`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Part(pub String, pub u64, pub u64);

impl Part {
    pub fn is_audio(&self) -> bool {
        self.0.starts_with("audio/")
    }
}

/// What a file is put together of.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Recipe {
    pub size: u64,
    pub hash: String,
    pub parts: Vec<Part>,
}

impl Recipe {
    /// All of the file but its sound, which would have to be read for minutes. The sound is known to
    /// be the same by the song it is.
    pub fn outline(&self) -> String {
        let mut hash = blake3::Hasher::new();
        hash.update(&self.size.to_le_bytes());
        for part in &self.parts {
            hash.update(if part.is_audio() { b"audio" } else { part.0.as_bytes() });
            hash.update(&[0]);
            hash.update(&part.1.to_le_bytes());
            hash.update(&part.2.to_le_bytes());
        }
        name(&hash)
    }
}

/// A piece in the file it was found in.
#[derive(Debug, Clone, PartialEq)]
pub struct Piece {
    /// `<kind>/<name of the content>`, as in a [`Part`].
    pub name: String,
    file: PathBuf,
    kind: Kind,
    spans: Vec<Span>,
    /// Without its head.
    pub len: u64,
    /// Its id as a file of git, head and all.
    pub blob: String,
}

/// Where a piece is in the storage. A folder for every two characters: GitHub does not like many
/// thousands of files in one.
pub(crate) fn path_of(piece: &str) -> String {
    let (kind, name) = piece.split_once('/').unwrap_or(("", piece));
    format!("{kind}/{}/{name}.nmc", name.get(..2).unwrap_or(name))
}

/// The piece at a path of the storage.
pub(crate) fn piece_at(path: &str) -> Option<String> {
    let mut steps = path.split('/');
    let (kind, _, file) = (steps.next()?, steps.next()?, steps.next()?);
    let name = file.strip_suffix(".nmc").filter(|name| ids::decode(name).is_some())?;
    let piece = format!("{kind}/{name}");
    (path_of(&piece) == path).then_some(piece)
}

fn name(hash: &blake3::Hasher) -> String {
    let mut bytes = [0; 16];
    bytes.copy_from_slice(&hash.finalize().as_bytes()[..16]);
    ids::encode(&bytes)
}

fn head(kind: Kind, len: u64) -> [u8; HEAD] {
    let mut out = [0; HEAD];
    out[..3].copy_from_slice(b"NMC");
    out[3] = VERSION;
    out[4] = match kind {
        Kind::Audio => 1,
        Kind::Cover => 2,
        Kind::Tags => 3,
    };
    out[8..].copy_from_slice(&len.to_le_bytes());
    out
}

/// How long the content after this head is.
pub(crate) fn content_len(head: &[u8]) -> Result<u64, String> {
    match head {
        [b'N', b'M', b'C', VERSION, _, _, _, _, len @ ..] if len.len() == 8 => {
            Ok(len.iter().rev().fold(0, |n, b| n << 8 | u64::from(*b)))
        }
        [b'N', b'M', b'C', ..] => Err("a piece of a newer Nemora".into()),
        _ => Err("it is not a piece of music".into()),
    }
}

/// A piece that is only planned: its kind, where it is in the file and what is read of it so far.
struct Cut {
    kind: Kind,
    spans: Vec<Span>,
    len: u64,
}

/// What pieces a file falls into, and its stretches in order, each with its piece and its place there.
fn cuts(found: Vec<(Kind, Span)>, longest: u64) -> (Vec<Cut>, Vec<(usize, u64, Span)>) {
    let mut cuts: Vec<Cut> = Vec::new();
    let mut row = Vec::new();
    // The tags are one piece, though the sound and the pictures stand between them.
    let mut tags: Option<usize> = None;
    for (kind, mut left) in found {
        while left.len > 0 {
            let open = (kind == Kind::Tags).then_some(tags).flatten().filter(|n| cuts[*n].len < longest);
            let n = open.unwrap_or_else(|| {
                cuts.push(Cut { kind, spans: Vec::new(), len: 0 });
                cuts.len() - 1
            });
            if kind == Kind::Tags {
                tags = Some(n);
            }
            let cut = &mut cuts[n];
            let span = Span { at: left.at, len: left.len.min(longest - cut.len) };
            row.push((n, cut.len, span));
            cut.spans.push(span);
            cut.len += span.len;
            left = Span { at: left.at + span.len, len: left.len - span.len };
        }
    }
    (cuts, row)
}

/// Reads a file through and tells what it is made of; its pieces, each once, are for sending.
pub(crate) fn sliced(path: &Path) -> io::Result<(Recipe, Vec<Piece>)> {
    slice(path, LONGEST, true)
}

/// [`Recipe::outline`] of the file at `path`, whose sound is not read.
pub(crate) fn outline(path: &Path) -> io::Result<String> {
    Ok(slice(path, LONGEST, false)?.0.outline())
}

fn slice(path: &Path, longest: u64, with_sound: bool) -> io::Result<(Recipe, Vec<Piece>)> {
    let mut file = File::open(path)?;
    let (cuts, row) = cuts(layout(&mut file)?, longest);
    let mut whole = blake3::Hasher::new();
    let mut hashes: Vec<(blake3::Hasher, Sha1)> = cuts
        .iter()
        .map(|cut| {
            let mut blob = Sha1::new();
            blob.update(format!("blob {}\0", HEAD as u64 + cut.len));
            blob.update(head(cut.kind, cut.len));
            (blake3::Hasher::new(), blob)
        })
        .collect();
    file.rewind()?;
    let mut buffer = vec![0; 1 << 20];
    let mut size = 0;
    for (n, _, span) in &row {
        size += span.len;
        if !with_sound && cuts[*n].kind == Kind::Audio {
            file.seek(SeekFrom::Current(span.len as i64))?;
            continue;
        }
        let mut left = span.len;
        while left > 0 {
            let bytes = &mut buffer[..left.min(1 << 20) as usize];
            file.read_exact(bytes)?;
            whole.update(bytes);
            hashes[*n].0.update(bytes);
            hashes[*n].1.update(&bytes);
            left -= bytes.len() as u64;
        }
    }
    let names: Vec<String> =
        cuts.iter().zip(&hashes).map(|(cut, (hash, _))| format!("{}/{}", cut.kind.folder(), name(hash))).collect();
    let parts = row.iter().map(|(n, at, span)| Part(names[*n].clone(), *at, span.len)).collect();
    let mut pieces: Vec<Piece> = Vec::new();
    for ((cut, name), (_, blob)) in cuts.into_iter().zip(names).zip(hashes) {
        if !pieces.iter().any(|piece| piece.name == name) {
            let blob = blob.finalize().iter().map(|b| format!("{b:02x}")).collect();
            pieces.push(Piece { name, file: path.to_owned(), kind: cut.kind, spans: cut.spans, len: cut.len, blob });
        }
    }
    Ok((Recipe { size, hash: name(&whole), parts }, pieces))
}

/// The bytes of a piece as the storage keeps them, read from the file as they are asked for.
pub struct Reading {
    file: File,
    head: io::Cursor<[u8; HEAD]>,
    spans: std::vec::IntoIter<Span>,
    left: u64,
}

impl Piece {
    pub fn is_tags(&self) -> bool {
        self.kind == Kind::Tags
    }

    pub fn open(&self) -> io::Result<Reading> {
        let head = io::Cursor::new(head(self.kind, self.len));
        Ok(Reading { file: File::open(&self.file)?, head, spans: self.spans.clone().into_iter(), left: 0 })
    }

    /// Its content without the head, from this byte on.
    pub(super) fn content(&self, from: u64) -> io::Result<Reading> {
        let mut reading = self.open()?;
        reading.head.set_position(HEAD as u64);
        let mut skip = from;
        while let Some(span) = reading.spans.as_slice().first().copied().filter(|_| skip > 0) {
            reading.spans.next();
            if span.len > skip {
                reading.file.seek(SeekFrom::Start(span.at + skip))?;
                reading.left = span.len - skip;
            }
            skip = skip.saturating_sub(span.len);
        }
        Ok(reading)
    }
}

impl Read for Reading {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        if out.is_empty() {
            return Ok(0);
        }
        let n = self.head.read(out)?;
        if n > 0 {
            return Ok(n);
        }
        while self.left == 0 {
            let Some(span) = self.spans.next() else { return Ok(0) };
            self.file.seek(SeekFrom::Start(span.at))?;
            self.left = span.len;
        }
        let most = out.len().min(usize::try_from(self.left).unwrap_or(usize::MAX));
        let n = self.file.read(&mut out[..most])?;
        if n == 0 {
            return Err(io::Error::new(io::ErrorKind::UnexpectedEof, "the file became shorter"));
        }
        self.left -= n as u64;
        Ok(n)
    }
}

/// Writes a file by its recipe; `give` writes the bytes of one part. What comes out is the file the
/// recipe was made of, or an error.
pub(crate) fn build<E: From<io::Error>>(
    recipe: &Recipe,
    to: &mut dyn Write,
    mut give: impl FnMut(&Part, &mut dyn Write) -> Result<(), E>,
) -> Result<(), E> {
    let wrong = |what: &str| E::from(io::Error::new(io::ErrorKind::InvalidData, what));
    let mut out = Hashing { to, hash: blake3::Hasher::new(), len: 0 };
    for part in &recipe.parts {
        let before = out.len;
        give(part, &mut out)?;
        if out.len - before != part.2 {
            return Err(wrong("a piece is not as long as the file needs"));
        }
    }
    if out.len != recipe.size || name(&out.hash) != recipe.hash {
        return Err(wrong("the pieces do not make the file they were cut from"));
    }
    Ok(out.to.flush()?)
}

struct Hashing<'a> {
    to: &'a mut dyn Write,
    hash: blake3::Hasher,
    len: u64,
}

impl Write for Hashing<'_> {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        let n = self.to.write(bytes)?;
        self.hash.update(&bytes[..n]);
        self.len += n as u64;
        Ok(n)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.to.flush()
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use super::super::super::git::blob_id;
    use super::*;

    struct Folder(PathBuf);

    impl Folder {
        fn new() -> Self {
            let folder = std::env::temp_dir().join(format!("nemora-pieces-{}", ids::random()));
            std::fs::create_dir_all(&folder).unwrap();
            Self(folder)
        }

        fn file(&self, name: &str, bytes: &[u8]) -> PathBuf {
            let path = self.0.join(name);
            std::fs::write(&path, bytes).unwrap();
            path
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn block(kind: u8, body: &[u8]) -> Vec<u8> {
        [&[kind], &(body.len() as u32).to_be_bytes()[1..], body].concat()
    }

    /// A FLAC to look at, with a title and a picture; nobody could play it.
    fn flac(title: &str, picture: u8, sound: usize) -> Vec<u8> {
        let mut cover = vec![0; 28];
        cover.extend(20_000u32.to_be_bytes());
        cover.extend(vec![picture; 20_000]);
        let sound: Vec<u8> = (0..sound as u32).map(|n| (n * 31 % 251) as u8).collect();
        [
            b"fLaC".to_vec(),
            block(0, &[1; 34]),
            block(4, title.as_bytes()),
            block(6, &cover),
            block(0x81, &[0; 64]),
            sound,
        ]
        .concat()
    }

    fn built(recipe: &Recipe, pieces: &HashMap<String, Vec<u8>>) -> io::Result<Vec<u8>> {
        let mut out = Vec::new();
        build::<io::Error>(recipe, &mut out, |part, to| {
            let whole = &pieces[&part.0];
            assert_eq!(content_len(&whole[..HEAD]).unwrap(), (whole.len() - HEAD) as u64);
            let from = HEAD + part.1 as usize;
            to.write_all(&whole[from..from + part.2 as usize])
        })?;
        Ok(out)
    }

    fn kept(pieces: &[Piece]) -> HashMap<String, Vec<u8>> {
        let read = |piece: &Piece| {
            let mut bytes = Vec::new();
            piece.open().unwrap().read_to_end(&mut bytes).unwrap();
            assert_eq!(blob_id(&bytes), piece.blob);
            (piece.name.clone(), bytes)
        };
        pieces.iter().map(read).collect()
    }

    #[test]
    fn a_file_comes_back_to_the_byte_however_small_its_pieces() {
        let folder = Folder::new();
        for (n, bytes) in [flac("A song", 5, 70_000), b"OggS and nothing else".to_vec(), vec![], vec![8; 200_000]]
            .into_iter()
            .enumerate()
        {
            let path = folder.file(&format!("{n}.bin"), &bytes);
            for longest in [LONGEST, 50_000, 999] {
                let (recipe, pieces) = slice(&path, longest, true).unwrap();
                assert!(pieces.iter().all(|piece| piece.len <= longest));
                let named: std::collections::HashSet<&str> = recipe.parts.iter().map(|part| part.0.as_str()).collect();
                assert_eq!(named.len(), pieces.len());
                assert_eq!(built(&recipe, &kept(&pieces)).unwrap(), bytes, "{n} by {longest}");
            }
        }
    }

    #[test]
    fn new_tags_leave_the_sound_and_the_cover_as_they_were() {
        let folder = Folder::new();
        let old = sliced(&folder.file("old", &flac("A song", 5, 70_000))).unwrap();
        let new = sliced(&folder.file("new", &flac("A song with a longer name", 5, 70_000))).unwrap();
        let names = |pieces: &[Piece]| pieces.iter().map(|piece| piece.name.clone()).collect::<Vec<_>>();
        let (old_names, new_names) = (names(&old.1), names(&new.1));
        assert_eq!(old_names.len(), 3);
        let other: Vec<&String> = new_names.iter().filter(|name| !old_names.contains(name)).collect();
        assert!(matches!(other.as_slice(), [name] if name.starts_with("tags/")), "{other:?}");
        assert_ne!(old.0.outline(), new.0.outline());
    }

    #[test]
    fn an_outline_needs_no_sound_and_sees_everything_else() {
        let folder = Folder::new();
        let same = folder.file("same", &flac("A song", 5, 70_000));
        assert_eq!(outline(&same).unwrap(), sliced(&same).unwrap().0.outline());
        for (n, other) in
            [flac("B song", 5, 70_000), flac("A song", 6, 70_000), flac("A song", 5, 70_001)].into_iter().enumerate()
        {
            assert_ne!(outline(&same).unwrap(), outline(&folder.file(&n.to_string(), &other)).unwrap(), "{n}");
        }
    }

    #[test]
    fn a_wrong_piece_never_makes_a_file() {
        let folder = Folder::new();
        let path = folder.file("song", &flac("A song", 5, 70_000));
        let (recipe, pieces) = sliced(&path).unwrap();
        let good = kept(&pieces);
        for name in good.keys() {
            let mut bad = good.clone();
            *bad.get_mut(name).unwrap().last_mut().unwrap() ^= 1;
            assert!(built(&recipe, &bad).is_err(), "{name}");
        }
        let mut short = recipe.clone();
        short.parts.pop();
        assert!(built(&short, &good).is_err());
    }

    /// `NEMORA_MUSIC` names a folder of real songs; they are only read.
    #[test]
    #[ignore = "needs real music"]
    fn real_files_fall_into_sound_covers_and_tags_and_come_back() {
        let folder = std::env::var("NEMORA_MUSIC").expect("NEMORA_MUSIC");
        let mut files: Vec<PathBuf> = std::fs::read_dir(folder).unwrap().map(|e| e.unwrap().path()).collect();
        files.retain(|path| path.is_file());
        files.sort();
        let began = std::time::Instant::now();
        let mut of_kinds: HashMap<(String, Kind), (usize, u64)> = HashMap::new();
        for path in &files {
            let kind = path.extension().unwrap_or_default().to_string_lossy().to_lowercase();
            for (what, span) in layout(&mut File::open(path).unwrap()).unwrap() {
                let of = of_kinds.entry((kind.clone(), what)).or_default();
                *of = (of.0 + 1, of.1 + span.len);
            }
        }
        println!("{} files looked through in {:?}", files.len(), began.elapsed());
        let mut of_kinds: Vec<_> = of_kinds.into_iter().collect();
        of_kinds.sort();
        for ((kind, what), (n, len)) in of_kinds {
            println!("{kind:>5} {what:?}: {n} stretches, {:.1} MB", len as f64 / 1e6);
        }
        let began = std::time::Instant::now();
        let outlines: Vec<String> = files.iter().map(|path| outline(path).unwrap()).collect();
        println!("outlines of all in {:?}", began.elapsed());
        let (began, mut read) = (std::time::Instant::now(), 0);
        for (path, outline) in files.iter().zip(outlines).step_by(files.len() / 25 + 1) {
            let (recipe, pieces) = sliced(path).unwrap();
            assert_eq!(recipe.outline(), outline);
            let by_name: HashMap<&str, &Piece> = pieces.iter().map(|piece| (piece.name.as_str(), piece)).collect();
            build::<io::Error>(&recipe, &mut io::sink(), |part, to| {
                let mut from = by_name[part.0.as_str()].open()?;
                io::copy(&mut from.by_ref().take(HEAD as u64 + part.1), &mut io::sink())?;
                io::copy(&mut from.take(part.2), to).map(|_| ())
            })
            .unwrap_or_else(|e| panic!("{}: {e}", path.display()));
            read += recipe.size;
        }
        println!("cut and put together: {:.0} MB in {:?}", read as f64 / 1e6, began.elapsed());
    }

    #[test]
    fn a_piece_has_one_place() {
        let piece = format!("audio/{}", ids::random());
        assert_eq!(piece_at(&path_of(&piece)).as_deref(), Some(piece.as_str()));
        for other in ["audio/ab/abc.nmc", "README.md", "audio/zz", ""] {
            assert_eq!(piece_at(other), None, "{other}");
        }
        assert!(content_len(b"NMC\x02\0\0\0\0\0\0\0\0\0\0\0\0").is_err());
        assert!(content_len(b"fLaC").is_err());
    }
}
