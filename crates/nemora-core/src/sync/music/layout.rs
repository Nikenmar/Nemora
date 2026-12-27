//! Where in a music file the sound is and where its pictures are. Whatever is neither is its
//! wrapping: tags, padding, tables.
//!
//! Nothing here has to be right for a file to come back whole: the stretches cover all of it, and a
//! wrong guess only means that more is sent after its tags were edited. So a shape that is not known
//! is not an error, and nothing found in a file is believed beyond the file's end.

use std::io::{self, Read, Seek, SeekFrom};

/// A picture smaller than this stays with the tags.
const PICTURE: u64 = 16 << 10;
/// In a file of an unknown shape the tags are taken to be here.
const HEAD: u64 = 64 << 10;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Kind {
    Audio,
    Cover,
    Tags,
}

/// A stretch of a file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Span {
    pub at: u64,
    pub len: u64,
}

impl Span {
    fn end(self) -> u64 {
        self.at + self.len
    }
}

/// The stretches of a file one after another, from its first byte to its last.
pub fn layout(file: &mut (impl Read + Seek)) -> io::Result<Vec<(Kind, Span)>> {
    let size = file.seek(SeekFrom::End(0))?;
    let mut look = Look { file, size, found: Vec::new() };
    look.find()?;
    let mut found = look.found;
    found.sort_by_key(|(_, span)| span.at);
    let mut out = Vec::new();
    let mut at = 0;
    for (kind, span) in found {
        if span.len == 0 || span.at < at || span.end() > size {
            continue;
        }
        if span.at > at {
            out.push((Kind::Tags, Span { at, len: span.at - at }));
        }
        out.push((kind, span));
        at = span.end();
    }
    if at < size {
        out.push((Kind::Tags, Span { at, len: size - at }));
    }
    Ok(out)
}

struct Look<'a, F> {
    file: &'a mut F,
    size: u64,
    found: Vec<(Kind, Span)>,
}

fn be(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0, |n, b| n << 8 | u64::from(*b))
}

fn le(bytes: &[u8]) -> u64 {
    bytes.iter().rev().fold(0, |n, b| n << 8 | u64::from(*b))
}

/// Seven bits to a byte, as ID3 writes a size.
fn syncsafe(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0, |n, b| n << 7 | u64::from(*b & 127))
}

