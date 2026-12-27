//! Pieces of music in the same repository. Every device has a branch of its own for them,
//! `music/<device>`: sending takes long, and nobody can be faster there. A piece is named by its
//! content, so what the storage has is simply all the branches together.
//!
//! A piece goes from the user's file into the connection and from the connection into a file; it is
//! never held as a whole.

use std::io::{self, BufRead, BufReader, Cursor, Read, Write};
use std::time::Instant;

use flate2::Compression;
use flate2::bufread::ZlibDecoder;
use flate2::read::ZlibEncoder;
use sha1::{Digest, Sha1};
use ureq::SendBody;

use super::object::hex;
use super::*;
use crate::sync::music::{HEAD, Piece, Pieces, Watch, content_len, path_of, piece_at};

pub(super) const BRANCHES: &str = "refs/heads/music/";
/// A server takes apart what was sent before it answers.
const DIGESTS: Duration = Duration::from_secs(600);
/// A connection over which nothing goes for this long is gone.
const SILENCE: Duration = Duration::from_secs(60);

/// Connections at the same time.
const LANES: usize = 6;

pub struct GitMusic {
    lanes: Vec<Lane>,
}

/// One connection.
struct Lane {
    git: Git,
    /// What its branch has after the name of the device: two pushes into one branch would be in each
    /// other's way.
    suffix: String,
    /// By device.
    branches: BTreeMap<String, Branch>,
}

#[derive(Clone)]
struct Branch {
    commit: String,
    files: BTreeMap<String, Entry>,
    /// When something was last put there.
    at: i64,
}

impl GitMusic {
    pub fn new(url: &str, token: &str) -> Self {
        let suffix = |n| if n == 1 { String::new() } else { format!("-{n}") };
        Self { lanes: (1..=LANES).map(|n| Lane::new(url, token, suffix(n))).collect() }
    }
}

impl Lane {
    /// Two connections to the same place may differ thirty times in speed, by the way each happens to
    /// take. A slow one is not kept.
    fn went(&mut self, bytes: u64, since: Instant) {
        const ENOUGH: u64 = 4 << 20;
        const SLOW: f64 = 3e6;
        if bytes >= ENOUGH && (bytes as f64) < SLOW * since.elapsed().as_secs_f64() {
            self.git.connect_anew();
        }
    }

    fn new(url: &str, token: &str, suffix: String) -> Self {
        let mut git = Git::new(url, token);
        let config =
            Git::config().timeout_recv_response(Some(DIGESTS)).timeout_per_write(Some(SILENCE)).timeout_global(None);
        git.agent = config.build().into();
        Self { git, suffix, branches: BTreeMap::new() }
    }
}

impl Pieces for GitMusic {
    fn there(&mut self) -> Result<HashMap<String, String>> {
        let (first, others) = self.lanes.split_at_mut(1);
        let there = first[0].there()?;
        for lane in others {
            let its = first[0].branches.iter().filter(|(device, _)| device.ends_with(&lane.suffix));
            lane.branches = its.map(|(device, branch)| (device.clone(), branch.clone())).collect();
        }
        Ok(there)
    }

    fn put(&mut self, device: &str, pieces: &[Piece], message: &str, watch: Watch) -> Result<bool> {
        self.lanes[0].put(device, pieces, message, watch)
    }

    fn lanes(&mut self) -> Vec<&mut (dyn Pieces + Send)> {
        self.lanes.iter_mut().map(|lane| lane as _).collect()
    }

    fn small(&mut self, ids: &[&str]) -> Result<HashMap<String, Vec<u8>>> {
        self.lanes[0].small(ids)
    }

    fn drop(&mut self, pieces: &dyn Fn(&str, i64) -> bool, message: &str) -> Result<usize> {
        self.lanes[0].drop(pieces, message)
    }

    fn get(&mut self, id: &str, to: &mut dyn Write, watch: Watch) -> Result<()> {
        self.lanes[0].get(id, to, watch)
    }
}

