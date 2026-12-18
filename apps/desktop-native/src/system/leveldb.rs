//! A LevelDB database read as it lies on disk, for the web build's WebView2 storage
//! ([`super::webview`]): Chromium keeps a site's `localStorage` in one. It is read whole and never
//! written: the tables the MANIFEST lists as live, then the logs not yet compacted into them, each
//! key at its newest sequence number. Only what Chromium writes is understood: blocks stored plain
//! or compressed with Snappy.
//!
//! The formats are LevelDB's own descriptions (`doc/log_format.md`, `doc/table_format.md`,
//! `db/version_edit.cc`, `db/write_batch.cc`) and Snappy's `format_description.txt`.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;

/// Logs and the MANIFEST are cut into blocks of this size; a record header never straddles one.
const BLOCK: usize = 32 * 1024;
/// A log record's header: checksum, length, type.
const HEADER: usize = 7;
const FOOTER: usize = 48;
const TABLE_MAGIC: u64 = 0xdb47_7524_8b80_fb57;
/// A block's trailer after its contents: compression type, checksum.
const TRAILER: usize = 5;

/// A table's or a block's keys and values, in their order.
type Entries = Vec<(Vec<u8>, Vec<u8>)>;

/// The database's keys and their newest values; a deleted key is left out.
pub fn read(folder: &Path) -> Result<BTreeMap<Vec<u8>, Vec<u8>>, String> {
    let live = live_files(folder)?;
    let mut newest: BTreeMap<Vec<u8>, (u64, Option<Vec<u8>>)> = BTreeMap::new();
    let mut keep = |key: &[u8], sequence: u64, value: Option<&[u8]>| {
        if newest.get(key).is_none_or(|(known, _)| sequence > *known) {
            newest.insert(key.to_vec(), (sequence, value.map(<[u8]>::to_vec)));
        }
    };
    for name in &live.tables {
        let bytes = fs::read(folder.join(name)).map_err(|error| format!("read {name}: {error}"))?;
        for (internal, value) in table_entries(&bytes).map_err(|error| format!("{name}: {error}"))? {
            let (key, sequence, kind) = split_internal(&internal).map_err(|error| format!("{name}: {error}"))?;
            keep(key, sequence, (kind == 1).then_some(&value[..]));
        }
    }
    for name in &live.logs {
        let bytes = fs::read(folder.join(name)).map_err(|error| format!("read {name}: {error}"))?;
        for record in log_records(&bytes) {
            batch_entries(&record, &mut keep).map_err(|error| format!("{name}: {error}"))?;
        }
    }
    Ok(newest.into_iter().filter_map(|(key, (_, value))| Some((key, value?))).collect())
}

/// The files that hold the database now: what the MANIFEST that `CURRENT` names has added and not
/// removed, and the logs from the one it last recorded on, as LevelDB's own recovery takes them.
#[derive(Debug, PartialEq)]
struct Live {
    tables: Vec<String>,
    logs: Vec<String>,
}

fn live_files(folder: &Path) -> Result<Live, String> {
    let current = fs::read_to_string(folder.join("CURRENT")).map_err(|error| format!("read CURRENT: {error}"))?;
    let manifest_name = current.trim_end();
    let manifest = fs::read(folder.join(manifest_name)).map_err(|error| format!("read {manifest_name}: {error}"))?;
    let mut tables = BTreeSet::new();
    let (mut log_number, mut previous_log) = (0, 0);
    for record in log_records(&manifest) {
        version_edit(&record, &mut tables, &mut log_number, &mut previous_log)
            .map_err(|error| format!("{manifest_name}: {error}"))?;
    }
    let mut logs = Vec::new();
    let mut table_names = BTreeMap::new();
    for entry in fs::read_dir(folder).map_err(|error| format!("list {}: {error}", folder.display()))? {
        let name = entry.map_err(|error| error.to_string())?.file_name().to_string_lossy().into_owned();
        let Some((stem, extension)) = name.split_once('.') else { continue };
        let Ok(number) = stem.parse::<u64>() else { continue };
        match extension {
            "log" if number >= log_number || (previous_log != 0 && number == previous_log) => logs.push((number, name)),
            // Older LevelDB named tables `.sst`; a file is under one name or the other.
            "ldb" | "sst" if tables.contains(&number) => {
                table_names.insert(number, name);
            }
            _ => {}
        }
    }
    if let Some(missing) = tables.iter().find(|number| !table_names.contains_key(number)) {
        return Err(format!("the table {missing:06} the MANIFEST lists is not there"));
    }
    logs.sort();
    Ok(Live { tables: table_names.into_values().collect(), logs: logs.into_iter().map(|(_, name)| name).collect() })
}

