//! Nemora Cloud Sync: one library on several devices, through a storage that only keeps files.
//!
//! The storage decides nothing. A device takes what is new there, merges it into its own database
//! and puts one set of changes on top of what it has just seen; when somebody else was faster, the
//! storage refuses and the device starts again. So there is one line of history, and whoever comes
//! later settles what both changed.
//!
//! - **Facts** (`facts/<device>/<month>/<n>.jsonl`): plays, duels, rounds, imported days, songs with
//!   their tags, and the newest state of a heart or lyrics, one JSON [`record`] to a line. A device
//!   writes only in its own folder and never changes a file, except that it puts the files of a month
//!   that is over into one.
//! - **Documents** (`docs/...`): playlists, tierlists, a few settings, 1.x's ratings; see [`docs`].
//! - `pictures/<hash>.webp`: what the user gave playlists for a cover; see [`pictures`].
//! - `devices/<device>.json`: its name, and a token that tells a device from a copy of it.
//!
//! What can be computed (roll-ups, ratings, Smart Shuffle's signals) does not travel: every device
//! makes it of the same facts. `sync_known`, `sync_docs` and `sync_files` say what the storage has;
//! whatever else the library holds is sent, so a sync that never happened is made good by the next.
//! The storage's files are described in `spec/sync-v1.md`.

mod docs;
mod facts;
mod git;
mod merge3;
pub mod music;
mod pictures;
mod record;
#[cfg(test)]
mod tests;

use std::collections::{BTreeMap, HashMap, HashSet};

use serde_json::{Value, json};

pub use docs::Merged;
pub use git::{Git, GitMusic};
use record::Record;

use crate::covers::CoverStore;
use crate::db::{Db, now_ms};

/// The storage's format this build writes, and the newest it can read.
const FORMAT: i64 = 2;
const VAULT: &str = "vault.json";
const README: &str = "README.md";
/// A facts file is closed at about this size, so that no single one is slow to fetch.
const FACTS_FILE: usize = 4 << 20;
/// How often a sync starts again because another device was faster.
const TRIES: usize = 6;

/// `meta` keys.
const STORAGE_ID: &str = "sync.storage";
/// The storage this library began to make and has not seen yet: the answer may have been lost.
const STORAGE_SENT: &str = "sync.storage_sent";
const TOKEN: &str = "sync.token";
/// How many changes the storage had when it was last seen, and since when it has fewer.
const CHANGES: &str = "sync.changes";
const BEHIND: &str = "sync.behind_since";
/// How many files of the storage could not be taken in yet: they speak of songs nobody described.
const WAITING: &str = "sync.waiting";
/// An old answer goes by in minutes; a storage put back to an older state stays so.
const BEHIND_FOR_GOOD: i64 = 3_600_000;
/// The tokens of pushes whose answer has not been seen, any of which may still arrive.
const TOKEN_SENT: &str = "sync.token_sent";

#[derive(Debug, thiserror::Error)]
pub enum SyncError {
    #[error(transparent)]
    Library(#[from] crate::Error),
    #[error("storage: {0}")]
    Storage(#[from] Trouble),
    #[error("the storage holds something that is not Nemora's")]
    NotOurs,
    #[error("the storage was written by a newer Nemora: update this one")]
    TooNew,
    #[error("{path} in the storage cannot be read: {reason}")]
    Broken { path: String, reason: String },
    /// It answers with a state from before the one this library has seen.
    #[error("the storage answers with an older state of itself")]
    Behind,
    #[error("other devices were faster {TRIES} times")]
    Busy,
    /// It was told to.
    #[error("it was stopped")]
    Stopped,
}

/// Why the storage did not do what it was asked.
#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum Trouble {
    /// No network, or the server is not itself: it will pass.
    #[error("it cannot be reached: {0}")]
    Away(String),
    #[error("it does not know the token: sign in again")]
    SignIn,
    /// No such repository, or this account may not write to it.
    #[error("it is closed to this account: {0}")]
    NoAccess(String),
    #[error("it refused the changes: {0}")]
    Refused(String),
    #[error("it answered something strange: {0}")]
    Odd(String),
}

impl From<rusqlite::Error> for SyncError {
    fn from(e: rusqlite::Error) -> Self {
        SyncError::Library(e.into())
    }
}

/// The files of this device; what goes wrong on the way to the storage is a [`Trouble`].
impl From<std::io::Error> for SyncError {
    fn from(e: std::io::Error) -> Self {
        SyncError::Library(e.into())
    }
}

type Result<T, E = SyncError> = std::result::Result<T, E>;

/// The storage at one moment: a name for that moment and its files, each with the id of its content.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Snapshot {
    pub revision: String,
    pub files: BTreeMap<String, String>,
}