impl<F: Read + Seek> Look<'_, F> {
    /// Up to `len` bytes from there; fewer where the file ends.
    fn read(&mut self, at: u64, len: usize) -> io::Result<Vec<u8>> {
        let len = self.size.saturating_sub(at).min(len as u64);
        let mut bytes = vec![0; len as usize];
        self.file.seek(SeekFrom::Start(at.min(self.size)))?;
        self.file.read_exact(&mut bytes)?;
        Ok(bytes)
    }

    fn audio(&mut self, at: u64, end: u64) {
        self.found.push((Kind::Audio, Span { at, len: end.min(self.size).saturating_sub(at) }));
    }

    fn picture(&mut self, at: u64, len: u64) {
        if len >= PICTURE {
            self.found.push((Kind::Cover, Span { at, len }));
        }
    }

    fn find(&mut self) -> io::Result<()> {
        let mut at = 0;
        while let Some(end) = self.id3(at)? {
            at = end;
        }
        let head = self.read(at, 12)?;
        match head.as_slice() {
            [b'f', b'L', b'a', b'C', ..] => self.flac(at + 4),
            [0xFF, second, ..] if second & 0xE0 == 0xE0 => {
                let end = self.mpeg_end(at)?;
                self.audio(at, end);
                Ok(())
            }
            [b'R', b'I', b'F', b'F', _, _, _, _, b'W', b'A', b'V', b'E'] => self.boxes(12, |head| {
                // A chunk of an odd length is followed by one more byte.
                let len = le(&head[4..8]);
                (head[..4] == *b"data", 8, 8 + len + len % 2)
            }),
            [_, _, _, _, b'f', b't', b'y', b'p', ..] => self.boxes(0, |head| {
                let (start, len) = match be(&head[..4]) {
                    1 => (16, be(&head[8..16])),
                    len => (8, len),
                };
                (head[4..8] == *b"mdat", start, len)
            }),
            // Tags before something that is not known: an MP3 with a gap before its first frame.
            _ if at > 0 => {
                let end = self.mpeg_end(at)?;
                self.audio(at, end);
                Ok(())
            }
            _ => {
                self.audio(HEAD, self.size);
                Ok(())
            }
        }
    }

    /// An ID3v2 tag at this place: its pictures, and where it ends.
    fn id3(&mut self, at: u64) -> io::Result<Option<u64>> {
        let head = self.read(at, 10)?;
        let [b'I', b'D', b'3', version @ 2..=4, _, flags, size @ ..] = head.as_slice() else { return Ok(None) };
        let (version, flags) = (*version, *flags);
        let end = at + 10 + syncsafe(size);
        if end > self.size {
            return Ok(None);
        }
        // Unsynchronised, compressed or with an extended header: its pictures stay with the tags.
        if flags & 0xC0 == 0 {
            self.id3_pictures(at + 10, end, version)?;
        }
        let footer = if version == 4 && flags & 0x10 != 0 { 10 } else { 0 };
        Ok(Some((end + footer).min(self.size)))
    }

    fn id3_pictures(&mut self, mut at: u64, end: u64, version: u8) -> io::Result<()> {
        let head_len = if version == 2 { 6 } else { 10 };
        while at + head_len < end {
            let head = self.read(at, head_len as usize)?;
            if head.len() < head_len as usize || head[0] == 0 {
                break;
            }
            let (is_picture, len, is_plain) = match version {
                2 => (head[..3] == *b"PIC", be(&head[3..6]), true),
                3 => (head[..4] == *b"APIC", be(&head[4..8]), head[9] == 0),
                _ => (head[..4] == *b"APIC", syncsafe(&head[4..8]), head[9] == 0),
            };
            let body = at + head_len;
            if len == 0 || body + len > end {
                break;
            }
            if is_picture && is_plain && len >= PICTURE {
                let start = self.read(body, 1024)?;
                if let Some(words) = before_picture(&start, version) {
                    self.picture(body + words as u64, len - words as u64);
                }
            }
            at = body + len;
        }
        Ok(())
    }

    /// Where the tags after an MPEG or AAC stream begin.
    fn mpeg_end(&mut self, from: u64) -> io::Result<u64> {
        let mut end = self.size;
        if end >= from + 128 && self.read(end - 128, 3)? == b"TAG" {
            end -= 128;
        }
        if end >= from + 32 {
            let foot = self.read(end - 32, 32)?;
            if foot.starts_with(b"APETAGEX") {
                // Its length counts the footer and not the header.
                let has_header = le(&foot[20..24]) & 1 << 31 != 0;
                let len = le(&foot[12..16]) + if has_header { 32 } else { 0 };
                if len <= end - from {
                    end -= len;
                }
            }
        }
        Ok(end)
    }

    fn flac(&mut self, mut at: u64) -> io::Result<()> {
        loop {
            let head = self.read(at, 4)?;
            if head.len() < 4 {
                return Ok(());
            }
            let (kind, len) = (head[0] & 127, be(&head[1..4]));
            if kind == 6 {
                self.flac_picture(at + 4, len)?;
            }
            at += 4 + len;
            if head[0] & 128 != 0 {
                break;
            }
        }
        self.audio(at, self.size);
        Ok(())
    }

    /// Kind, media type, words, four numbers, then the length of the picture and the picture.
    fn flac_picture(&mut self, at: u64, len: u64) -> io::Result<()> {
        let mut inner = 4;
        for _ in 0..2 {
            let words = self.read(at + inner, 4)?;
            inner += 4 + be(&words);
        }
        let size = self.read(at + inner + 16, 4)?;
        let (start, size) = (inner + 20, be(&size));
        if start + size <= len {
            self.picture(at + start, size);
        }
        Ok(())
    }

    /// A row of boxes, each with its length in its head: `read` tells of a head whether it holds the
    /// sound, how long the head is and how long all of it.
    fn boxes(&mut self, mut at: u64, read: impl Fn(&[u8; 16]) -> (bool, u64, u64)) -> io::Result<()> {
        while at + 8 <= self.size {
            let mut head = [0; 16];
            let bytes = self.read(at, 16)?;
            head[..bytes.len()].copy_from_slice(&bytes);
            let (is_sound, start, len) = read(&head);
            // 0: to the end of the file.
            let end = if len == 0 { self.size } else { at.saturating_add(len) };
            if is_sound {
                self.audio(at + start, end);
            }
            if end < at + 8 {
                break;
            }
            at = end;
        }
        Ok(())
    }
}

