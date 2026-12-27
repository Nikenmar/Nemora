//! What is deleted on every device, and what nobody needs in the storage any more.
//!
//! A song the user deletes everywhere is in the bin for [`KEPT_FOR`]: its pieces stay, and it can come
//! back to the devices that had it. After that its pieces go, and so do those no song speaks of: tags
//! from before an edit, and what a broken way left.

use std::collections::HashSet;

use rusqlite::{Connection, OptionalExtension, params};

use super::pieces::Recipe;
use super::standing::{Mine, name_of};
use super::{Library, Pieces};
use crate::db::{Db, now_ms};
use crate::sync::record::{File, FileIs, Stamp};
use crate::sync::{Result, WAITING};

const DAY: i64 = 86_400_000;
/// How long a song that was deleted everywhere can come back.
pub const KEPT_FOR: i64 = 30 * DAY;
/// Pieces nobody speaks of may belong to a song a device has not told of yet. They are left alone for
/// so long after that device last sent anything.
const QUIET_FOR: i64 = 7 * DAY;
/// More of them than one in so many is no rubbish but a mistake.
const TOO_MANY: usize = 5;

/// A song of which only the storage has the file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Kept {
    pub song: String,
    /// "Artist - Title".
    pub name: String,
    pub size: u64,
    /// In the bin: since when.
    pub at: i64,
}

/// Notes that a song was deleted everywhere, by the word of another device.
pub(crate) fn keep_deleted(conn: &Connection, f: &File, me: &str) -> crate::Result<()> {
    // Only what the storage knew this device to have is taken from it: a library that joins later
    // loses nothing.
    let is_known_here = conn
        .prepare_cached("SELECT 1 FROM sync_known WHERE kind = 'have' AND key = ?1 || '/' || ?2 AND NOT gone")?
        .exists([&f.song, me])?;
    put(conn, &f.song, f.bin.as_ref(), f.over, &f.stamp, !is_known_here)
}

fn put(
    conn: &Connection,
    song: &str,
    was: Option<&FileIs>,
    is_over: bool,
    stamp: &Stamp,
    is_done: bool,
) -> crate::Result<()> {
    let recipe = was.map(|was| serde_json::to_string(&was.recipe)).transpose()?;
    let (path, size) = was.map_or(("", 0), |was| (was.path.as_str(), was.recipe.size as i64));
    conn.prepare_cached(
        "INSERT INTO sync_bin (song_id, path, recipe, size, is_over, updated_at, updated_by, is_done, was_here)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8,
           EXISTS (SELECT 1 FROM track_variants v JOIN locations l USING (variant_id)
                   WHERE v.song_id = ?1 AND l.missing_since IS NULL) AND NOT ?8)
         ON CONFLICT(song_id) DO UPDATE SET path = excluded.path, recipe = excluded.recipe, size = excluded.size,
           is_over = excluded.is_over, updated_at = excluded.updated_at, updated_by = excluded.updated_by",
    )?
    .execute(params![song, path, recipe, size, is_over, stamp.at, stamp.by, is_done])?;
    conn.prepare_cached("DELETE FROM sync_music WHERE song_id = ?1")?.execute([song])?;
    Ok(())
}

/// The storage has the song's file again: a device that lost its own to the bin gets it back.
pub(super) fn out_of(conn: &Connection, song: &str) -> crate::Result<()> {
    let was_here: Option<bool> = conn
        .prepare_cached("DELETE FROM sync_bin WHERE song_id = ?1 RETURNING was_here")?
        .query_row([song], |r| r.get(0))
        .optional()?;
    if was_here == Some(true) {
        conn.execute("UPDATE sync_music SET back_at = ?2 WHERE song_id = ?1", params![song, now_ms()])?;
    }
    Ok(())
}

/// Songs with files that are still to be deleted here. A file changed since then is one the user goes
/// on with, and one that appears after the deletion was put there again: both stay, and go out anew.
pub(super) fn to_delete(conn: &Connection, files: &[(Mine, Option<String>)]) -> crate::Result<HashSet<String>> {
    let mut stmt = conn.prepare("SELECT song_id, updated_at FROM sync_bin WHERE NOT is_done")?;
    let mut waiting = stmt
        .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    waiting.retain(|(song, at)| {
        let mut its = files.iter().filter(|(mine, _)| mine.song == *song).peekable();
        its.peek().is_some() && its.all(|(mine, _)| mine.mtime <= *at)
    });
    let waiting: HashSet<String> = waiting.into_iter().map(|(song, _)| song).collect();
    let mut stmt = conn.prepare("SELECT song_id FROM sync_bin WHERE NOT is_done")?;
    let all = stmt.query_map([], |r| r.get::<_, String>(0))?.collect::<rusqlite::Result<Vec<_>>>()?;
    for song in all.iter().filter(|song| !waiting.contains(*song)) {
        conn.execute("UPDATE sync_bin SET is_done = 1 WHERE song_id = ?1", [song])?;
    }
    Ok(waiting)
}

