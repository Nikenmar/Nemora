//! Whether a file that goes through the storage is music and nothing else.
//!
//! Whoever can write to the user's repository can put anything there, so nothing in it is believed: a
//! file gets its name only when it is called like music, begins like music, holds sound from its first
//! packet to its last, and has next to nothing beside its sound, its pictures and its tags. Such a file
//! is never a program to any system, whatever is hidden in it: neither its name nor its first bytes
//! would start one. Real pictures and sound can still be of somebody else's choice.

use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::Path;

use symphonia::core::errors::Error as SymphoniaError;
use symphonia::core::formats::probe::Hint;
use symphonia::core::formats::{FormatOptions, TrackType};
use symphonia::core::io::MediaSourceStream;
use symphonia::core::meta::MetadataOptions;

use super::layout::{Kind, layout};
use super::pieces::Recipe;
use crate::scan::is_supported;

/// Tags, padding and tables beside sound and pictures: so much, and so much more by the file's size.
/// All 1799 songs of a real library stay below it.
const BESIDE: u64 = 1 << 20;
const BESIDE_PART: u64 = 16;
/// An hour of studio sound is about 2 GB, and WAV ends at 4.
const LONGEST: u64 = 8 << 30;
/// What is held in memory of a song: everything but its sound.
const MOST_HELD: u64 = 256 << 20;
const MOST_PARTS: usize = 10_000;
const DEEPEST: usize = 32;
const LONGEST_PATH: usize = 4096;

/// What is wrong with a song's file as another device tells of it; `None`: it can be asked for.
pub(crate) fn flaw(path: &str, recipe: &Recipe) -> Option<&'static str> {
    if !is_supported(Path::new(path)) {
        return Some("it is not called like music");
    }
    if path.len() > LONGEST_PATH || path.split('/').count() > DEEPEST {
        return Some("its path is too long");
    }
    if recipe.size > LONGEST || recipe.parts.len() > MOST_PARTS {
        return Some("it is too large");
    }
    let sum = |only_held: bool| {
        let parts = recipe.parts.iter().filter(|part| !only_held || !part.is_audio());
        parts.fold(0u64, |sum, part| sum.saturating_add(part.2))
    };
    if sum(false) != recipe.size || sum(true) > MOST_HELD {
        return Some("its pieces do not fit it");
    }
    let is_piece = |name: &str| super::piece_at(&super::path_of(name)).as_deref() == Some(name);
    if !recipe.parts.iter().all(|part| is_piece(&part.0) && part.1.checked_add(part.2).is_some()) {
        return Some("its pieces have no proper names");
    }
    None
}

/// Reads a file through and says why it is not music. `path` is what it is called in its folder.
pub(super) fn check(file: &Path, path: &str) -> Result<(), String> {
    if !is_supported(Path::new(path)) {
        return Err("it is not called like music".into());
    }
    // Files made to break a reader end this one song and not the whole sync.
    catch_unwind(AssertUnwindSafe(|| look(file, path))).unwrap_or_else(|_| Err("it cannot be read".into()))
}