/// One MANIFEST record: a change to the set of live tables.
fn version_edit(record: &[u8], tables: &mut BTreeSet<u64>, log: &mut u64, previous: &mut u64) -> Result<(), String> {
    let mut at = Reader::new(record);
    while !at.is_done() {
        match at.varint()? {
            // The comparator's name.
            1 => {
                at.slice()?;
            }
            2 => *log = at.varint()?,
            // The next file number, the last sequence number.
            3 | 4 => {
                at.varint()?;
            }
            // A compaction pointer: the level, a key.
            5 => {
                at.varint()?;
                at.slice()?;
            }
            // A table removed: the level, its number.
            6 => {
                at.varint()?;
                tables.remove(&at.varint()?);
            }
            // A table added: the level, its number, size, smallest and largest key.
            7 => {
                at.varint()?;
                tables.insert(at.varint()?);
                at.varint()?;
                at.slice()?;
                at.slice()?;
            }
            9 => *previous = at.varint()?,
            tag => return Err(format!("a MANIFEST field tagged {tag}")),
        }
    }
    Ok(())
}

/// The records of a log, each put back together from its fragments. The write-ahead log and the
/// MANIFEST share this format. A record cut short or failing its checksum ends the reading, as
/// LevelDB's recovery drops the torn tail a crash leaves.
fn log_records(bytes: &[u8]) -> Vec<Vec<u8>> {
    let mut records = Vec::new();
    let mut pending: Option<Vec<u8>> = None;
    let mut at = 0;
    while at < bytes.len() {
        let left = BLOCK - at % BLOCK;
        if left < HEADER {
            at += left;
            continue;
        }
        let Some(header) = bytes.get(at..at + HEADER) else { break };
        let checksum = u32::from_le_bytes([header[0], header[1], header[2], header[3]]);
        let length = usize::from(u16::from_le_bytes([header[4], header[5]]));
        let kind = header[6];
        let Some(typed) = bytes.get(at + HEADER - 1..at + HEADER + length) else { break };
        if unmasked(checksum) != crc32c(typed) {
            break;
        }
        let body = &typed[1..];
        at += HEADER + length;
        match kind {
            1 => {
                pending = None;
                records.push(body.to_vec());
            }
            2 => pending = Some(body.to_vec()),
            3 => {
                if let Some(record) = &mut pending {
                    record.extend_from_slice(body);
                }
            }
            4 => {
                if let Some(mut record) = pending.take() {
                    record.extend_from_slice(body);
                    records.push(record);
                }
            }
            _ => break,
        }
    }
    records
}

/// A write batch from the log: its puts and deletions, numbered from the batch's sequence.
fn batch_entries(record: &[u8], keep: &mut impl FnMut(&[u8], u64, Option<&[u8]>)) -> Result<(), String> {
    let mut at = Reader::new(record);
    let sequence = at.fixed64()?;
    let count = at.fixed32()?;
    for offset in 0..u64::from(count) {
        match at.byte()? {
            1 => {
                let key = at.slice()?;
                let value = at.slice()?;
                keep(key, sequence + offset, Some(value));
            }
            0 => keep(at.slice()?, sequence + offset, None),
            tag => return Err(format!("a write batch entry tagged {tag}")),
        }
    }
    Ok(())
}

