//! Pictures the user gave playlists: `pictures/<hash>.webp`.
//!
//! A playlist's document only names its picture. The picture is a file beside it, as large as Nemora
//! shows it anywhere, written once and never changed. One that is not here yet, or cannot be read,
//! stands in nobody's way: the playlist shows its songs' covers until the picture comes.

use std::collections::{BTreeMap, HashSet};

use rusqlite::{Connection, params};

use super::{Change, Result, Snapshot, docs};
use crate::covers::CoverStore;
use crate::db::{Db, now_ms};

fn path(hash: &str) -> String {
    format!("pictures/{hash}.webp")
}

/// The pictures of this library's playlists that the storage has not got.
pub(super) fn unsent(conn: &Connection, covers: &CoverStore, at: &Snapshot) -> Result<Vec<Change>> {
    let mut stmt =
        conn.prepare("SELECT DISTINCT cover_hash FROM playlists WHERE cover_hash IS NOT NULL AND deleted_at IS NULL")?;
    let hashes = stmt.query_map([], |r| r.get::<_, String>(0))?.collect::<rusqlite::Result<Vec<_>>>()?;
    let new = hashes.into_iter().filter(|hash| !at.files.contains_key(&path(hash)));
    Ok(new.filter_map(|hash| Some(Change { path: path(&hash), content: Some(covers.largest(&hash)?) })).collect())
}

/// The pictures no playlist has any more, here or in the storage: they go along with something else.
pub(super) fn unused(conn: &Connection, at: &Snapshot) -> Result<Vec<Change>> {
    let names = at.files.keys().filter_map(|p| Some((p, p.strip_prefix("pictures/")?.strip_suffix(".webp")?)));
    let names: Vec<(&String, &str)> = names.collect();
    if names.is_empty() {
        return Ok(Vec::new());
    }
    let mut stmt =
        conn.prepare("SELECT cover_hash FROM playlists WHERE cover_hash IS NOT NULL AND deleted_at IS NULL")?;
    let mut used = stmt.query_map([], |r| r.get(0))?.collect::<rusqlite::Result<HashSet<String>>>()?;
    used.extend(docs::covers(&docs::bases(conn)?));
    let unused = names.into_iter().filter(|(_, hash)| !used.contains(*hash));
    Ok(unused.map(|(path, _)| Change { path: path.clone(), content: None }).collect())
}

/// The playlists without the picture their document names, by its hash.
fn without(conn: &Connection) -> Result<BTreeMap<String, Vec<String>>> {
    let mut stmt = conn.prepare("SELECT playlist_id FROM playlists WHERE cover_hash IS NULL AND deleted_at IS NULL")?;
    let ids = stmt.query_map([], |r| r.get::<_, String>(0))?.collect::<rusqlite::Result<Vec<_>>>()?;
    let mut of_hash: BTreeMap<String, Vec<String>> = BTreeMap::new();
    if ids.is_empty() {
        return Ok(of_hash);
    }
    let bases = docs::bases(conn)?;
    for id in ids {
        // The name of a file here and in the storage: nothing but a hash will do.
        if let Some(hash) =
            docs::cover_of(&bases, &id).filter(|h| h.len() == 64 && h.bytes().all(|b| b.is_ascii_hexdigit()))
        {
            of_hash.entry(hash.to_owned()).or_default().push(id);
        }
    }
    Ok(of_hash)
}

/// Gives playlists the pictures that are here by now, and names those the storage can bring.
pub(super) fn wanted(db: &Db, at: &Snapshot) -> Result<Vec<String>> {
    let mut wanted = Vec::new();
    for (hash, ids) in without(db.conn())? {
        // A song may have brought the same picture.
        if docs::has_cover(db.conn(), &hash)? {
            put_on(db, &hash, &ids)?;
        } else if at.files.contains_key(&path(&hash)) {
            wanted.push(hash);
        }
    }
    Ok(wanted)
}

pub(super) fn paths(hashes: &[String]) -> Vec<String> {
    hashes.iter().map(|hash| path(hash)).collect()
}

/// Takes in what the storage gave for [`wanted`]. How many playlists have their picture now.
pub(super) fn take_in(db: &Db, covers: &CoverStore, hashes: &[String], pictures: &[Vec<u8>]) -> Result<usize> {
    let without = without(db.conn())?;
    let mut changed = 0;
    for (hash, picture) in hashes.iter().zip(pictures) {
        let Some(ids) = without.get(hash) else { continue };
        // What is no picture, or finds no room, is asked for again by the next sync.
        let Ok(size) = covers.take_in(hash, picture) else { continue };
        db.conn().execute(
            "INSERT INTO covers (cover_hash, width, height, mime, origin, created_at) VALUES (?1, ?2, ?3, NULL, 'custom', ?4)
             ON CONFLICT(cover_hash) DO NOTHING",
            params![hash, size.width, size.height, now_ms()],
        )?;
        put_on(db, hash, ids)?;
        changed += ids.len();
    }
    Ok(changed)
}

/// Nobody edits the playlists by this: their documents have said so all along.
fn put_on(db: &Db, hash: &str, ids: &[String]) -> Result<()> {
    for id in ids {
        db.conn().execute("UPDATE playlists SET cover_hash = ?2 WHERE playlist_id = ?1", [id, hash])?;
    }
    db.touch();
    Ok(())
}