/// How many bytes of a picture's frame come before the picture: the encoding, the media type, what it
/// shows and a description.
fn before_picture(frame: &[u8], version: u8) -> Option<usize> {
    let wide = matches!(frame.first()?, 1 | 2);
    let words = match version {
        2 => 5,
        _ => 1 + frame.get(1..)?.iter().position(|b| *b == 0)? + 2,
    };
    let description = frame.get(words..)?;
    let len = match wide {
        true => description.as_chunks::<2>().0.iter().position(|c| *c == [0, 0])? * 2 + 2,
        false => description.iter().position(|b| *b == 0)? + 1,
    };
    Some(words + len)
}

#[cfg(test)]
mod tests {
    use std::io::Cursor;

    use super::*;

    fn of(bytes: Vec<u8>) -> Vec<(Kind, u64, u64)> {
        let size = bytes.len() as u64;
        let found = layout(&mut Cursor::new(bytes)).unwrap();
        // Whatever it is, it is all of the file.
        let mut at = 0;
        for (_, span) in &found {
            assert_eq!(span.at, at);
            assert!(span.len > 0);
            at = span.end();
        }
        assert_eq!(at, size);
        found.into_iter().map(|(kind, span)| (kind, span.at, span.len)).collect()
    }

    fn safe(n: usize) -> [u8; 4] {
        [21, 14, 7, 0].map(|shift| (n >> shift & 127) as u8)
    }

    fn id3(version: u8, frames: &[u8]) -> Vec<u8> {
        let mut out = vec![b'I', b'D', b'3', version, 0, 0];
        out.extend(safe(frames.len()));
        out.extend(frames);
        out
    }

    fn frame(version: u8, name: &str, body: &[u8]) -> Vec<u8> {
        let mut out = name.as_bytes().to_vec();
        match version {
            2 => out.extend(&(body.len() as u32).to_be_bytes()[1..]),
            3 => out.extend((body.len() as u32).to_be_bytes()),
            _ => out.extend(safe(body.len())),
        }
        out.extend(vec![0; if version == 2 { 0 } else { 2 }]);
        out.extend(body);
        out
    }

    fn picture() -> Vec<u8> {
        (0..20_000u32).map(|n| (n * 31 % 253) as u8 | 1).collect()
    }

    #[test]
    fn an_mp3_is_tags_a_picture_sound_and_tags() {
        for (version, name, words) in [
            (2, "PIC", b"\0JPG\x03cover\0".to_vec()),
            (3, "APIC", b"\x01image/jpeg\0\x03\xFF\xFEa\0\0\0".to_vec()),
            (4, "APIC", b"\x03image/png\0\x03cover\0".to_vec()),
        ] {
            let title = if version == 2 { "TT2" } else { "TIT2" };
            let mut frames = frame(version, title, b"\x03A song");
            let before = 10 + frames.len() + if version == 2 { 6 } else { 10 } + words.len();
            frames.extend(frame(version, name, &[words, picture()].concat()));
            frames.extend([0; 300]);
            let tag = id3(version, &frames);
            let mut file = tag.clone();
            file.extend([0xFF, 0xFB]);
            file.extend([7; 5000]);
            let sound = (Kind::Audio, tag.len() as u64, 5002);
            let cover = (Kind::Cover, before as u64, 20_000);
            let head = (Kind::Tags, 0, before as u64);
            let padding = (Kind::Tags, before as u64 + 20_000, 300);
            assert_eq!(of(file.clone()), [head, cover, padding, sound], "ID3v2.{version}");

            let mut ape = b"APETAGEX".to_vec();
            ape.extend(2000u32.to_le_bytes());
            ape.extend(72u32.to_le_bytes());
            ape.extend(1u32.to_le_bytes());
            ape.extend((1u32 << 31).to_le_bytes());
            ape.extend([0; 8]);
            file.extend([1; 72]);
            file.extend(ape);
            file.extend(b"TAG");
            file.extend([32; 125]);
            assert_eq!(of(file), [head, cover, padding, sound, (Kind::Tags, tag.len() as u64 + 5002, 72 + 32 + 128)]);
        }
    }