impl Pieces for Lane {
    fn there(&mut self) -> Result<HashMap<String, String>> {
        let refs = self.git.refs(BRANCHES)?;
        let mut before = std::mem::take(&mut self.branches);
        for (name, commit) in refs {
            let Some(device) = name.strip_prefix(BRANCHES) else { continue };
            let branch = match before.remove(device).filter(|branch| branch.commit == commit) {
                Some(branch) => branch,
                None => {
                    let (files, at) = self.git.files_of(&commit)?;
                    Branch { commit, files, at }
                }
            };
            self.branches.insert(device.to_owned(), branch);
        }
        let files = self.branches.values().flat_map(|branch| &branch.files);
        Ok(files.filter_map(|(path, entry)| Some((piece_at(path)?, entry.id.clone()))).collect())
    }

    fn put(&mut self, device: &str, pieces: &[Piece], message: &str, watch: Watch) -> Result<bool> {
        let device = &format!("{device}{}", self.suffix);
        let empty = Branch { commit: String::new(), files: BTreeMap::new(), at: 0 };
        let mine = self.branches.get(device).unwrap_or(&empty);
        let mut files = mine.files.clone();
        for piece in pieces {
            files.insert(path_of(&piece.name), Entry { mode: FILE.into(), id: piece.blob.clone() });
        }
        let known: HashSet<String> = object::trees_of(&mine.files).into_iter().map(|t| t.id).collect();
        let mut trees = object::trees_of(&files);
        let root = trees.last().map(|t| t.id.clone()).unwrap_or_default();
        let parent = Some(mine.commit.as_str()).filter(|c| !c.is_empty());
        let commit = object::commit(&root, parent, message, now_ms());
        let (old, new) = (parent.unwrap_or(NOTHING).to_owned(), commit.id.clone());

        let mut is_in = HashSet::new();
        trees.retain(|tree| !known.contains(&tree.id) && is_in.insert(tree.id.clone()));
        let small = std::iter::once(&commit).chain(&trees).map(Source::Small);
        let sources: Vec<Source> = small.chain(pieces.iter().map(Source::Piece)).collect();
        let branch = format!("{BRANCHES}{device}");
        let mut ask = line(&format!("{old} {new} {branch}\0report-status agent=nemora"));
        ask.extend(b"0000");
        let began = Instant::now();
        let mut body = Cursor::new(ask).chain(Packing::new(sources, watch));
        let answer = self.git.ask("git-receive-pack", SendBody::from_reader(&mut body));
        if let Some(why) = body.get_mut().1.why.take() {
            return Err(why);
        }
        let answer = read_whole(answer?)?;
        self.went(pieces.iter().map(|piece| piece.len).sum(), began);
        let report: Vec<String> =
            lines(&answer)?.into_iter().flatten().map(|l| String::from_utf8_lossy(l).trim_end().to_owned()).collect();
        if report.contains(&format!("ok {branch}")) {
            self.branches.insert(device.to_owned(), Branch { commit: new, files, at: now_ms() });
            return Ok(true);
        }
        let now = self.git.refs(&branch)?.into_iter().find(|(name, _)| *name == branch);
        let now = now.map_or(NOTHING.to_owned(), |(_, id)| id);
        if now != old { Ok(false) } else { Err(Trouble::Refused(report.join("; ")).into()) }
    }

    fn lanes(&mut self) -> Vec<&mut (dyn Pieces + Send)> {
        vec![self]
    }

    fn small(&mut self, ids: &[&str]) -> Result<HashMap<String, Vec<u8>>> {
        let got = self.git.fetch(ids, &[])?;
        got.into_values().map(|blob| Ok((blob.id, content(blob.body)?))).collect()
    }