/// Of the songs that are still to be deleted here, those another device deleted.
pub fn deleted_by_others(db: &Db) -> crate::Result<HashSet<String>> {
    let mut stmt = db.conn().prepare("SELECT song_id FROM sync_bin WHERE NOT is_done AND updated_by <> ?1")?;
    let songs = stmt.query_map([db.device_id()?], |r| r.get(0))?;
    Ok(songs.collect::<rusqlite::Result<_>>()?)
}

/// The user keeps the files here of songs that were deleted elsewhere: a device that sends its music
/// sends them anew.
pub fn keep_here(db: &mut Db, songs: &HashSet<String>) -> Result<()> {
    db.with_write_tx_in(|db| {
        for song in songs {
            db.conn().execute("UPDATE sync_bin SET is_done = 1 WHERE song_id = ?1", [song])?;
        }
        Ok(())
    })
}

/// Whether the storage has a file of one of these songs.
pub fn is_there(db: &Db, songs: &[String]) -> crate::Result<bool> {
    let mut stmt = db.conn().prepare_cached("SELECT 1 FROM sync_music WHERE song_id = ?1")?;
    for song in songs {
        if stmt.exists([song])? {
            return Ok(true);
        }
    }
    Ok(false)
}

fn stamp_after(db: &Db, at: i64) -> crate::Result<Stamp> {
    Ok(Stamp { at: now_ms().max(at + 1), by: db.device_id()? })
}

fn row(conn: &Connection, table: &str, song: &str) -> crate::Result<Option<(i64, Option<FileIs>)>> {
    let found: Option<(i64, String, Option<String>)> = conn
        .query_row(&format!("SELECT updated_at, path, recipe FROM {table} WHERE song_id = ?1"), [song], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?))
        })
        .optional()?;
    let read = |(at, path, recipe): (i64, String, Option<String>)| {
        let is = recipe.map(|recipe| Ok::<_, crate::Error>(FileIs { path, recipe: serde_json::from_str(&recipe)? }));
        Ok((at, is.transpose()?))
    };
    found.map(read).transpose()
}

/// Deletes songs on every device: into the bin of the storage, and what is here of them becomes
/// [`Standing::to_delete`](super::Standing::to_delete). Those the storage has not are left alone.
pub fn discard(db: &mut Db, songs: &[String]) -> Result<()> {
    db.with_write_tx_in(|db| {
        for song in songs {
            let Some((at, Some(was))) = row(db.conn(), "sync_music", song)? else { continue };
            put(db.conn(), song, Some(&was), false, &stamp_after(db, at)?, false)?;
            // Its file may have gone a moment before.
            db.conn().execute(
                "UPDATE sync_bin SET was_here = 1 WHERE song_id = ?1 AND EXISTS (
                   SELECT 1 FROM track_variants v JOIN locations l USING (variant_id)
                   WHERE v.song_id = ?1 AND l.missing_since > ?2)",
                params![song, now_ms() - 10 * 60_000],
            )?;
        }
        Ok(())
    })
}

/// Takes songs out of the bin. Those whose time is over stay where they are.
pub fn restore(db: &mut Db, songs: &[String]) -> Result<()> {
    let can: HashSet<String> = in_bin(db)?.into_iter().map(|kept| kept.song).collect();
    db.with_write_tx_in(|db| {
        for song in songs.iter().filter(|song| can.contains(*song)) {
            if let Some((at, Some(was))) = row(db.conn(), "sync_bin", song)? {
                super::keep(db.conn(), song, &was, &stamp_after(db, at)?)?;
            }
        }
        Ok(())
    })
}

/// Gives up songs in the bin before their time.
pub fn empty(db: &mut Db, songs: &[String]) -> Result<()> {
    db.with_write_tx_in(|db| {
        for song in songs {
            if let Some((at, _)) = row(db.conn(), "sync_bin", song)? {
                let stamp = stamp_after(db, at)?;
                db.conn().execute(
                    "UPDATE sync_bin SET is_over = 1, updated_at = ?2, updated_by = ?3 WHERE song_id = ?1 AND NOT is_over",
                    params![song, stamp.at, stamp.by],
                )?;
            }
        }
        Ok(())
    })
}