/// A table's entries in order: the index block names the data blocks.
fn table_entries(bytes: &[u8]) -> Result<Entries, String> {
    let footer = bytes.len().checked_sub(FOOTER).map(|at| &bytes[at..]).ok_or("a table shorter than its footer")?;
    if fixed(&footer[FOOTER - 8..]) != TABLE_MAGIC {
        return Err("not a table: no magic number".to_owned());
    }
    let mut at = Reader::new(footer);
    let _metaindex = handle(&mut at)?;
    let index = handle(&mut at)?;
    let mut entries = Vec::new();
    for (_, value) in block_entries(&block(bytes, index)?)? {
        entries.extend(block_entries(&block(bytes, handle(&mut Reader::new(&value))?)?)?);
    }
    Ok(entries)
}

fn handle(at: &mut Reader<'_>) -> Result<(usize, usize), String> {
    let offset = usize::try_from(at.varint()?).map_err(|_| "a block beyond reach")?;
    let size = usize::try_from(at.varint()?).map_err(|_| "a block beyond reach")?;
    Ok((offset, size))
}

/// A block's contents, checked against its checksum and uncompressed.
fn block(bytes: &[u8], (offset, size): (usize, usize)) -> Result<Vec<u8>, String> {
    let end = offset.checked_add(size).and_then(|end| end.checked_add(TRAILER)).ok_or("a block beyond reach")?;
    let stored = bytes.get(offset..end).ok_or("a block past the end of its table")?;
    let checksum = u32::from_le_bytes([stored[size + 1], stored[size + 2], stored[size + 3], stored[size + 4]]);
    if unmasked(checksum) != crc32c(&stored[..=size]) {
        return Err(format!("the block at {offset} fails its checksum"));
    }
    match stored[size] {
        0 => Ok(stored[..size].to_vec()),
        1 => snappy(&stored[..size]),
        kind => Err(format!("a block compressed with {kind}, which Chromium does not write")),
    }
}

/// A block's keys and values; each key is stored as what it shares with the one before and the rest.
fn block_entries(block: &[u8]) -> Result<Entries, String> {
    let count_at = block.len().checked_sub(4).ok_or("a block too short for its restarts")?;
    let restarts = usize::try_from(u32::from_le_bytes([
        block[count_at],
        block[count_at + 1],
        block[count_at + 2],
        block[count_at + 3],
    ]))
    .map_err(|_| "too many restarts")?;
    let end = restarts
        .checked_mul(4)
        .and_then(|size| count_at.checked_sub(size))
        .ok_or("a block too short for its restarts")?;
    let mut at = Reader::new(&block[..end]);
    let mut key = Vec::new();
    let mut entries = Vec::new();
    while !at.is_done() {
        let shared = at.length()?;
        let own = at.length()?;
        let value = at.length()?;
        if shared > key.len() {
            return Err("a key sharing more than the one before has".to_owned());
        }
        key.truncate(shared);
        key.extend_from_slice(at.take(own)?);
        entries.push((key.clone(), at.take(value)?.to_vec()));
    }
    Ok(entries)
}

/// A table's key: the key written, then its sequence number and kind (1 a value, 0 a deletion).
fn split_internal(internal: &[u8]) -> Result<(&[u8], u64, u8), String> {
    let at = internal.len().checked_sub(8).ok_or("a table key without its sequence number")?;
    let tag = fixed(&internal[at..]);
    Ok((&internal[..at], tag >> 8, (tag & 0xff) as u8))
}

/// Snappy's raw format: the length, then literals and copies of what came before.
fn snappy(compressed: &[u8]) -> Result<Vec<u8>, String> {
    let mut at = Reader::new(compressed);
    let length = at.length()?;
    let mut out = Vec::with_capacity(length.min(compressed.len().saturating_mul(32)));
    while !at.is_done() {
        let tag = at.byte()?;
        let (copied, offset) = match tag & 3 {
            0 => {
                let mut literal = usize::from(tag >> 2);
                if literal >= 60 {
                    literal = little_endian(at.take(literal - 59)?);
                }
                out.extend_from_slice(at.take(literal.checked_add(1).ok_or("a literal beyond reach")?)?);
                continue;
            }
            1 => (4 + usize::from((tag >> 2) & 7), (usize::from(tag >> 5) << 8) | usize::from(at.byte()?)),
            2 => (usize::from(tag >> 2) + 1, little_endian(at.take(2)?)),
            _ => (usize::from(tag >> 2) + 1, little_endian(at.take(4)?)),
        };
        if offset == 0 || offset > out.len() {
            return Err("a Snappy copy from before the start".to_owned());
        }
        // A copy may overlap what it writes: one byte at a time repeats it.
        let from = out.len() - offset;
        for i in 0..copied {
            out.push(out[from + i]);
        }
    }
    if out.len() != length {
        return Err(format!("Snappy gave {} bytes of the {length} it announced", out.len()));
    }
    Ok(out)
}