    /// A branch something goes from begins anew with one commit: what only its past had, GitHub throws
    /// away in its own time. The pieces that stay are there already and are not sent.
    fn drop(&mut self, pieces: &dyn Fn(&str, i64) -> bool, message: &str) -> Result<usize> {
        let mut count = 0;
        for (device, branch) in self.branches.clone() {
            let mut files = branch.files.clone();
            files.retain(|path, _| !piece_at(path).is_some_and(|piece| pieces(&piece, branch.at)));
            let less = branch.files.len() - files.len();
            if less == 0 {
                continue;
            }
            let name = format!("{BRANCHES}{device}");
            let mut objects = Vec::new();
            let mut new = NOTHING.to_owned();
            if !files.is_empty() {
                let known: HashSet<String> = object::trees_of(&branch.files).into_iter().map(|t| t.id).collect();
                let trees = object::trees_of(&files);
                let root = trees.last().map(|t| t.id.clone()).unwrap_or_default();
                // As old as what it stands for: nobody has put anything there.
                let commit = object::commit(&root, None, message, branch.at.min(now_ms()));
                new.clone_from(&commit.id);
                let mut is_in = HashSet::new();
                objects.push(commit);
                objects.extend(trees.into_iter().filter(|t| !known.contains(&t.id) && is_in.insert(t.id.clone())));
            }
            let mut ask = line(&format!("{} {new} {name}\0report-status delete-refs agent=nemora", branch.commit));
            ask.extend(b"0000");
            if !objects.is_empty() {
                let objects: Vec<&Object> = objects.iter().collect();
                ask.extend(object::pack(&objects).map_err(|e| odd(e.to_string()))?);
            }
            let answer = self.git.post("git-receive-pack", &ask)?;
            let report = lines(&answer)?;
            let is_done =
                report.iter().flatten().any(|l| String::from_utf8_lossy(l).trim_end() == format!("ok {name}"));
            if !is_done {
                // Its device has put something there meanwhile: another day.
                if self.git.refs(&name)?.iter().find(|(n, _)| *n == name).map(|(_, id)| id) != Some(&branch.commit) {
                    continue;
                }
                let said = report.iter().flatten().map(|l| String::from_utf8_lossy(l).trim_end().to_owned());
                return Err(Trouble::Refused(said.collect::<Vec<_>>().join("; ")).into());
            }
            count += less;
            match files.is_empty() {
                true => drop(self.branches.remove(&device)),
                false => drop(self.branches.insert(device, Branch { commit: new, files, at: branch.at })),
            }
        }
        Ok(count)
    }

    fn get(&mut self, id: &str, to: &mut dyn Write, watch: Watch) -> Result<()> {
        let mut ask = line("command=fetch");
        ask.extend(b"0001");
        ask.extend(line("no-progress"));
        ask.extend(line(&format!("want {id}\n")));
        ask.extend(line("done\n"));
        ask.extend(b"0000");
        let (began, mut len) = (Instant::now(), 0);
        let answer = self.git.ask("git-upload-pack", ask.as_slice())?;
        let mut pack = BufReader::with_capacity(1 << 16, Bands { inner: answer.into_body().into_reader(), left: 0 });
        let is_whole = unpack_one(&mut pack, to, &mut |more| {
            len += more;
            watch(more)
        })?;
        self.went(len, began);
        match is_whole {
            true => Ok(()),
            // Git may tell a piece as a difference from another, which has to be held to be read.
            false => {
                let mut got = self.git.fetch(&[id], &[])?;
                let blob = got.remove(id).ok_or_else(|| odd(format!("{id} did not come")))?;
                Ok(to.write_all(&content(blob.body)?)?)
            }
        }
    }
}

fn odd(reason: impl Into<String>) -> SyncError {
    Trouble::Odd(reason.into()).into()
}

fn away(error: &io::Error) -> SyncError {
    Trouble::Away(error.to_string()).into()
}

fn content(mut piece: Vec<u8>) -> Result<Vec<u8>> {
    let len = content_len(piece.get(..HEAD).unwrap_or(&piece)).map_err(odd)?;
    piece.drain(..HEAD);
    if piece.len() as u64 == len { Ok(piece) } else { Err(odd("a piece is not as long as it says")) }
}

