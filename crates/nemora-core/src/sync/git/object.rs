//! Git's own objects and packs: as much of them as it takes to put a commit on top of another and to
//! read what others put there. Formats: gitformat-pack, gitdatamodel.

use std::collections::{BTreeMap, HashMap};
use std::io::{Read, Write};

use flate2::Compression;
use flate2::bufread::ZlibDecoder;
use flate2::write::ZlibEncoder;
use sha1::{Digest, Sha1};

/// The mode of a plain file, and of a folder.
pub const FILE: &str = "100644";
pub const FOLDER: &str = "40000";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Commit = 1,
    Tree = 2,
    Blob = 3,
}

impl Kind {
    fn name(self) -> &'static str {
        match self {
            Kind::Commit => "commit",
            Kind::Tree => "tree",
            Kind::Blob => "blob",
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Object {
    pub kind: Kind,
    pub id: String,
    pub body: Vec<u8>,
}

impl Object {
    pub fn new(kind: Kind, body: Vec<u8>) -> Self {
        let mut hash = Sha1::new();
        hash.update(format!("{} {}\0", kind.name(), body.len()));
        hash.update(&body);
        Self { kind, id: hex(&hash.finalize()), body }
    }
}

pub fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// The 20 bytes of an id.
fn raw(id: &str) -> impl Iterator<Item = u8> {
    (0..id.len() / 2).map(|i| u8::from_str_radix(&id[i * 2..i * 2 + 2], 16).unwrap_or(0))
}

/// What stands at a path: its mode as git writes it, and the id of its content.
#[derive(Debug, Clone, PartialEq)]
pub struct Entry {
    pub mode: String,
    pub id: String,
}

/// The entries of one folder.
pub fn read_tree(body: &[u8]) -> Result<Vec<(String, Entry)>, String> {
    let mut entries = Vec::new();
    let mut rest = body;
    while !rest.is_empty() {
        let (head, after) =
            split_at_byte(rest, 0).filter(|(_, after)| after.len() >= 20).ok_or("a folder is cut off")?;
        let head = std::str::from_utf8(head).map_err(|_| "a file's name is not UTF-8")?;
        let (mode, name) = head.split_once(' ').ok_or("a folder's entry has no mode")?;
        entries.push((name.to_owned(), Entry { mode: mode.to_owned(), id: hex(&after[..20]) }));
        rest = &after[20..];
    }
    Ok(entries)
}

fn split_at_byte(bytes: &[u8], byte: u8) -> Option<(&[u8], &[u8])> {
    let at = bytes.iter().position(|b| *b == byte)?;
    Some((&bytes[..at], &bytes[at + 1..]))
}

/// The folders these files make, the outermost last.
pub fn trees_of(files: &BTreeMap<String, Entry>) -> Vec<Object> {
    let mut made = Vec::new();
    folder(files.iter().map(|(path, entry)| (path.as_str(), entry)).collect(), &mut made);
    made
}

fn folder(files: Vec<(&str, &Entry)>, made: &mut Vec<Object>) -> String {
    let mut entries: Vec<(&str, Entry)> = Vec::new();
    let mut folders: BTreeMap<&str, Vec<(&str, &Entry)>> = BTreeMap::new();
    for (path, entry) in files {
        match path.split_once('/') {
            Some((name, inner)) => folders.entry(name).or_default().push((inner, entry)),
            None => entries.push((path, entry.clone())),
        }
    }
    for (name, inner) in folders {
        entries.push((name, Entry { mode: FOLDER.into(), id: folder(inner, made) }));
    }
    // Git sorts a folder as if its name ended with a slash.
    entries.sort_by_key(|(name, entry)| format!("{name}{}", if entry.mode == FOLDER { "/" } else { "" }));
    let mut body = Vec::new();
    for (name, entry) in entries {
        body.extend_from_slice(format!("{} {name}\0", entry.mode).as_bytes());
        body.extend(raw(&entry.id));
    }
    let tree = Object::new(Kind::Tree, body);
    let id = tree.id.clone();
    made.push(tree);
    id
}

pub fn commit(tree: &str, parent: Option<&str>, message: &str, at_ms: i64) -> Object {
    let parent = parent.map(|p| format!("parent {p}\n")).unwrap_or_default();
    // An address nobody has, so that the commits are counted as nobody's work.
    let who = format!("Nemora <sync@nemora.invalid> {} +0000", at_ms.max(0) / 1000);
    let text = format!("tree {tree}\n{parent}author {who}\ncommitter {who}\n\n{message}\n");
    Object::new(Kind::Commit, text.into_bytes())
}

/// The tree a commit stands for.
pub fn tree_of(commit: &[u8]) -> Option<String> {
    let line = commit.split(|b| *b == b'\n').next()?;
    let id = std::str::from_utf8(line).ok()?.strip_prefix("tree ")?;
    Some(id.to_owned())
}

/// When a commit was made, in ms.
pub fn time_of(commit: &[u8]) -> Option<i64> {
    let line = commit.split(|b| *b == b'\n').find(|line| line.starts_with(b"committer "))?;
    let seconds: i64 = std::str::from_utf8(line).ok()?.rsplit(' ').nth(1)?.parse().ok()?;
    Some(seconds * 1000)
}

/// How a pack of so many objects begins.
pub fn pack_head(count: u32) -> Vec<u8> {
    let mut out = b"PACK".to_vec();
    out.extend(2u32.to_be_bytes());
    out.extend(count.to_be_bytes());
    out
}

/// What stands in a pack before the compressed body of an object: four bits of the size beside the
/// kind, then seven to a byte.
pub fn head(kind: Kind, mut size: u64) -> Vec<u8> {
    let mut out = Vec::new();
    let mut byte = ((kind as u8) << 4) | (size & 15) as u8;
    size >>= 4;
    while size > 0 {
        out.push(byte | 128);
        byte = (size & 127) as u8;
        size >>= 7;
    }
    out.push(byte);
    out
}

/// Objects as one stream, each whole.
pub fn pack(objects: &[&Object]) -> std::io::Result<Vec<u8>> {
    let mut out = pack_head(objects.len() as u32);
    for object in objects {
        out.extend(head(object.kind, object.body.len() as u64));
        let mut zlib = ZlibEncoder::new(out, Compression::default());
        zlib.write_all(&object.body)?;
        out = zlib.finish()?;
    }
    let sum = Sha1::digest(&out);
    out.extend(sum);
    Ok(out)
}

/// The objects of a pack by their ids. Similar ones come as a difference from another of the same pack
/// (`REF_DELTA`); a difference named by its place (`OFS_DELTA`) is sent only to those who ask for it.
/// A few bytes can stand for gigabytes: no more than `most` come out of it all.
pub fn unpack(pack: &[u8], most: u64) -> Result<HashMap<String, Object>, String> {
    let mut left = most;
    let mut room = |size: u64| -> Result<(), String> {
        left = left.checked_sub(size).ok_or("the pack holds too much")?;
        Ok(())
    };
    let head = pack.get(..12).filter(|h| h.starts_with(b"PACK\0\0\0\x02")).ok_or("it is not a pack")?;
    let count = u32::from_be_bytes([head[8], head[9], head[10], head[11]]);
    let end = pack.len().checked_sub(20).filter(|end| *end >= 12).ok_or("the pack is cut off")?;
    if Sha1::digest(&pack[..end])[..] != pack[end..] {
        return Err("the pack came damaged".into());
    }
    let mut rest = &pack[12..end];
    let mut found = HashMap::new();
    let mut deltas: Vec<(String, Vec<u8>)> = Vec::new();
    for _ in 0..count {
        let mut byte = next(&mut rest)?;
        let kind = (byte >> 4) & 7;
        let mut size = u64::from(byte & 15);
        let mut shift = 4;
        while byte & 128 != 0 {
            byte = next(&mut rest)?;
            size |= u64::from(byte & 127).checked_shl(shift).ok_or("an object's size is too long")?;
            shift += 7;
        }
        let base = match kind {
            7 => {
                let (id, after) = rest.split_at_checked(20).ok_or("the pack is cut off")?;
                rest = after;
                Some(hex(id))
            }
            _ => None,
        };
        room(size)?;
        let mut zlib = ZlibDecoder::new(rest);
        let mut body = Vec::new();
        zlib.by_ref().take(size + 1).read_to_end(&mut body).map_err(|e| e.to_string())?;
        if body.len() as u64 != size {
            return Err("an object is not as long as it says".into());
        }
        let used = zlib.total_in() as usize;
        rest = &rest[used..];
        let kind = match (kind, base) {
            (1, _) => Kind::Commit,
            (2, _) => Kind::Tree,
            (3, _) => Kind::Blob,
            (7, Some(base)) => {
                deltas.push((base, body));
                continue;
            }
            // A tag, which nothing here asks for.
            (4, _) => continue,
            (other, _) => return Err(format!("an object of kind {other}")),
        };
        let object = Object::new(kind, body);
        found.insert(object.id.clone(), object);
    }
    // A difference may stand before what it differs from, or lead to another difference.
    while !deltas.is_empty() {
        let before = deltas.len();
        let mut later = Vec::new();
        for (base, delta) in deltas {
            match found.get(&base) {
                Some(base) => {
                    let object = Object::new(base.kind, patched(&base.body, &delta, &mut room)?);
                    found.insert(object.id.clone(), object);
                }
                None => later.push((base, delta)),
            }
        }
        if later.len() == before {
            return Err("the pack lacks what an object differs from".into());
        }
        deltas = later;
    }
    Ok(found)
}

fn next(rest: &mut &[u8]) -> Result<u8, String> {
    let (first, after) = rest.split_first().ok_or("the pack is cut off")?;
    *rest = after;
    Ok(*first)
}

/// `base` with a difference applied: a row of "copy from there" and "put these bytes".
fn patched(base: &[u8], mut delta: &[u8], room: &mut dyn FnMut(u64) -> Result<(), String>) -> Result<Vec<u8>, String> {
    let mut size = || -> Result<usize, String> {
        let (mut size, mut shift) = (0u64, 0);
        loop {
            let byte = next(&mut delta)?;
            size |= u64::from(byte & 127).checked_shl(shift).ok_or("a size is too long")?;
            shift += 7;
            if byte & 128 == 0 {
                return usize::try_from(size).map_err(|e| e.to_string());
            }
        }
    };
    let (from, to) = (size()?, size()?);
    if from != base.len() {
        return Err("a difference from something else".into());
    }
    room(to as u64)?;
    let mut out = Vec::new();
    while !delta.is_empty() && out.len() <= to {
        let op = next(&mut delta)?;
        if op & 128 == 0 {
            // 0 is kept for the future and no server writes it.
            let bytes = delta.get(..usize::from(op)).filter(|b| !b.is_empty()).ok_or("a difference is cut off")?;
            out.extend_from_slice(bytes);
            delta = &delta[bytes.len()..];
            continue;
        }
        let mut number = |bits: std::ops::Range<u32>| -> Result<usize, String> {
            let mut n = 0;
            for (i, bit) in bits.enumerate() {
                if op & (1 << bit) != 0 {
                    n |= usize::from(next(&mut delta)?) << (8 * i);
                }
            }
            Ok(n)
        };
        let at = number(0..4)?;
        let len = match number(4..7)? {
            0 => 0x10000,
            n => n,
        };
        let bytes =
            at.checked_add(len).and_then(|end| base.get(at..end)).ok_or("a difference reaches past its base")?;
        out.extend_from_slice(bytes);
    }
    if out.len() != to {
        return Err("a difference gives another length than it says".into());
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_are_gits_own() {
        assert_eq!(Object::new(Kind::Blob, vec![]).id, "e69de29bb2d1d6434b8b29ae775ad8c2e48c5391");
        assert_eq!(Object::new(Kind::Blob, b"hello\n".to_vec()).id, "ce013625030ba8dba906f756967f9e9ca394464a");
        assert_eq!(Object::new(Kind::Tree, vec![]).id, "4b825dc642cb6eb9a060e54bf8d69288fbee4904");
    }

    #[test]
    fn a_pack_gives_back_what_was_put_in() {
        let small = Object::new(Kind::Blob, b"x".to_vec());
        let large = Object::new(Kind::Blob, (0..300_000u32).map(|n| (n * 7 % 251) as u8).collect());
        let empty = Object::new(Kind::Blob, vec![]);
        let made = pack(&[&small, &large, &empty]).unwrap();
        let back = unpack(&made, 1 << 20).unwrap();
        assert_eq!(back.len(), 3);
        for object in [small, large, empty] {
            assert_eq!(back[&object.id], object);
        }
    }

    #[test]
    fn a_pack_that_would_fill_the_memory_is_refused() {
        let made = pack(&[&Object::new(Kind::Blob, vec![0; 1 << 20])]).unwrap();
        assert!(made.len() < 2000);
        assert!(unpack(&made, 1 << 20).is_ok());
        assert!(unpack(&made, (1 << 20) - 1).is_err());
        // Copies of one byte, a hundred times what they are made of.
        let delta = [&[1, 0x90, 78][..], &[0x90, 1].repeat(10_000)].concat();
        assert!(patched(b"x", &delta, &mut |size| if size > 5000 { Err("much".into()) } else { Ok(()) }).is_err());
    }

    #[test]
    fn a_damaged_pack_is_refused_wherever_it_is_cut_or_changed() {
        let made = pack(&[&Object::new(Kind::Blob, b"some words, some words, some words".to_vec())]).unwrap();
        for n in 0..made.len() {
            assert!(unpack(&made[..n], 1 << 20).is_err(), "cut at {n}");
            let mut changed = made.clone();
            changed[n] ^= 1;
            assert!(unpack(&changed, 1 << 20).is_err(), "changed at {n}");
        }
    }

    #[test]
    fn a_difference_is_applied_and_a_wrong_one_refused() {
        // 11 bytes of base, 9 of result: copy 6 from 0, put "you".
        let delta = [11, 9, 0x90, 6, 3, b'y', b'o', b'u'];
        assert_eq!(patched(b"hello world", &delta, &mut |_| Ok(())).unwrap(), b"hello you");
        assert!(patched(b"hello", &delta, &mut |_| Ok(())).is_err());
        assert!(patched(b"hello world", &delta[..6], &mut |_| Ok(())).is_err());
        assert!(patched(b"hello world", &[11, 9, 0x91, 9, 6], &mut |_| Ok(())).is_err());
    }

    #[test]
    fn folders_are_sorted_as_git_sorts_them() {
        let entry = |n: u8| Entry { mode: FILE.into(), id: format!("{n:02x}").repeat(20) };
        let files = BTreeMap::from([
            ("a/x".to_owned(), entry(1)),
            ("a.txt".to_owned(), entry(2)),
            ("a0".to_owned(), entry(3)),
            ("b/c/d".to_owned(), entry(4)),
        ]);
        let trees = trees_of(&files);
        let names: Vec<String> = read_tree(&trees.last().unwrap().body).unwrap().into_iter().map(|e| e.0).collect();
        assert_eq!(names, ["a.txt", "a", "a0", "b"]);
        assert_eq!(trees.len(), 4);
    }
}