fn little_endian(bytes: &[u8]) -> usize {
    bytes.iter().rev().fold(0, |value, byte| (value << 8) | usize::from(*byte))
}

fn fixed(bytes: &[u8]) -> u64 {
    bytes.iter().take(8).rev().fold(0, |value, byte| (value << 8) | u64::from(*byte))
}

/// CRC-32C (Castagnoli), which LevelDB checks its records and blocks with.
fn crc32c(bytes: &[u8]) -> u32 {
    const TABLE: [u32; 256] = {
        let mut table = [0; 256];
        let mut i = 0;
        while i < 256 {
            let mut crc = i as u32;
            let mut bit = 0;
            while bit < 8 {
                crc = if crc & 1 == 1 { (crc >> 1) ^ 0x82f6_3b78 } else { crc >> 1 };
                bit += 1;
            }
            table[i] = crc;
            i += 1;
        }
        table
    };
    !bytes.iter().fold(!0u32, |crc, byte| TABLE[((crc ^ u32::from(*byte)) & 0xff) as usize] ^ (crc >> 8))
}

/// LevelDB stores a checksum masked, so that a checksum of data holding checksums stays sound.
fn unmasked(masked: u32) -> u32 {
    masked.wrapping_sub(0xa282_ead8).rotate_left(15)
}

struct Reader<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl<'a> Reader<'a> {
    fn new(bytes: &'a [u8]) -> Self {
        Self { bytes, at: 0 }
    }

    fn is_done(&self) -> bool {
        self.at >= self.bytes.len()
    }

