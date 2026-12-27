//! How the music of this device and of the storage stand to each other, song by song.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};

use super::pieces::{Recipe, outline};
use super::{Library, Watch};
use crate::db::{Db, now_ms};
use crate::sync::record::{FileIs, Stamp};
use crate::sync::{Result, SyncError};

/// So many files are looked at before the library is asked again.
const AT_ONCE: usize = 200;

/// The file of a song on this device.
#[derive(Debug, Clone, PartialEq)]
pub struct Mine {
    pub song: String,
    /// "Artist - Title", for people.
    pub name: String,
    pub file: PathBuf,
    /// Inside its music folder, with `/`; where the storage knows the song already, as it is there.
    pub(super) path: String,
    pub size: u64,
    /// The storage has no file of this song at all, and not only one with other tags.
    pub is_new: bool,
    pub(super) mtime: i64,
}

impl Mine {
    /// About how much of it is new to the storage: other tags are next to nothing.
    pub fn new_len(&self) -> u64 {
        if self.is_new { self.size } else { 0 }
    }
}

/// A song whose file is in the storage and not here.
#[derive(Debug, Clone, PartialEq)]
pub struct Away {
    pub song: String,
    pub size: u64,
}

/// Every song that has a file on one of the two sides is in one of these.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Standing {
    pub same: usize,
    /// New ones and those whose tags were changed here: the favorites first, then the newest.
    pub to_send: Vec<Mine>,
    /// Their tags were changed on another device.
    pub to_change: Vec<Mine>,
    /// Two files of one song that have never been the same: nobody can say whose tags are better.
    pub different: Vec<Mine>,
    pub away: Vec<Away>,
    /// Every file of songs that were deleted on another device for all of them.
    pub to_delete: Vec<Mine>,
}

/// What a device wants of the storage's music.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Wish {
    #[default]
    Nothing,
    All,
    /// The favorites, and the songs of these playlists.
    Some {
        favorites: bool,
        playlists: Vec<String>,
    },
}

/// Keeps what the storage has of a song. What this device had agreed to stays as it was.
pub(crate) fn keep(conn: &Connection, song: &str, is: &FileIs, stamp: &Stamp) -> crate::Result<()> {
    conn.prepare_cached(
        "INSERT INTO sync_music (song_id, path, recipe, size, outline, updated_at, updated_by)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
         ON CONFLICT(song_id) DO UPDATE SET path = excluded.path, recipe = excluded.recipe, size = excluded.size,
           outline = excluded.outline, updated_at = excluded.updated_at, updated_by = excluded.updated_by",
    )?
    .execute(params![
        song,
        is.path,
        serde_json::to_string(&is.recipe)?,
        is.recipe.size as i64,
        is.recipe.outline(),
        stamp.at,
        stamp.by
    ])?;
    super::bin::out_of(conn, song)?;
    Ok(())
}

/// The recipe of a song and the path it had where it came from.
pub(super) fn recipe_of(db: &Db, song: &str) -> crate::Result<Option<(String, Recipe)>> {
    let found: Option<(String, String)> = db
        .conn()
        .query_row("SELECT path, recipe FROM sync_music WHERE song_id = ?1", [song], |r| Ok((r.get(0)?, r.get(1)?)))
        .optional()?;
    found.map(|(path, recipe)| Ok((path, serde_json::from_str(&recipe)?))).transpose()
}

/// Whether the file is still the one the library knows, by its size and time as the scan takes them.
pub(super) fn is_as_scanned(file: &Path, size: u64, mtime: i64) -> bool {
    let Ok(meta) = std::fs::metadata(file) else { return false };
    let at = meta.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok());
    meta.len() == size && at.map_or(0, |at| at.as_millis() as i64) == mtime
}