/// A file to put into the storage, or to remove from it.
#[derive(Debug, Clone, PartialEq)]
pub struct Change {
    pub path: String,
    pub content: Option<Vec<u8>>,
}

pub enum Pushed {
    /// The storage has them; the id of each content, in the order of the changes.
    Done(Vec<Option<String>>),
    /// It has moved on since the snapshot and took nothing.
    Moved,
}

/// Where the devices meet.
pub trait Storage {
    fn snapshot(&mut self) -> Result<Snapshot>;
    /// The contents of files of the snapshot, in the same order.
    fn read(&mut self, at: &Snapshot, paths: &[String]) -> Result<Vec<Vec<u8>>>;
    /// Puts all the changes on top of the snapshot at once, or none of them.
    fn push(&mut self, onto: &Snapshot, changes: &[Change], message: &str) -> Result<Pushed>;
    /// The revision it was last seen at, or was moved to, without asking.
    fn seen_at(&self) -> Option<&str> {
        None
    }
}

/// How a device calls itself for the others.
#[derive(Debug, Clone)]
pub struct Device {
    pub name: String,
    /// `desktop` or `phone`.
    pub kind: &'static str,
}

/// What a sync came to.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Report {
    /// By kind (`play`, `heart`, ...); `doc` stands for playlists, tierlists and settings.
    pub came: BTreeMap<String, usize>,
    pub went: BTreeMap<String, usize>,
    /// Documents both sides had changed.
    pub merged: Vec<Merged>,
    /// This library goes on as a new device: it was a copy of one, or an older state of itself.
    pub is_renamed: bool,
    /// Lines no Nemora would have written: they stay in the storage.
    pub left_out: usize,
}

impl Report {
    /// What happened after this belongs to it too.
    pub fn add(&mut self, more: Report) {
        for (all, more) in [(&mut self.came, more.came), (&mut self.went, more.went)] {
            for (kind, n) in more {
                *all.entry(kind).or_default() += n;
            }
        }
        self.merged.extend(more.merged);
        self.is_renamed |= more.is_renamed;
        self.left_out += more.left_out;
    }
}

/// What is about to go to the storage.
struct Outgoing {
    changes: Vec<Change>,
    records: Vec<Record>,
    docs: Vec<(String, Option<Value>)>,
    token: String,
}

/// Takes what is new, merges it and gives what the storage has not. `library` lends the database for
/// the moments it is needed, never while the network is waited for.
pub fn sync(
    library: impl FnMut(&mut dyn FnMut(&mut Db) -> Result<()>) -> Result<()>,
    covers: &CoverStore,
    storage: &mut dyn Storage,
    this: &Device,
) -> Result<Report> {
    let mut report = Report::default();
    sync_into(library, covers, storage, this, &mut report)?;
    Ok(report)
}