fn look(file: &Path, path: &str) -> Result<(), String> {
    let mut source = File::open(file).map_err(|e| e.to_string())?;
    let size = source.metadata().map_err(|e| e.to_string())?.len();
    let begins = beginning(&mut source).map_err(|e| e.to_string())?;
    let stretches = layout(&mut source).map_err(|e| e.to_string())?;
    let mut pictures = 0;
    for (_, span) in stretches.iter().filter(|(kind, _)| *kind == Kind::Cover) {
        let mut head = [0; 12];
        source.seek(SeekFrom::Start(span.at)).and_then(|_| source.read_exact(&mut head)).map_err(|e| e.to_string())?;
        if is_picture(&head) {
            pictures += span.len;
        }
    }
    source.rewind().map_err(|e| e.to_string())?;

    let mut hint = Hint::new();
    if let Some(extension) = Path::new(path).extension().and_then(|e| e.to_str()) {
        hint.with_extension(extension);
    }
    let stream = MediaSourceStream::new(Box::new(source), Default::default());
    let mut reader = symphonia::default::get_probe()
        .probe(&hint, stream, FormatOptions::default(), MetadataOptions::default())
        .map_err(|e| e.to_string())?;
    let is_as_it_begins = match reader.format_info().short_name {
        "flac" => begins == Begins::Flac,
        "ogg" => begins == Begins::Ogg,
        "wave" => begins == Begins::Wave,
        "isomp4" => begins == Begins::Mp4,
        "mp1" | "mp2" | "mp3" | "aac" => begins == Begins::Frames,
        _ => false,
    };
    if !is_as_it_begins {
        return Err("it does not begin like music".into());
    }
    let track = reader.default_track(TrackType::Audio).ok_or("it has no sound")?.id;
    let mut sound = 0;
    loop {
        match reader.next_packet() {
            Ok(Some(packet)) if packet.track_id == track => sound += packet.data.len() as u64,
            Ok(Some(_)) => {}
            // A damaged end is the user's own; what is after it counts as beside the sound.
            Ok(None) | Err(SymphoniaError::IoError(_) | SymphoniaError::DecodeError(_)) => break,
            Err(SymphoniaError::ResetRequired) => break,
            Err(e) => return Err(e.to_string()),
        }
    }
    if sound == 0 {
        return Err("it has no sound".into());
    }
    let beside = size.saturating_sub(sound).saturating_sub(pictures);
    if beside > BESIDE + size / BESIDE_PART {
        return Err(format!("{beside} bytes in it are neither sound nor pictures"));
    }
    Ok(())
}

#[derive(Debug, PartialEq, Clone, Copy)]
enum Begins {
    Flac,
    Ogg,
    Wave,
    Mp4,
    /// Frames of MPEG sound or AAC.
    Frames,
    Other,
}

/// How a file begins, after its ID3 tags and empty bytes.
fn beginning(file: &mut File) -> io::Result<Begins> {
    /// Some old encoders leave a gap before the first frame.
    const GAP: usize = 64 << 10;
    let mut at = 0;
    for _ in 0..8 {
        let mut bytes = Vec::new();
        file.seek(SeekFrom::Start(at))?;
        Read::by_ref(file).take(GAP as u64).read_to_end(&mut bytes)?;
        if at > 0 || !bytes.starts_with(b"ID3") {
            let gap = bytes.iter().position(|b| *b != 0).unwrap_or(bytes.len());
            let rest = &bytes[gap..];
            if !rest.starts_with(b"ID3") {
                return Ok(match rest {
                    // The first box of an MP4 has its length before its name.
                    _ if bytes.get(4..8) == Some(b"ftyp") => Begins::Mp4,
                    [b'f', b'L', b'a', b'C', ..] => Begins::Flac,
                    [b'O', b'g', b'g', b'S', ..] => Begins::Ogg,
                    [b'R', b'I', b'F', b'F', _, _, _, _, b'W', b'A', b'V', b'E', ..] => Begins::Wave,
                    [0xFF, second, ..] if second & 0xE0 == 0xE0 => Begins::Frames,
                    _ => Begins::Other,
                });
            }
            at += gap as u64;
            bytes.drain(..gap);
        }
        let Some(size) = bytes.get(6..10) else { return Ok(Begins::Other) };
        at += 10 + size.iter().fold(0, |n, b| n << 7 | u64::from(*b & 127));
        // A footer of ID3v2.4.
        if bytes[5] & 0x10 != 0 {
            at += 10;
        }
    }
    Ok(Begins::Other)
}

fn is_picture(head: &[u8; 12]) -> bool {
    head.starts_with(&[0xFF, 0xD8, 0xFF])
        || head.starts_with(b"\x89PNG\r\n\x1a\n")
        || head.starts_with(b"GIF8")
        || head.starts_with(b"BM")
        || head.starts_with(b"RIFF") && head[8..] == *b"WEBP"
}