/// Looks at the files that are new or have changed since they were last looked at.
pub fn look_at_files(library: Library, watch: Watch) -> Result<()> {
    let mut failed: HashSet<String> = HashSet::new();
    loop {
        let mut files: Vec<(String, u64, i64)> = Vec::new();
        library(&mut |db| {
            let mut stmt = db.conn().prepare(
                "SELECT l.uri, l.size, l.mtime FROM locations l LEFT JOIN sync_outlines o USING (uri)
                 WHERE l.missing_since IS NULL AND (o.uri IS NULL OR o.size <> l.size OR o.mtime <> l.mtime)
                 ORDER BY l.location_id",
            )?;
            let all = stmt.query_map([], |r| Ok((r.get(0)?, r.get::<_, i64>(1)? as u64, r.get(2)?)))?;
            files = all.collect::<rusqlite::Result<_>>()?;
            Ok(())
        })?;
        files.retain(|(uri, ..)| !failed.contains(uri));
        files.truncate(AT_ONCE);
        if files.is_empty() {
            break;
        }
        let mut found = Vec::new();
        for (uri, size, mtime) in files {
            if !watch(0) {
                return Err(SyncError::Stopped);
            }
            match outline(Path::new(&uri)) {
                Ok(outline) if is_as_scanned(Path::new(&uri), size, mtime) => found.push((uri, size, mtime, outline)),
                // It is being written, or the next scan will find it gone.
                _ => drop(failed.insert(uri)),
            }
        }
        library(&mut |db| {
            db.with_write_tx_in(|db| {
                let mut insert = db.conn().prepare_cached(
                    "INSERT INTO sync_outlines (uri, size, mtime, outline) VALUES (?1, ?2, ?3, ?4)
                     ON CONFLICT(uri) DO UPDATE SET size = excluded.size, mtime = excluded.mtime,
                       outline = excluded.outline",
                )?;
                for (uri, size, mtime, outline) in &found {
                    insert.execute(params![uri, *size as i64, mtime, outline])?;
                }
                Ok(())
            })
        })?;
    }
    library(&mut |db| {
        db.conn().execute("DELETE FROM sync_outlines WHERE uri NOT IN (SELECT uri FROM locations)", [])?;
        Ok(())
    })
}

/// The song's file inside its music folder, as every system writes a path.
fn inside(uri: &str, folder: Option<&str>) -> String {
    let path = Path::new(uri);
    let inner = folder.and_then(|folder| path.strip_prefix(folder).ok()).or_else(|| path.file_name().map(Path::new));
    let steps = inner.unwrap_or(path).components().map(|step| step.as_os_str().to_string_lossy().into_owned());
    steps.collect::<Vec<_>>().join("/")
}

/// Weighs the two sides against each other; [`look_at_files`] comes first. Songs in `lacking` are not
/// whole in the storage: who has them sends them again.
pub fn standing(db: &mut Db, lacking: &HashSet<String>) -> Result<Standing> {
    db.with_write_tx_in(|db| weigh(db.conn(), lacking))
}