/// [`sync`] that tells in `report` what came even when it breaks off later: what was taken in stays.
pub fn sync_into(
    mut library: impl FnMut(&mut dyn FnMut(&mut Db) -> Result<()>) -> Result<()>,
    covers: &CoverStore,
    storage: &mut dyn Storage,
    this: &Device,
    report: &mut Report,
) -> Result<()> {
    let mut with = |f: &mut dyn FnMut(&mut Db) -> Result<()>| library(f);
    for _ in 0..TRIES {
        let (at, vault) = opened(storage)?;
        let mut place = Place::default();
        let mut wanted = Vec::new();
        with(&mut |db| {
            place = meet(db, vault.as_deref())?;
            wanted = unread(db, &at)?;
            Ok(())
        })?;
        let contents = storage.read(&at, &wanted)?;
        let files: Vec<(String, Vec<u8>)> = wanted.into_iter().zip(contents).collect();
        let (mut outgoing, mut taken, mut pictures) = (None, Report::default(), Vec::new());
        with(&mut |db| {
            db.with_write_tx_in(|db| {
                outgoing = merge(db, &at, &files, this, &place, Some(covers), &mut taken)?;
                pictures = pictures::wanted(db, &at)?;
                Ok(())
            })
        })?;
        report.add(taken);
        if !pictures.is_empty() {
            let brought = storage.read(&at, &pictures::paths(&pictures))?;
            let mut changed = 0;
            with(&mut |db| {
                changed = db.with_write_tx_in(|db| pictures::take_in(db, covers, &pictures, &brought))?;
                Ok(())
            })?;
            if changed > 0 {
                // Mostly the playlists themselves have come just now and are counted.
                report.came.entry("doc".to_owned()).or_insert(changed);
            }
        }
        let Some(mut out) = outgoing else { return Ok(()) };
        fold_past_months(&mut *storage, &mut with, &at, &mut out)?;
        // What goes out must be here for good: after a power cut a library that is behind the
        // storage would give the same numbers to other plays.
        with(&mut |db| Ok(db.make_durable()?))?;
        let went = count(&out);
        match storage.push(&at, &out.changes, &message(this, &went))? {
            Pushed::Moved => continue,
            Pushed::Done(blobs) => {
                with(&mut |db| db.with_write_tx_in(|db| sent(db, &out, &blobs)))?;
                report.add(Report { went, ..Report::default() });
                return Ok(());
            }
        }
    }
    Err(SyncError::Busy)
}

/// What a sync would do now.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Look {
    /// Nobody has put anything there yet.
    pub is_empty: bool,
    pub report: Report,
    /// The other devices that take part, as [`devices`] tells them.
    pub devices: Vec<(String, String, i64)>,
}

/// What [`sync`] would bring and send. Nothing is changed, neither here nor there: the same merge is
/// done and taken back.
pub fn look(
    mut library: impl FnMut(&mut dyn FnMut(&mut Db) -> Result<()>) -> Result<()>,
    storage: &mut dyn Storage,
    this: &Device,
) -> Result<Look> {
    let (at, vault) = opened(storage)?;
    let mut wanted = Vec::new();
    library(&mut |db| {
        wanted = undone(db, |db| {
            meet(db, vault.as_deref())?;
            unread(db, &at)
        })?;
        Ok(())
    })?;
    let contents = storage.read(&at, &wanted)?;
    let files: Vec<(String, Vec<u8>)> = wanted.into_iter().zip(contents).collect();
    let mut look = Look { is_empty: vault.is_none(), ..Look::default() };
    library(&mut |db| {
        look.report = Report::default();
        look.devices = undone(db, |db| {
            let place = meet(db, vault.as_deref())?;
            if let Some(out) = merge(db, &at, &files, this, &place, None, &mut look.report)? {
                look.report.went = count(&out);
            }
            Ok(devices(db)?)
        })?;
        Ok(())
    })?;
    Ok(look)
}

/// What the library has and the storage it knows has not, by kind as in a [`Report`].
pub fn unsent(db: &mut Db) -> Result<BTreeMap<String, usize>> {
    undone(db, |db| {
        let (me, devices) = (db.device_id()?, told_devices(db.conn())?);
        let records = facts::unsent(db.conn(), &me, &devices)?;
        let docs = docs::unsent(db.conn(), &facts::Names::read(db.conn())?, &HashSet::new())?;
        Ok(count(&Outgoing { changes: Vec::new(), records, docs, token: String::new() }))
    })
}