/// The content of the only piece in a pack; `false` when it is told as a difference.
fn unpack_one(pack: &mut impl BufRead, to: &mut dyn Write, watch: Watch) -> Result<bool> {
    let lost = |e: io::Error| match e.kind() {
        io::ErrorKind::InvalidData => odd(e.to_string()),
        _ => away(&e),
    };
    let mut head = [0; 12];
    pack.read_exact(&mut head).map_err(lost)?;
    if head != *b"PACK\0\0\0\x02\0\0\0\x01" {
        return Err(odd("it is not a pack of one piece"));
    }
    let mut byte = [0];
    pack.read_exact(&mut byte).map_err(lost)?;
    let kind = byte[0] >> 4 & 7;
    while byte[0] & 128 != 0 {
        pack.read_exact(&mut byte).map_err(lost)?;
    }
    if kind != Kind::Blob as u8 {
        return Ok(false);
    }
    let mut blob = ZlibDecoder::new(&mut *pack);
    let mut head = [0; HEAD];
    blob.read_exact(&mut head).map_err(lost)?;
    let mut left = content_len(&head).map_err(odd)?;
    let mut buffer = vec![0; 1 << 16];
    while left > 0 {
        let n = blob.read(&mut buffer[..left.min(1 << 16) as usize]).map_err(lost)?;
        if n == 0 {
            return Err(odd("a piece is cut off"));
        }
        to.write_all(&buffer[..n])?;
        left -= n as u64;
        if !watch(n as u64) {
            return Err(SyncError::Stopped);
        }
    }
    if blob.read(&mut byte).map_err(lost)? != 0 {
        return Err(odd("a piece is longer than it says"));
    }
    // Read to its end, the connection serves the next question too.
    io::copy(pack, &mut io::sink()).map_err(lost)?;
    Ok(true)
}

/// The pack inside an answer to `fetch`.
struct Bands<R> {
    inner: R,
    left: usize,
}

impl<R: Read> Read for Bands<R> {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        let wrong = |what: String| io::Error::new(io::ErrorKind::InvalidData, what);
        while self.left == 0 {
            let mut length = [0; 4];
            match self.inner.read(&mut length[..1])? {
                0 => return Ok(0),
                _ => self.inner.read_exact(&mut length[1..])?,
            }
            let length = std::str::from_utf8(&length).ok().and_then(|n| usize::from_str_radix(n, 16).ok());
            let Some(length) = length else { return Err(wrong("the answer is not git's".into())) };
            if length <= 4 {
                continue;
            }
            let mut band = [0];
            self.inner.read_exact(&mut band)?;
            self.left = length - 5;
            if band[0] != 1 {
                let mut words = vec![0; std::mem::take(&mut self.left)];
                self.inner.read_exact(&mut words)?;
                // "ERR ..." or the third band; the rest only tells how it goes.
                if band[0] == 3 || band[0] == b'E' && words.starts_with(b"RR ") {
                    return Err(wrong(String::from_utf8_lossy(&words).trim().to_owned()));
                }
            }
        }
        let most = out.len().min(self.left);
        let n = self.inner.read(&mut out[..most])?;
        if n == 0 && most > 0 {
            return Err(io::ErrorKind::UnexpectedEof.into());
        }
        self.left -= n;
        Ok(n)
    }
}

enum Source<'a> {
    Small(&'a Object),
    Piece(&'a Piece),
}

/// A pack that is made while it is sent.
struct Packing<'a, 'w> {
    sources: std::vec::IntoIter<Source<'a>>,
    /// Bytes that are ready to go.
    ready: Cursor<Vec<u8>>,
    body: Option<ZlibEncoder<Checked<'a>>>,
    sum: Sha1,
    is_done: bool,
    watch: Watch<'w>,
    /// Why it broke off, when it was not the connection.
    why: Option<SyncError>,
}

impl<'a, 'w> Packing<'a, 'w> {
    fn new(sources: Vec<Source<'a>>, watch: Watch<'w>) -> Self {
        let ready = Cursor::new(object::pack_head(sources.len() as u32));
        let sources = sources.into_iter();
        Self { sources, ready, body: None, sum: Sha1::new(), is_done: false, watch, why: None }
    }

    fn fail(&mut self, why: SyncError) -> io::Error {
        let error = io::Error::other(why.to_string());
        self.why = Some(why);
        error
    }

    /// The head of the next object, or the sum of them all.
    fn open_next(&mut self) -> io::Result<()> {
        let Some(source) = self.sources.next() else {
            self.is_done = true;
            self.ready = Cursor::new(self.sum.clone().finalize().to_vec());
            return Ok(());
        };
        let (kind, len, compression, from) = match source {
            Source::Small(object) => {
                let from: Box<dyn Read + 'a> = Box::new(object.body.as_slice());
                (object.kind, object.body.len() as u64, Compression::default(), Checked { from, sum: None })
            }
            Source::Piece(piece) => {
                let len = HEAD as u64 + piece.len;
                let from: Box<dyn Read + 'a> = match piece.open() {
                    Ok(from) => Box::new(from),
                    Err(e) => return Err(self.fail(e.into())),
                };
                let mut sum = Sha1::new();
                sum.update(format!("blob {len}\0"));
                // Sound and pictures do not get smaller.
                let compression = if piece.is_tags() { Compression::default() } else { Compression::none() };
                (Kind::Blob, len, compression, Checked { from, sum: Some((sum, &piece.blob)) })
            }
        };
        self.ready = Cursor::new(object::head(kind, len));
        self.body = Some(ZlibEncoder::new(from, compression));
        Ok(())
    }
}