fn weigh(conn: &Connection, lacking: &HashSet<String>) -> Result<Standing> {
    struct There {
        path: String,
        size: u64,
        outline: String,
        at: i64,
        agreed: Option<String>,
    }
    let mut there: HashMap<String, There> = {
        let mut stmt = conn.prepare("SELECT song_id, size, outline, updated_at, agreed, path FROM sync_music")?;
        let rows = stmt.query_map([], |r| {
            let size = r.get::<_, i64>(1)? as u64;
            Ok((r.get(0)?, There { path: r.get(5)?, size, outline: r.get(2)?, at: r.get(3)?, agreed: r.get(4)? }))
        })?;
        rows.collect::<rusqlite::Result<_>>()?
    };
    let mut stmt = conn.prepare(
        "SELECT v.song_id, v.title,
                (SELECT group_concat(name, ', ') FROM (SELECT name FROM variant_artists a
                   WHERE a.variant_id = v.variant_id AND a.role = 'artist' ORDER BY a.position)),
                l.uri, f.uri, l.size, l.mtime, o.outline
         FROM locations l JOIN track_variants v USING (variant_id) JOIN tracks t USING (song_id)
           LEFT JOIN folders f ON f.folder_id = l.folder_id
           LEFT JOIN favorites h ON h.song_id = v.song_id
           LEFT JOIN sync_outlines o ON o.uri = l.uri AND o.size = l.size AND o.mtime = l.mtime
         WHERE l.missing_since IS NULL
         ORDER BY ifnull(h.value, 0) DESC, t.first_seen_at DESC, v.song_id, l.location_id",
    )?;
    let files = stmt.query_map([], |r| {
        let (title, artists): (String, Option<String>) = (r.get(1)?, r.get(2)?);
        let (uri, folder): (String, Option<String>) = (r.get(3)?, r.get(4)?);
        let mine = Mine {
            song: r.get(0)?,
            name: named(title, artists),
            path: inside(&uri, folder.as_deref()),
            file: uri.into(),
            size: r.get::<_, i64>(5)? as u64,
            is_new: false,
            mtime: r.get(6)?,
        };
        Ok((mine, r.get::<_, Option<String>>(7)?))
    })?;
    let mut files: Vec<(Mine, Option<String>)> = files.collect::<rusqlite::Result<_>>()?;

    let mut out = Standing::default();
    let deleted = super::bin::to_delete(conn, &files)?;
    files.retain(|(mine, _)| match deleted.contains(&mine.song) {
        true => {
            out.to_delete.push(mine.clone());
            false
        }
        false => true,
    });
    // A song may have several files here; one that is as in the storage speaks for them all.
    let same: HashSet<String> = files
        .iter()
        .filter(|(mine, _)| !lacking.contains(&mine.song))
        .filter(|(mine, outline)| there.get(&mine.song).is_some_and(|t| outline.as_ref() == Some(&t.outline)))
        .map(|(mine, _)| mine.song.clone())
        .collect();
    let mut agree =
        conn.prepare("UPDATE sync_music SET agreed = outline WHERE song_id = ?1 AND agreed IS NOT outline")?;
    for song in &same {
        agree.execute([song])?;
    }
    out.same = same.len();
    let mut seen = same;
    for (mut mine, outline) in files {
        // A file nobody could look at is left alone until somebody can.
        let Some(outline) = outline else {
            if !seen.contains(&mine.song) {
                there.remove(&mine.song);
            }
            continue;
        };
        if !seen.insert(mine.song.clone()) {
            continue;
        }
        let Some(t) = there.get(&mine.song) else {
            mine.is_new = true;
            out.to_send.push(mine);
            continue;
        };
        // Other tags do not move it to where it happens to lie here.
        mine.path.clone_from(&t.path);
        mine.is_new = lacking.contains(&mine.song);
        match &t.agreed {
            _ if mine.is_new && outline == t.outline => out.to_send.push(mine),
            None => out.different.push(mine),
            Some(agreed) if *agreed == t.outline => out.to_send.push(mine),
            Some(agreed) if *agreed == outline => out.to_change.push(mine),
            // Both were changed: the later one is right.
            Some(_) if mine.mtime > t.at => out.to_send.push(mine),
            Some(_) => out.to_change.push(mine),
        }
    }
    there.retain(|song, _| !seen.contains(song));
    let mut stmt = conn.prepare(
        "SELECT m.song_id FROM sync_music m JOIN tracks t USING (song_id) LEFT JOIN favorites h USING (song_id)
         ORDER BY ifnull(h.value, 0) DESC, t.first_seen_at DESC, m.song_id",
    )?;
    for song in stmt.query_map([], |r| r.get::<_, String>(0))? {
        let song = song?;
        if let Some(t) = there.get(&song) {
            out.away.push(Away { size: t.size, song });
        }
    }
    Ok(out)
}

/// Which of the songs that are away this device wants. A song that was here after the wish was made
/// and is gone was deleted by its owner: it does not come back by itself. One that was in the bin and
/// was taken out comes back to where it was, whatever is wished.
pub fn wanted(db: &Db, away: Vec<Away>, wish: &Wish, since: i64) -> Result<Vec<Away>> {
    let songs = |sql: &str, param: &dyn rusqlite::ToSql| -> Result<HashSet<String>> {
        let mut stmt = db.conn().prepare(sql)?;
        Ok(stmt.query_map([param], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?)
    };
    let wanted = match wish {
        Wish::Nothing => Some(HashSet::new()),
        Wish::All => None,
        Wish::Some { favorites, playlists } => {
            let mut some = songs("SELECT song_id FROM favorites WHERE value = 1 AND ?1", favorites)?;
            for playlist in playlists {
                some.extend(songs(
                    "SELECT i.song_id FROM playlist_items i JOIN playlists p USING (playlist_id)
                     WHERE i.playlist_id = ?1 AND i.song_id IS NOT NULL AND p.deleted_at IS NULL",
                    playlist,
                )?);
            }
            Some(some)
        }
    };
    let mut deleted = songs(
        "SELECT v.song_id FROM locations l JOIN track_variants v USING (variant_id) WHERE l.missing_since > ?1",
        &since,
    )?;
    deleted.extend(songs(
        "SELECT substr(key, 1, 26) FROM sync_known
         WHERE kind = 'have' AND gone AND at > ?1 AND by = (SELECT value FROM meta WHERE key = 'device_id')",
        &since,
    )?);
    let back = songs(
        "SELECT m.song_id FROM sync_music m WHERE m.back_at > ?1 AND NOT EXISTS (
           SELECT 1 FROM locations l JOIN track_variants v USING (variant_id)
           WHERE v.song_id = m.song_id AND l.missing_since > m.back_at)",
        &0,
    )?;
    let is_wished = |song: &str| wanted.as_ref().is_none_or(|w| w.contains(song)) && !deleted.contains(song);
    let is_wanted = |away: &Away| back.contains(&away.song) || is_wished(&away.song);
    Ok(away.into_iter().filter(is_wanted).collect())
}