/// Runs `f` and takes back everything it did to the library.
fn undone<T>(db: &mut Db, f: impl FnOnce(&mut Db) -> Result<T>) -> Result<T> {
    let mut out = None;
    let taken_back: Result<()> = db.with_write_tx_in(|db| {
        out = Some(f(db));
        // Any error rolls the transaction back; this one is seen by nobody.
        Err(SyncError::Busy)
    });
    out.unwrap_or_else(|| Err(taken_back.err().unwrap_or(SyncError::Busy)))
}

/// The storage as it is now, and its `vault.json` if it has one. Whose storage it is comes before
/// everything in it.
fn opened(storage: &mut dyn Storage) -> Result<(Snapshot, Option<Vec<u8>>)> {
    let at = storage.snapshot()?;
    let vault = match at.files.contains_key(VAULT) {
        true => storage.read(&at, &[VAULT.to_owned()])?.pop(),
        false if at.files.keys().all(|p| is_harmless(p)) => None,
        false => return Err(SyncError::NotOurs),
    };
    Ok((at, vault))
}

/// What a new repository may have before Nemora writes to it.
fn is_harmless(path: &str) -> bool {
    path.starts_with(".git") || ["README.md", "LICENSE", "LICENSE.md"].contains(&path)
}

/// Which storage it is, and how many changes it has seen.
#[derive(Default)]
struct Place {
    id: String,
    changes: i64,
}

/// Checks that this build can read the storage. One this library has not met, one begun anew or put
/// back to an older state has nothing it was known to have.
fn meet(db: &mut Db, vault: Option<&[u8]>) -> Result<Place> {
    let begun = db.meta(STORAGE_SENT)?;
    let place = match vault {
        None => Place { id: begun.clone().unwrap_or_else(crate::ids::random), changes: 0 },
        Some(bytes) => {
            let doc = json_of(VAULT, bytes)?;
            if doc["nemora"] != "vault" {
                return Err(SyncError::NotOurs);
            }
            if doc["needs"].as_i64().unwrap_or(i64::MAX) > FORMAT {
                return Err(SyncError::TooNew);
            }
            let id = doc["id"].as_str().ok_or_else(|| broken(VAULT, "it has no id"))?.to_owned();
            Place { id, changes: doc["changes"].as_i64().unwrap_or(0) }
        }
    };
    let number = |key: &str| Ok::<_, SyncError>(db.meta(key)?.and_then(|v| v.parse::<i64>().ok()).unwrap_or(0));
    let is_met = db.meta(STORAGE_ID)?.as_deref() == Some(&place.id);
    let is_behind = is_met && place.changes < number(CHANGES)?;
    if is_behind {
        let (since, now) = (number(BEHIND)?, now_ms());
        if since == 0 || now - since < BEHIND_FOR_GOOD {
            if since == 0 {
                db.set_meta(BEHIND, &now.to_string())?;
            }
            return Err(SyncError::Behind);
        }
    }
    if !is_met || is_behind {
        db.with_write_tx(|db| {
            for table in ["sync_known", "sync_docs", "sync_files", "sync_music", "sync_bin"] {
                db.conn().execute(&format!("DELETE FROM {table}"), [])?;
            }
            // In the storage it began itself its own first push may be found.
            let sent = (begun.as_ref() != Some(&place.id)).then_some(TOKEN_SENT);
            for key in [TOKEN, STORAGE_ID, STORAGE_SENT, CHANGES].into_iter().chain(sent) {
                db.conn().execute("DELETE FROM meta WHERE key = ?1", [key])?;
            }
            // A storage that is only about to be made is met once it is there.
            db.set_meta(if vault.is_some() { STORAGE_ID } else { STORAGE_SENT }, &place.id)
        })?;
    }
    db.conn().execute("DELETE FROM meta WHERE key = ?1", [BEHIND])?;
    Ok(place)
}

/// The files that are not merged yet, or have changed since.
fn unread(db: &Db, at: &Snapshot) -> Result<Vec<String>> {
    let read = files_read(db)?;
    let is_ours = |p: &str| p.starts_with("facts/") || p.starts_with("devices/") || docs::is_doc(p);
    Ok(at.files.iter().filter(|(p, blob)| is_ours(p) && read.get(*p) != Some(blob)).map(|(p, _)| p.clone()).collect())
}