impl Read for Packing<'_, '_> {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        if out.is_empty() {
            return Ok(0);
        }
        loop {
            let n = self.ready.read(out)?;
            if n > 0 {
                if !self.is_done {
                    self.sum.update(&out[..n]);
                }
                return Ok(n);
            }
            if self.is_done {
                return Ok(0);
            }
            match self.body.as_mut().map(|body| body.read(out)) {
                Some(Ok(0)) => self.body = None,
                Some(Ok(n)) => {
                    self.sum.update(&out[..n]);
                    if !(self.watch)(n as u64) {
                        return Err(self.fail(SyncError::Stopped));
                    }
                    return Ok(n);
                }
                Some(Err(e)) => return Err(self.fail(e.into())),
                None => self.open_next()?,
            }
        }
    }
}

/// Reads a piece and says no at its end when it is not what it was: the user's file has changed, and
/// a server would keep something else under its name.
struct Checked<'a> {
    from: Box<dyn Read + 'a>,
    sum: Option<(Sha1, &'a str)>,
}

impl Read for Checked<'_> {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        let n = self.from.read(out)?;
        if let Some((sum, _)) = &mut self.sum {
            sum.update(&out[..n]);
        }
        if n == 0
            && !out.is_empty()
            && let Some((sum, expected)) = self.sum.take()
            && hex(&sum.finalize()) != expected
        {
            return Err(io::Error::other("the file changed while it was read"));
        }
        Ok(n)
    }
}

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};

    use super::super::tests::Server;
    use super::*;
    use crate::sync::music::pieces::{Recipe, build, sliced};

    fn open(server: &Server) -> GitMusic {
        GitMusic::new(&server.url, "secret")
    }

    /// A FLAC of a title, a cover and a sound, which nobody could play.
    fn song(folder: &Path, name: &str, title: &str, cover: u8, sound: u32) -> PathBuf {
        let block = |kind: u8, body: &[u8]| [&[kind], &(body.len() as u32).to_be_bytes()[1..], body].concat();
        let picture = [vec![0; 28], 20_000u32.to_be_bytes().to_vec(), vec![cover; 20_000]].concat();
        let sound: Vec<u8> = (0..300_000u32).map(|n| (n.wrapping_mul(sound) >> 7) as u8).collect();
        let whole = [b"fLaC".to_vec(), block(4, title.as_bytes()), block(0x86, &picture), sound].concat();
        let path = folder.join(name);
        std::fs::write(&path, whole).unwrap();
        path
    }

    fn put(music: &mut GitMusic, device: &str, pieces: &[Piece]) -> Result<bool> {
        music.put(device, pieces, "songs", &mut |_| true)
    }

    fn fetched(music: &mut GitMusic, recipe: &Recipe) -> Vec<u8> {
        let there = music.there().unwrap();
        let mut out = Vec::new();
        build::<SyncError>(recipe, &mut out, |part, to| {
            let mut whole = Vec::new();
            match part.is_audio() {
                true => music.get(&there[&part.0], &mut whole, &mut |_| true)?,
                false => whole = music.small(&[&there[&part.0]])?.remove(&there[&part.0]).unwrap(),
            }
            to.write_all(&whole[part.1 as usize..][..part.2 as usize])?;
            Ok(())
        })
        .unwrap();
        out
    }

    #[test]
    fn songs_of_two_devices_go_there_and_come_back_to_the_byte() {
        let server = Server::new();
        let folder = server.folder.join("music");
        std::fs::create_dir_all(&folder).unwrap();
        let mut data = server.open();
        let at = data.snapshot().unwrap();
        let vault = Change { path: "vault.json".into(), content: Some(b"{}".to_vec()) };
        data.push(&at, &[vault], "one").unwrap();

        let (mut pc, mut phone) = (open(&server), open(&server));
        assert!(pc.there().unwrap().is_empty());
        assert!(phone.there().unwrap().is_empty());
        let one = song(&folder, "one", "One", 1, 3);
        let two = song(&folder, "two", "Two", 1, 5);
        let (first, pieces) = sliced(&one).unwrap();
        assert!(put(&mut pc, "pc", &pieces).unwrap());
        // The same moment, another device: nobody waits for anybody.
        let (second, pieces) = sliced(&two).unwrap();
        assert!(put(&mut phone, "phone", &pieces).unwrap());
        // New tags of the first: the sound and the cover are there.
        let (third, pieces) = sliced(&song(&folder, "one", "One, with better tags", 1, 3)).unwrap();
        let there = pc.there().unwrap();
        let new: Vec<Piece> = pieces.into_iter().filter(|piece| !there.contains_key(&piece.name)).collect();
        assert!(matches!(new.as_slice(), [piece] if piece.is_tags()));
        assert!(put(&mut pc, "pc", &new).unwrap());

        let mut other = open(&server);
        assert_eq!(fetched(&mut other, &second), std::fs::read(&two).unwrap());
        assert_eq!(fetched(&mut other, &third), std::fs::read(&one).unwrap());
        assert_ne!(fetched(&mut other, &first), std::fs::read(&one).unwrap());
        assert_eq!(pc.there().unwrap(), other.there().unwrap());
        server.git(&["fsck", "--strict", "--full"]);
        assert_eq!(server.git(&["rev-list", "--count", "music/pc"]), "2");
        // The facts and documents know nothing of it.
        assert_eq!(data.snapshot().unwrap().files.len(), 1);
        assert_eq!(server.open().snapshot().unwrap().files.len(), 1);
    }

    #[test]
    fn asking_what_is_there_costs_one_request_while_nothing_is_new() {
        let server = Server::new();
        let mut pc = open(&server);
        pc.there().unwrap();
        put(&mut pc, "pc", &sliced(&song(&server.folder, "one", "One", 1, 3)).unwrap().1).unwrap();
        server.asked();
        for _ in 0..3 {
            assert_eq!(pc.there().unwrap().len(), 3);
        }
        assert_eq!(server.asked(), 3);
    }

    #[test]
    fn two_that_go_by_one_name_do_not_lose_each_others_pieces() {
        let server = Server::new();
        let (mut pc, mut copy) = (open(&server), open(&server));
        let one = sliced(&song(&server.folder, "one", "One", 1, 3)).unwrap().1;
        let two = sliced(&song(&server.folder, "two", "Two", 2, 5)).unwrap().1;
        assert!(put(&mut pc, "pc", &one).unwrap());
        assert!(!put(&mut copy, "pc", &two).unwrap());
        assert_eq!(copy.there().unwrap().len(), 3);
        assert!(put(&mut copy, "pc", &two).unwrap());
        assert_eq!(pc.there().unwrap().len(), 6);
    }

    #[test]
    fn a_file_that_changes_on_the_way_and_a_stop_leave_nothing_there() {
        let server = Server::new();
        let mut pc = open(&server);
        let path = song(&server.folder, "one", "One", 1, 3);
        let pieces = sliced(&path).unwrap().1;
        assert!(matches!(pc.put("pc", &pieces, "songs", &mut |_| false), Err(SyncError::Stopped)));
        let before = std::fs::read(&path).unwrap();
        for changed in [vec![9; before.len()], before[..before.len() - 1].to_vec()] {
            std::fs::write(&path, changed).unwrap();
            assert!(matches!(put(&mut pc, "pc", &pieces), Err(SyncError::Library(_))));
        }
        std::fs::remove_file(&path).unwrap();
        assert!(matches!(put(&mut pc, "pc", &pieces), Err(SyncError::Library(_))));
        assert!(pc.there().unwrap().is_empty());
        std::fs::write(&path, before).unwrap();
        assert!(put(&mut pc, "pc", &pieces).unwrap());
        let there = pc.there().unwrap();
        let sound = pieces.iter().find(|piece| piece.name.starts_with("audio/")).unwrap();
        let mut some = Vec::new();
        let stopped = pc.get(&there[&sound.name], &mut some, &mut |_| false);
        assert!(matches!(stopped, Err(SyncError::Stopped)) && !some.is_empty());
        // The connection that was left in the middle does not disturb the next.
        some.clear();
        pc.get(&there[&sound.name], &mut some, &mut |_| true).unwrap();
        assert_eq!(some.len() as u64, sound.len);
    }

    /// Noise as long as an album through a real server: `NEMORA_SYNC_URL`, a repository for trials, and
    /// `NEMORA_SYNC_TOKEN`. It leaves a branch `music/trial-...` there.
    #[test]
    #[ignore = "needs a server"]
    fn noise_goes_through_a_real_server() {
        let of = |name| std::env::var(name).unwrap_or_default();
        let (url, token) = (of("NEMORA_SYNC_URL"), of("NEMORA_SYNC_TOKEN"));
        let folder = std::env::temp_dir().join(format!("nemora-noise-{}", crate::ids::random()));
        std::fs::create_dir_all(&folder).unwrap();
        let mut noise = vec![0; 1 << 20];
        let mut songs = Vec::new();
        for (n, megabytes) in [(0, 14), (1, 14), (2, 100), (3, 14)] {
            let path = folder.join(n.to_string());
            let mut file = std::fs::File::create(&path).unwrap();
            for _ in 0..megabytes {
                getrandom::fill(&mut noise).unwrap();
                file.write_all(&noise).unwrap();
            }
            songs.push((path.clone(), sliced(&path).unwrap()));
        }
        let device = format!("trial-{}", crate::ids::random());
        let (mut pc, mut phone) = (GitMusic::new(&url, &token), GitMusic::new(&url, &token));
        pc.there().unwrap();
        let speed = |bytes: u64, since: std::time::Instant| {
            let seconds = since.elapsed().as_secs_f64();
            format!("{:.0} MB in {seconds:.1} s, {:.1} MB/s", bytes as f64 / 1e6, bytes as f64 / 1e6 / seconds)
        };
        for some in [&songs[..1], &songs[1..]] {
            let pieces: Vec<Piece> = some.iter().flat_map(|(_, (_, pieces))| pieces.clone()).collect();
            let (since, mut sent, mut last) = (std::time::Instant::now(), 0, None);
            let is_put = pc.put(&device, &pieces, "Noise", &mut |n| {
                sent += n;
                last = Some(std::time::Instant::now());
                true
            });
            assert!(is_put.unwrap());
            println!("put {}, the answer after {:?}", speed(sent, since), last.unwrap().elapsed());
        }
        let since = std::time::Instant::now();
        let there = phone.there().unwrap();
        println!("asked what is there: {} pieces in {:?}", there.len(), since.elapsed());
        for (path, (recipe, _)) in &songs {
            let since = std::time::Instant::now();
            assert!(fetched(&mut phone, recipe) == std::fs::read(path).unwrap());
            println!("got {}", speed(recipe.size, since));
        }
        println!("branch music/{device}");
        std::fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn what_is_not_a_whole_piece_is_refused() {
        let piece = [b"NMC\x01\x01\0\0\0\x05\0\0\0\0\0\0\0".to_vec(), b"sound".to_vec()].concat();
        let unpacked = |pack: &[u8]| {
            let mut out = Vec::new();
            unpack_one(&mut &pack[..], &mut out, &mut |_| true).map(|is_whole| (is_whole, out))
        };
        let packed = |bytes: &[u8]| object::pack(&[&Object::new(Kind::Blob, bytes.to_vec())]).unwrap();
        let good = packed(&piece);
        assert_eq!(unpacked(&good).unwrap(), (true, b"sound".to_vec()));
        assert!(unpacked(&packed(&piece[..20])).is_err());
        assert!(unpacked(&packed(&[piece.clone(), vec![1]].concat())).is_err());
        assert!(unpacked(&packed(b"a readme of somebody else")).is_err());
        // Up to the sum at the end, which the hash of the whole file makes needless.
        for n in 0..good.len() - 24 {
            assert!(unpacked(&good[..n]).is_err(), "{n}");
        }
        let mut difference = good;
        difference[12] = difference[12] & 0x8F | 7 << 4;
        assert!(!unpacked(&difference).unwrap().0);
    }
}