/// The songs whose file the storage has, or another device. One that is in neither is nowhere: only
/// what was known of it is left.
pub fn somewhere_else(db: &Db) -> crate::Result<HashSet<String>> {
    let mut stmt = db.conn().prepare(
        "SELECT song_id FROM sync_music
         UNION SELECT substr(key, 1, 26) FROM sync_known WHERE kind = 'have' AND NOT gone AND substr(key, 28) <> ?1",
    )?;
    let songs = stmt.query_map([db.device_id()?], |r| r.get(0))?;
    Ok(songs.collect::<rusqlite::Result<_>>()?)
}

/// The user's word on songs whose two files were never the same: those of this device go out, or the
/// others' tags come here. From then on they are [`Standing::to_send`] or [`Standing::to_change`].
pub fn settle(db: &mut Db, songs: &[Mine], is_mine: bool) -> Result<()> {
    let sql = match is_mine {
        true => "UPDATE sync_music SET agreed = outline WHERE song_id = ?1 AND ?2 <> ''",
        false => "UPDATE sync_music SET agreed = (SELECT outline FROM sync_outlines WHERE uri = ?2) WHERE song_id = ?1",
    };
    db.with_write_tx_in(|db| {
        let mut agree = db.conn().prepare(sql)?;
        for mine in songs {
            agree.execute(params![mine.song, mine.file.to_string_lossy()])?;
        }
        Ok(())
    })
}

/// "Artist - Title" of a song, as it was told by whoever has it.
pub fn name_of(db: &Db, song: &str) -> Result<String> {
    let found: Option<(String, Option<String>)> = db
        .conn()
        .query_row(
            "SELECT v.title, (SELECT group_concat(name, ', ') FROM (SELECT name FROM variant_artists a
                WHERE a.variant_id = v.variant_id AND a.role = 'artist' ORDER BY a.position))
             FROM track_variants v WHERE v.song_id = ?1 ORDER BY v.present DESC, v.variant_id LIMIT 1",
            [song],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    Ok(found.map_or_else(|| song.to_owned(), |(title, artists)| named(title, artists)))
}

fn named(title: String, artists: Option<String>) -> String {
    match artists.filter(|a| !a.is_empty()) {
        Some(artists) => format!("{artists} - {title}"),
        None => title,
    }
}

/// Notes that the storage has the file of a song now, as it was sent from here. Whatever was known of
/// it before is older, also when this device's clock is behind.
pub(crate) fn note_sent(db: &Db, song: &str, is: &FileIs) -> crate::Result<()> {
    let known: Option<i64> = db.conn().query_row(
        "SELECT max(at) FROM (SELECT updated_at AS at FROM sync_music WHERE song_id = ?1
           UNION ALL SELECT updated_at FROM sync_bin WHERE song_id = ?1
           UNION ALL SELECT at FROM sync_known WHERE kind = 'file' AND key = ?1)",
        [song],
        |r| r.get(0),
    )?;
    let stamp = Stamp { at: known.map_or(now_ms(), |at| now_ms().max(at + 1)), by: db.device_id()? };
    keep(db.conn(), song, is, &stamp)?;
    db.conn().execute("UPDATE sync_music SET agreed = outline WHERE song_id = ?1", [song])?;
    Ok(())
}