fn files_read(db: &Db) -> Result<HashMap<String, String>> {
    let mut stmt = db.conn().prepare("SELECT path, blob FROM sync_files")?;
    Ok(stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<rusqlite::Result<_>>()?)
}

fn mark_read(db: &Db, path: &str, blob: Option<&str>) -> Result<()> {
    match blob {
        Some(blob) => db.conn().execute(
            "INSERT INTO sync_files (path, blob) VALUES (?1, ?2) ON CONFLICT(path) DO UPDATE SET blob = excluded.blob",
            [path, blob],
        )?,
        None => db.conn().execute("DELETE FROM sync_files WHERE path = ?1", [path])?,
    };
    Ok(())
}

fn broken(path: &str, reason: impl std::fmt::Display) -> SyncError {
    SyncError::Broken { path: path.to_owned(), reason: reason.to_string() }
}

fn json_of(path: &str, bytes: &[u8]) -> Result<Value> {
    serde_json::from_slice(bytes).map_err(|e| broken(path, e))
}

fn device_path(id: &str) -> String {
    format!("devices/{id}.json")
}

/// Merges the files that were read and answers what is to be sent, all in the caller's transaction.
/// `covers` has the pictures to send along.
fn merge(
    db: &mut Db,
    at: &Snapshot,
    files: &[(String, Vec<u8>)],
    this: &Device,
    place: &Place,
    covers: Option<&CoverStore>,
    report: &mut Report,
) -> Result<Option<Outgoing>> {
    let mut me = db.device_id()?;
    let mut facts: Vec<(&str, Vec<Record>)> = Vec::new();
    let mut changed_docs: BTreeMap<String, Option<Value>> = BTreeMap::new();
    let mut is_copy = false;
    for (path, bytes) in files {
        if path.starts_with("facts/") {
            let (records, left_out) = parse_facts(path, bytes)?;
            report.left_out += left_out;
            facts.push((path, records));
        } else if docs::is_doc(path) {
            changed_docs.insert(path.clone(), Some(json_of(path, bytes)?));
        } else {
            let doc = json_of(path, bytes)?;
            if *path == device_path(&me) {
                // Somebody else goes by this name, or this library is behind what it sent.
                let known = [db.meta(TOKEN)?, db.meta(TOKEN_SENT)?];
                is_copy = !known.iter().flatten().flat_map(|t| t.split(' ')).any(|t| doc["token"] == t);
                db.set_meta(TOKEN, doc["token"].as_str().unwrap_or(""))?;
            }
            docs::set_base(db.conn(), path, Some(&doc))?;
        }
    }
    let bases = docs::bases(db.conn())?;
    for path in bases.keys().filter(|p| !at.files.contains_key(*p)) {
        if docs::is_doc(path) {
            changed_docs.insert(path.clone(), None);
        } else {
            docs::set_base(db.conn(), path, None)?;
        }
    }

    // A file that speaks of a song nobody described waits; nothing in it is lost.
    let mut songs: HashSet<String> = {
        let mut stmt = db.conn().prepare("SELECT song_id FROM tracks")?;
        stmt.query_map([], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?
    };
    let told = facts.iter().flat_map(|(_, records)| records);
    songs.extend(told.filter_map(|r| if let Record::Song(s) = r { Some(s.id.clone()) } else { None }));
    let mut waiting: HashSet<String> = HashSet::new();
    facts.retain(|(path, records)| {
        let is_whole = records.iter().flat_map(Record::songs).all(|s| songs.contains(s));
        if !is_whole {
            waiting.insert((*path).to_owned());
        }
        is_whole
    });
    changed_docs.retain(|path, doc| {
        let is_whole = doc.as_ref().is_none_or(|d| docs::songs(path, d).into_iter().all(|s| songs.contains(s)));
        if !is_whole {
            waiting.insert(path.clone());
        }
        is_whole
    });

    let records: Vec<Record> = facts.into_iter().flat_map(|(_, records)| records).collect();
    if is_copy || facts::collides(db.conn(), &records)? {
        let new = crate::ids::random();
        facts::become_new_device(db.conn(), &new, &records)?;
        db.conn().execute("DELETE FROM meta WHERE key IN (?1, ?2)", [TOKEN, TOKEN_SENT]).map_err(crate::Error::from)?;
        me = new;
        report.is_renamed = true;
    }

    let of_facts = |p: &String| p.strip_prefix("facts/").and_then(|p| p.split('/').next()).map(str::to_owned);
    let of_devices = |p: &String| p.strip_prefix("devices/").and_then(|p| p.strip_suffix(".json")).map(str::to_owned);
    let mut devices: HashSet<String> = at.files.keys().filter_map(|p| of_facts(p).or_else(|| of_devices(p))).collect();
    devices.insert(me.clone());

    db.set_meta(WAITING, &waiting.len().to_string())?;

    let has_news = !records.is_empty() || !changed_docs.is_empty();
    for (kind, n) in facts::take_in(db.conn(), records, &me, &devices)? {
        *report.came.entry(kind.to_owned()).or_default() += n;
    }
    let names = facts::Names::read(db.conn())?;
    let taken = docs::take_in(db.conn(), changed_docs, &names, &devices, &me)?;
    if taken.changed > 0 {
        *report.came.entry("doc".to_owned()).or_default() += taken.changed;
    }
    report.merged.extend(taken.merged);
    for (path, _) in files.iter().filter(|(p, _)| !waiting.contains(p)) {
        mark_read(db, path, at.files.get(path).map(String::as_str))?;
    }
    for path in files_read(db)?.keys().filter(|p| !at.files.contains_key(*p)) {
        mark_read(db, path, None)?;
    }
    if has_news {
        db.touch();
    }
    db.set_meta(CHANGES, &place.changes.to_string())?;

    // And what the storage has not.
    let records = facts::unsent(db.conn(), &me, &devices)?;
    let docs = docs::unsent(db.conn(), &names, &waiting)?;
    let pictures = covers.map(|covers| pictures::unsent(db.conn(), covers, at)).transpose()?.unwrap_or_default();
    let is_known_there = at.files.contains_key(&device_path(&me));
    if records.is_empty() && docs.is_empty() && pictures.is_empty() && is_known_there {
        return Ok(None);
    }
    let now = now_ms();
    let token = crate::ids::random();
    let unanswered = db.meta(TOKEN_SENT)?.unwrap_or_default();
    let last: Vec<&str> = std::iter::once(token.as_str()).chain(unanswered.split(' ')).take(8).collect();
    db.set_meta(TOKEN_SENT, last.join(" ").trim_end())?;
    let mut changes = fact_files(&records, &me, at, now)?;
    changes.extend(
        docs.iter().map(|(path, doc)| Change {
            path: path.clone(),
            content: doc.as_ref().map(|d| docs::text(d).into_bytes()),
        }),
    );
    changes.extend(pictures);
    if waiting.is_empty() {
        changes.extend(pictures::unused(db.conn(), at)?);
    }
    let about = json!({
        "name": this.name, "kind": this.kind, "nemora": crate::VERSION, "last": now, "token": token,
    });
    changes.push(Change { path: device_path(&me), content: Some(docs::text(&about).into_bytes()) });
    let vault = json!({
        "nemora": "vault", "id": place.id, "format": FORMAT, "needs": FORMAT, "changes": place.changes + 1,
    });
    changes.push(Change { path: VAULT.into(), content: Some(docs::text(&vault).into_bytes()) });
    if !at.files.contains_key(README) {
        changes.push(Change { path: README.into(), content: Some(ABOUT.into()) });
    }
    Ok(Some(Outgoing { changes, records, docs, token }))
}

/// What a person finds who opens the storage.
const ABOUT: &str = "# Nemora Cloud Sync\n\n\
    This repository is written by [Nemora](https://github.com/Nikenmar/Nemora): listening history, duels,\n\
    playlists, tierlists, favorites and lyrics of one library on several devices.\n\n\
    - `facts/` what happened, by device and month; files here are only added.\n\
    - `docs/` playlists, tierlists and settings, one file each.\n\
    - `pictures/` the pictures of playlists.\n\
    - `devices/` the devices that take part.\n\n\
    Do not edit it by hand: Nemora reads it back.\n";

/// The records as files of this month, each with a first line that says what it is.
fn fact_files(records: &[Record], me: &str, at: &Snapshot, now: i64) -> Result<Vec<Change>> {
    let folder = format!("facts/{me}/{}/", &crate::time::local_day(now, 0)[..7]);
    let number = |p: &String| p.strip_prefix(&folder)?.strip_suffix(".jsonl")?.parse::<u32>().ok();
    let mut n = at.files.keys().filter_map(number).max().unwrap_or(0);
    let mut out: Vec<Change> = Vec::new();
    let mut text = String::new();
    let mut close = |text: &mut String| {
        if !text.is_empty() {
            n += 1;
            let content = Some(std::mem::take(text).into_bytes());
            out.push(Change { path: format!("{folder}{n:04}.jsonl"), content });
        }
    };
    for record in records {
        if text.is_empty() {
            text.push_str(&first_line(me));
        }
        text.push_str(&serde_json::to_string(record).map_err(crate::Error::from)?);
        text.push('\n');
        if text.len() >= FACTS_FILE {
            close(&mut text);
        }
    }
    close(&mut text);
    Ok(out)
}

fn first_line(device: &str) -> String {
    format!("{}\n", json!({ "nemora": "facts", "format": FORMAT, "device": device }))
}

/// The records of a file, and how many of its lines are left out ([`Record::is_sane`]).
fn parse_facts(path: &str, bytes: &[u8]) -> Result<(Vec<Record>, usize)> {
    let text = std::str::from_utf8(bytes).map_err(|e| broken(path, e))?;
    let mut lines = text.lines();
    let first = json_of(path, lines.next().unwrap_or("").as_bytes())?;
    if first["nemora"] != "facts" {
        return Err(broken(path, "it is not a facts file"));
    }
    if first["format"].as_i64().unwrap_or(i64::MAX) > FORMAT {
        return Err(SyncError::TooNew);
    }
    let read = |(n, line): (usize, &str)| {
        serde_json::from_str::<Record>(line).map_err(|e| broken(path, format!("line {}: {e}", n + 2)))
    };
    let mut records = lines.enumerate().map(read).collect::<Result<Vec<_>>>()?;
    let all = records.len();
    records.retain(Record::is_sane);
    let left_out = all - records.len();
    Ok((records, left_out))
}

/// Puts this device's files of a month that is over into one, along with something that goes out
/// anyway: a storage of years stays a few files for each device.
fn fold_past_months(
    storage: &mut dyn Storage,
    with: &mut dyn FnMut(&mut dyn FnMut(&mut Db) -> Result<()>) -> Result<()>,
    at: &Snapshot,
    out: &mut Outgoing,
) -> Result<()> {
    let mut me = String::new();
    with(&mut |db| {
        me = db.device_id()?;
        Ok(())
    })?;
    let folder = format!("facts/{me}/");
    let this_month = crate::time::local_day(now_ms(), 0)[..7].to_owned();
    let mut months: BTreeMap<&str, Vec<&String>> = BTreeMap::new();
    for path in at.files.keys() {
        if let Some((month, _)) = path.strip_prefix(&folder).and_then(|p| p.split_once('/'))
            && month < this_month.as_str()
        {
            months.entry(month).or_default().push(path);
        }
    }
    for (month, paths) in months {
        let folded = format!("{folder}{month}.jsonl");
        let paths: Vec<String> = paths.into_iter().cloned().collect();
        // It is there already when the clock was set back.
        let before = at.files.contains_key(&folded).then(|| folded.clone());
        let all: Vec<String> = before.into_iter().chain(paths.iter().cloned()).collect();
        let mut whole = first_line(&me);
        for (path, bytes) in all.iter().zip(storage.read(at, &all)?) {
            let text = String::from_utf8(bytes).map_err(|e| broken(path, e))?;
            for line in text.lines().skip(1) {
                whole.push_str(line);
                whole.push('\n');
            }
        }
        out.changes.push(Change { path: folded, content: Some(whole.into_bytes()) });
        out.changes.extend(paths.into_iter().map(|path| Change { path, content: None }));
    }
    Ok(())
}

/// The storage has it all: from now on it is known there.
fn sent(db: &mut Db, out: &Outgoing, blobs: &[Option<String>]) -> Result<()> {
    for record in &out.records {
        facts::know(db.conn(), record)?;
    }
    for (path, doc) in &out.docs {
        docs::set_base(db.conn(), path, doc.as_ref())?;
    }
    for (change, blob) in out.changes.iter().zip(blobs) {
        match change.path.as_str() {
            README => {}
            VAULT => {
                let bytes = change.content.as_deref().unwrap_or_default();
                let doc = json_of(VAULT, bytes)?;
                db.set_meta(STORAGE_ID, doc["id"].as_str().unwrap_or_default())?;
                db.set_meta(CHANGES, &doc["changes"].to_string())?;
                db.conn().execute("DELETE FROM meta WHERE key = ?1", [STORAGE_SENT]).map_err(crate::Error::from)?;
            }
            path => mark_read(db, path, blob.as_deref())?,
        }
    }
    db.set_meta(TOKEN, &out.token)?;
    db.set_meta(TOKEN_SENT, "")?;
    Ok(())
}

fn count(out: &Outgoing) -> BTreeMap<String, usize> {
    let mut counts = BTreeMap::new();
    // Who has which file is for the devices, not for people.
    for (kind, _) in out.records.iter().map(Record::key).filter(|(kind, _)| *kind != record::kind::HAVE) {
        *counts.entry(kind.to_owned()).or_default() += 1;
    }
    if !out.docs.is_empty() {
        counts.insert("doc".to_owned(), out.docs.len());
    }
    counts
}

/// The line the storage's history shows: "Phone: 42 plays, 3 hearts".
fn message(this: &Device, went: &BTreeMap<String, usize>) -> String {
    const WORDS: [(&str, &str, &str); 9] = [
        ("play", "play", "plays"),
        ("duel", "duel", "duels"),
        ("guess", "round", "rounds"),
        ("heart", "heart", "hearts"),
        ("doc", "playlist or list", "playlists and lists"),
        ("lyrics", "song's lyrics", "songs' lyrics"),
        ("song", "new song", "new songs"),
        ("day", "imported day", "imported days"),
        ("file", "music file", "music files"),
    ];
    let named = WORDS.iter().filter_map(|(kind, one, many)| {
        let n = *went.get(*kind)?;
        Some(format!("{n} {}", if n == 1 { one } else { many }))
    });
    let what = named.collect::<Vec<_>>().join(", ");
    let name: String = this.name.chars().filter(|c| !c.is_control()).take(40).collect();
    format!("{name}: {}", if what.is_empty() { "sync" } else { &what })
}

/// Whose plays the storage brings, this device's own among them: a stats export of one of them would
/// count them a second time.
pub(crate) fn told_devices(conn: &rusqlite::Connection) -> crate::Result<HashSet<String>> {
    let mut stmt = conn.prepare(
        "SELECT value FROM meta WHERE key = 'device_id'
         UNION SELECT device_id FROM play_events
         UNION SELECT substr(path, 9, length(path) - 13) FROM sync_files WHERE path LIKE 'devices/%.json'",
    )?;
    Ok(stmt.query_map([], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?)
}

/// The other devices that take part, as the storage had them when it was last read: name, kind and
/// the time each last gave something.
pub fn devices(db: &Db) -> crate::Result<Vec<(String, String, i64)>> {
    let docs = docs::bases(db.conn())?;
    let text = |v: &Value| v.as_str().unwrap_or("").to_owned();
    let own = format!("devices/{}.json", db.device_id()?);
    let of = docs.iter().filter(|(path, _)| path.starts_with("devices/") && **path != own);
    Ok(of.map(|(_, d)| (text(&d["name"]), text(&d["kind"]), d["last"].as_i64().unwrap_or(0))).collect())
}