    #[test]
    fn a_flac_is_blocks_a_picture_and_sound() {
        let mut block = 3u32.to_be_bytes().to_vec();
        block.extend(10u32.to_be_bytes());
        block.extend(b"image/jpeg");
        block.extend(5u32.to_be_bytes());
        block.extend(b"cover");
        block.extend([0; 16]);
        block.extend(20_000u32.to_be_bytes());
        let before = block.len() as u64;
        block.extend(picture());
        let mut file = b"fLaC\0\0\0\x22".to_vec();
        file.extend([1; 34]);
        file.push(0x86);
        file.extend(&(block.len() as u32).to_be_bytes()[1..]);
        let at = file.len() as u64 + before;
        file.extend(block);
        let sound = file.len() as u64;
        file.extend([9; 9000]);
        assert_eq!(of(file), [(Kind::Tags, 0, at), (Kind::Cover, at, 20_000), (Kind::Audio, sound, 9000)]);
    }

    #[test]
    fn the_sound_of_a_wav_and_of_an_m4a_is_one_box() {
        let mut wav = b"RIFF\0\0\0\0WAVEfmt \x10\0\0\0".to_vec();
        wav.extend([1; 16]);
        wav.extend(b"data\x89\x13\0\0");
        wav.extend([5; 5001]);
        wav.extend(b"\0id3 \x03\0\0\0abc");
        assert_eq!(of(wav), [(Kind::Tags, 0, 44), (Kind::Audio, 44, 5002), (Kind::Tags, 5046, 11)]);

        let mut m4a = b"\0\0\0\x10ftypM4A \0\0\0\0\0\0\0\x0cmoovabcd\0\0\x13\x90mdat".to_vec();
        m4a.extend([5; 5000]);
        m4a.extend(b"\0\0\0\x08free");
        assert_eq!(of(m4a), [(Kind::Tags, 0, 36), (Kind::Audio, 36, 5000), (Kind::Tags, 5036, 8)]);
        // The sound to the end of the file, and a length in eight bytes.
        let mut open = b"\0\0\0\x08ftyp\0\0\0\0mdat".to_vec();
        open.extend([5; 100]);
        assert_eq!(of(open), [(Kind::Tags, 0, 16), (Kind::Audio, 16, 100)]);
        let mut long = b"\0\0\0\x08ftyp\0\0\0\x01mdat\0\0\0\0\0\0\0\x74".to_vec();
        long.extend([5; 100]);
        assert_eq!(of(long), [(Kind::Tags, 0, 24), (Kind::Audio, 24, 100)]);
    }

    #[test]
    fn what_is_not_known_is_still_all_there() {
        assert_eq!(of(vec![]), []);
        assert_eq!(of(b"OggS".to_vec()), [(Kind::Tags, 0, 4)]);
        assert_eq!(
            of([b"OggS".to_vec(), vec![3; 100_000]].concat()),
            [(Kind::Tags, 0, 65_536), (Kind::Audio, 65_536, 34_468),]
        );
    }

    #[test]
    fn a_damaged_file_is_still_all_there() {
        let mut frames = frame(3, "APIC", &[b"\0image/jpeg\0\x03\0".to_vec(), picture()].concat());
        frames.extend(frame(3, "TIT2", b"\0A song"));
        let mp3 = [id3(3, &frames), vec![0xFF, 0xFB], vec![7; 500]].concat();
        let flac = [b"fLaC\x86\0\x4e\x40".to_vec(), vec![0; 20_100]].concat();
        let m4a = [b"\0\0\0\x08ftyp\0\0\x01\0mdat".to_vec(), vec![5; 300]].concat();
        for file in [mp3, flac, m4a] {
            for cut in (0..file.len()).step_by(7) {
                of(file[..cut].to_vec());
            }
            for n in 0..200.min(file.len()) {
                let mut changed = file.clone();
                changed[n] ^= 0xFF;
                of(changed);
            }
        }
    }
}