fn kept(db: &Db, sql: &str, since: i64) -> Result<Vec<Kept>> {
    let mut stmt = db.conn().prepare(sql)?;
    let rows = stmt.query_map([since], |r| {
        Ok(Kept { song: r.get(0)?, name: String::new(), size: r.get::<_, i64>(1)? as u64, at: r.get(2)? })
    })?;
    let mut out = rows.collect::<rusqlite::Result<Vec<_>>>()?;
    for kept in &mut out {
        kept.name = name_of(db, &kept.song)?;
    }
    Ok(out)
}

/// How many songs the storage has, and their bytes.
pub fn stored(db: &Db) -> Result<(usize, u64)> {
    let sql = "SELECT count(*), coalesce(sum(size), 0) FROM sync_music";
    Ok(db.conn().query_row(sql, [], |r| Ok((r.get::<_, i64>(0)? as usize, r.get::<_, i64>(1)? as u64)))?)
}

/// The songs that can still come back, the latest first.
pub fn in_bin(db: &Db) -> Result<Vec<Kept>> {
    let sql = "SELECT song_id, size, updated_at FROM sync_bin
               WHERE NOT is_over AND recipe IS NOT NULL AND updated_at > ?1 ORDER BY updated_at DESC, song_id";
    kept(db, sql, now_ms() - KEPT_FOR)
}

/// The songs that are in the storage and on no device. Nobody but the user can say whether they are to
/// go: a disk may have died.
pub fn on_no_device(db: &Db) -> Result<Vec<Kept>> {
    let sql = "SELECT m.song_id, m.size, m.updated_at FROM sync_music m
               WHERE m.updated_at > ?1
                 AND NOT EXISTS (SELECT 1 FROM track_variants v WHERE v.song_id = m.song_id AND v.present = 1)
                 AND m.song_id NOT IN (SELECT substr(key, 1, 26) FROM sync_known WHERE kind = 'have' AND NOT gone)
               ORDER BY m.updated_at DESC, m.song_id";
    kept(db, sql, i64::MIN)
}

/// The pieces songs are made of: those that can be wanted, and those of songs that are gone for good.
fn spoken_of(db: &Db) -> Result<(HashSet<String>, HashSet<String>)> {
    let (mut alive, mut dead) = (HashSet::new(), HashSet::new());
    let mut stmt = db.conn().prepare(
        "SELECT recipe, 1 FROM sync_music
         UNION ALL SELECT recipe, NOT is_over AND updated_at > ?1 FROM sync_bin WHERE recipe IS NOT NULL",
    )?;
    let rows = stmt.query_map([now_ms() - KEPT_FOR], |r| Ok((r.get::<_, String>(0)?, r.get::<_, bool>(1)?)))?;
    for row in rows {
        let (recipe, is_alive) = row?;
        let recipe: Recipe = serde_json::from_str(&recipe).map_err(crate::Error::from)?;
        let of = if is_alive { &mut alive } else { &mut dead };
        of.extend(recipe.parts.into_iter().map(|part| part.0));
    }
    Ok((alive, dead))
}

/// Takes away the pieces nobody needs; how many went. The facts of the storage have been read a
/// moment ago.
pub fn clean(library: Library, storage: &mut dyn Pieces) -> Result<usize> {
    let there = storage.there()?;
    let (mut alive, mut dead, mut is_read) = (HashSet::new(), HashSet::new(), false);
    library(&mut |db| {
        (alive, dead) = spoken_of(db)?;
        is_read = db.meta(WAITING)?.is_none_or(|n| n == "0");
        Ok(())
    })?;
    // Something in the storage was not understood: it may speak of any of them.
    if !is_read {
        return Ok(0);
    }
    dead.retain(|piece| !alive.contains(piece));
    let nobodys = there.keys().filter(|piece| !alive.contains(*piece) && !dead.contains(*piece)).count();
    let is_rubbish = nobodys * TOO_MANY <= there.len();
    let quiet = now_ms() - QUIET_FOR;
    let goes =
        |piece: &str, put_at: i64| dead.contains(piece) || is_rubbish && put_at < quiet && !alive.contains(piece);
    storage.drop(&goes, "What nobody needs is gone")
}

/// The songs whose pieces are not all in the storage, though it says they are.
pub fn lacking(library: Library, storage: &mut dyn Pieces) -> Result<HashSet<String>> {
    let there = storage.there()?;
    let mut lacking = HashSet::new();
    library(&mut |db| {
        let mut stmt = db.conn().prepare("SELECT song_id, recipe FROM sync_music")?;
        for row in stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))? {
            let (song, recipe) = row?;
            let recipe: Recipe = serde_json::from_str(&recipe).map_err(crate::Error::from)?;
            if !recipe.parts.iter().all(|part| there.contains_key(&part.0)) {
                lacking.insert(song);
            }
        }
        Ok(())
    })?;
    Ok(lacking)
}