    fn take(&mut self, count: usize) -> Result<&'a [u8], String> {
        let end = self.at.checked_add(count).filter(|end| *end <= self.bytes.len()).ok_or("cut short")?;
        let taken = &self.bytes[self.at..end];
        self.at = end;
        Ok(taken)
    }

    fn byte(&mut self) -> Result<u8, String> {
        Ok(self.take(1)?[0])
    }

    fn fixed32(&mut self) -> Result<u32, String> {
        let bytes = self.take(4)?;
        Ok(u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))
    }

    fn fixed64(&mut self) -> Result<u64, String> {
        Ok(fixed(self.take(8)?))
    }

    fn varint(&mut self) -> Result<u64, String> {
        let mut value = 0;
        for shift in (0..64).step_by(7) {
            let byte = self.byte()?;
            value |= u64::from(byte & 0x7f) << shift;
            if byte < 0x80 {
                return Ok(value);
            }
        }
        Err("a varint longer than ten bytes".to_owned())
    }

    fn length(&mut self) -> Result<usize, String> {
        usize::try_from(self.varint()?).map_err(|_| "a length beyond reach".to_owned())
    }

    fn slice(&mut self) -> Result<&'a [u8], String> {
        let length = self.length()?;
        self.take(length)
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use std::collections::BTreeMap;
    use std::path::Path;

    use super::{BLOCK, HEADER, TABLE_MAGIC, crc32c, log_records, read, snappy};

    fn masked(crc: u32) -> u32 {
        crc.rotate_right(15).wrapping_add(0xa282_ead8)
    }

    fn varint(out: &mut Vec<u8>, mut value: u64) {
        while value >= 0x80 {
            out.push((value as u8) | 0x80);
            value >>= 7;
        }
        out.push(value as u8);
    }

    fn slice(out: &mut Vec<u8>, bytes: &[u8]) {
        varint(out, bytes.len() as u64);
        out.extend_from_slice(bytes);
    }

    /// A log holding `records`, fragmented across blocks as LevelDB's writer cuts them.
    pub(crate) fn log(records: &[Vec<u8>]) -> Vec<u8> {
        let mut out = Vec::new();
        for record in records {
            let mut rest = &record[..];
            let mut first = true;
            loop {
                let left = BLOCK - out.len() % BLOCK;
                if left < HEADER {
                    out.resize(out.len() + left, 0);
                    continue;
                }
                let fits = (left - HEADER).min(rest.len());
                let last = fits == rest.len();
                let kind = match (first, last) {
                    (true, true) => 1,
                    (true, false) => 2,
                    (false, false) => 3,
                    (false, true) => 4,
                };
                let mut typed = vec![kind];
                typed.extend_from_slice(&rest[..fits]);
                out.extend_from_slice(&masked(crc32c(&typed)).to_le_bytes());
                out.extend_from_slice(&(fits as u16).to_le_bytes());
                out.extend_from_slice(&typed);
                rest = &rest[fits..];
                first = false;
                if last {
                    break;
                }
            }
        }
        out
    }

    /// A write batch: `(key, Some(value))` puts, `(key, None)` deletes.
    pub(crate) fn batch(sequence: u64, entries: &[(&[u8], Option<&[u8]>)]) -> Vec<u8> {
        let mut out = sequence.to_le_bytes().to_vec();
        out.extend_from_slice(&(entries.len() as u32).to_le_bytes());
        for (key, value) in entries {
            out.push(u8::from(value.is_some()));
            slice(&mut out, key);
            if let Some(value) = value {
                slice(&mut out, value);
            }
        }
        out
    }

    /// A MANIFEST record adding `tables` and removing `removed`, the log at `log_number`.
    fn edit(log_number: u64, tables: &[u64], removed: &[u64]) -> Vec<u8> {
        let mut out = Vec::new();
        varint(&mut out, 1);
        slice(&mut out, b"leveldb.BytewiseComparator");
        varint(&mut out, 2);
        varint(&mut out, log_number);
        for table in removed {
            varint(&mut out, 6);
            varint(&mut out, 0);
            varint(&mut out, *table);
        }
        for table in tables {
            varint(&mut out, 7);
            varint(&mut out, 0);
            varint(&mut out, *table);
            varint(&mut out, 100);
            slice(&mut out, b"a");
            slice(&mut out, b"z");
        }
        out
    }

    /// A block of `entries`, each its own restart point; `compressed` stores it as one Snappy literal.
    fn block(entries: &[(Vec<u8>, Vec<u8>)], compressed: bool) -> (Vec<u8>, u8) {
        let mut out = Vec::new();
        let mut restarts = Vec::new();
        for (key, value) in entries {
            restarts.push(out.len() as u32);
            varint(&mut out, 0);
            varint(&mut out, key.len() as u64);
            varint(&mut out, value.len() as u64);
            out.extend_from_slice(key);
            out.extend_from_slice(value);
        }
        for restart in &restarts {
            out.extend_from_slice(&restart.to_le_bytes());
        }
        out.extend_from_slice(&(restarts.len() as u32).to_le_bytes());
        if !compressed {
            return (out, 0);
        }
        let mut snappy = Vec::new();
        varint(&mut snappy, out.len() as u64);
        let length = out.len() - 1;
        snappy.push(63 << 2);
        snappy.extend_from_slice(&(length as u32).to_le_bytes());
        snappy.extend_from_slice(&out);
        (snappy, 1)
    }

    /// A key as written: the key, its sequence number, its value or `None` for a deletion.
    type Written<'a> = (&'a [u8], u64, Option<&'a [u8]>);

    /// A table of `entries` in one data block.
    fn table(entries: &[Written<'_>], compressed: bool) -> Vec<u8> {
        let internal: Vec<(Vec<u8>, Vec<u8>)> = entries
            .iter()
            .map(|(key, sequence, value)| {
                let mut internal = key.to_vec();
                internal.extend_from_slice(&((sequence << 8) | u64::from(value.is_some())).to_le_bytes());
                (internal, value.unwrap_or_default().to_vec())
            })
            .collect();
        let mut out = Vec::new();
        let put = |out: &mut Vec<u8>, (contents, kind): (Vec<u8>, u8)| {
            let at = out.len() as u64;
            out.extend_from_slice(&contents);
            let mut typed = contents.clone();
            typed.push(kind);
            out.push(kind);
            out.extend_from_slice(&masked(crc32c(&typed)).to_le_bytes());
            (at, contents.len() as u64)
        };
        let data = put(&mut out, block(&internal, compressed));
        let metaindex = put(&mut out, block(&[], false));
        let mut data_handle = Vec::new();
        varint(&mut data_handle, data.0);
        varint(&mut data_handle, data.1);
        let last = internal.last().map(|(key, _)| key.clone()).unwrap_or_default();
        let index = put(&mut out, block(&[(last, data_handle)], false));
        let mut footer = Vec::new();
        for (offset, size) in [metaindex, index] {
            varint(&mut footer, offset);
            varint(&mut footer, size);
        }
        footer.resize(40, 0);
        footer.extend_from_slice(&TABLE_MAGIC.to_le_bytes());
        out.extend_from_slice(&footer);
        out
    }

    fn folder(name: &str) -> std::path::PathBuf {
        let folder = std::env::temp_dir().join(format!("nemora-leveldb-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        folder
    }

    fn database(folder: &Path, manifest: &[Vec<u8>], files: &[(&str, Vec<u8>)]) {
        std::fs::write(folder.join("CURRENT"), "MANIFEST-000002\n").unwrap();
        std::fs::write(folder.join("MANIFEST-000002"), log(manifest)).unwrap();
        for (name, bytes) in files {
            std::fs::write(folder.join(name), bytes).unwrap();
        }
    }

    fn texts(found: &BTreeMap<Vec<u8>, Vec<u8>>) -> Vec<(String, String)> {
        found
            .iter()
            .map(|(key, value)| {
                (String::from_utf8_lossy(key).into_owned(), String::from_utf8_lossy(value).into_owned())
            })
            .collect()
    }

    #[test]
    fn the_newest_of_each_key_across_tables_and_logs() {
        let at = folder("newest");
        let older =
            table(&[(b"gone", 1, Some(b"old")), (b"kept", 2, Some(b"table")), (b"moved", 3, Some(b"first"))], true);
        let removed = table(&[(b"stale", 4, Some(b"from a removed table"))], false);
        let newer = log(&[batch(10, &[(b"moved", Some(b"second")), (b"gone", None)])]);
        let obsolete = log(&[batch(1, &[(b"ghost", Some(b"from an old log"))])]);
        database(
            &at,
            &[edit(7, &[5, 6], &[]), edit(9, &[], &[6])],
            &[("000005.ldb", older), ("000006.ldb", removed), ("000009.log", newer), ("000004.log", obsolete)],
        );
        let found = read(&at).unwrap();
        assert_eq!(texts(&found), [("kept".to_owned(), "table".to_owned()), ("moved".to_owned(), "second".to_owned())]);
        let _ = std::fs::remove_dir_all(&at);
    }

    #[test]
    fn a_record_over_several_blocks_and_a_torn_tail() {
        let long = vec![7u8; BLOCK * 2 + 100];
        let mut bytes = log(&[b"short".to_vec(), long.clone(), b"after".to_vec()]);
        assert_eq!(log_records(&bytes), [b"short".to_vec(), long.clone(), b"after".to_vec()]);
        // A crash in the middle of the last record: the records before it stand.
        bytes.truncate(bytes.len() - 2);
        assert_eq!(log_records(&bytes), [b"short".to_vec(), long]);
    }

    #[test]
    fn snappy_literals_and_overlapping_copies() {
        // "abc", then a copy of 9 from 3 back, then one with a two-byte offset.
        let compressed = [0x0f, 0x08, b'a', b'b', b'c', 0x15, 0x03, 0x02 << 2 | 2, 0x0c, 0x00];
        assert_eq!(snappy(&compressed).unwrap(), b"abcabcabcabcabc");
        assert!(snappy(&[0x05, 0x01, 0x09]).is_err(), "a copy from before the start");
        assert!(snappy(&[0x09, 0x08, b'a', b'b', b'c']).is_err(), "shorter than announced");
    }
}
