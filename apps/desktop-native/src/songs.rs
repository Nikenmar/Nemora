//! A song as a line of a list, and how lists of them are read.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;

use gpui_kit::SharedString;
use nemora_app::player::ReverbSize;
use nemora_app::songs::{month_start, song_scope, song_sort};
use nemora_app::sound::{Sound, song_of, version_tag};
use nemora_core::library::{self, SongRow, SongSort};
use nemora_shell::view::{row_view_id, version_of};

use crate::data::clock;
use crate::shelf::Reader;
use crate::things::CARD_THUMB;

/// The thumbnail the rows use (`covers.rs`, `THUMB_SIZES`).
pub const ROW_THUMB: u32 = 128;

/// One row of a list, with its words ready to be drawn.
#[derive(Debug, Clone, PartialEq)]
pub struct SongItem {
    /// The id the player and its queue know the row by.
    pub id: SharedString,
    pub title: SharedString,
    /// A name is the artist's id too.
    pub artists: Vec<SharedString>,
    /// The name is the album's id too.
    pub album: Option<SharedString>,
    pub year: SharedString,
    pub track: Option<i64>,
    pub duration_ms: i64,
    pub duration: SharedString,
    pub cover: Option<PathBuf>,
    pub path: Option<PathBuf>,
    pub is_liked: bool,
    /// The user asked never to play it: it stays in the list and out of the queue.
    pub is_blocked: bool,
    /// A version of a song: its name and sound, which the title does not tell.
    pub version: Option<(String, Sound)>,
}

impl SongItem {
    pub fn of(row: &SongRow, reader: &Reader) -> Self {
        Self::with_cover(row, reader, ROW_THUMB)
    }

    /// The row with a large cover: for its own page, or for a card.
    pub fn large(row: &SongRow, reader: &Reader) -> Self {
        Self::with_cover(row, reader, CARD_THUMB)
    }

    /// The row with its cover as large as this thumbnail of the store.
    fn with_cover(row: &SongRow, reader: &Reader, thumb: u32) -> Self {
        let version = row.version.as_ref().map(|version| {
            let sound = Sound {
                semitones: version.semitones,
                keep_pitch: version.keep_pitch,
                reverb: version.reverb,
                size: ReverbSize::named(&version.size),
            };
            (version.name.clone(), sound)
        });
        Self {
            id: row_view_id(row).into(),
            title: row.title.clone().into(),
            artists: row.artists.iter().map(SharedString::from).collect(),
            album: row.album.clone().map(SharedString::from),
            year: row.year.map(|year| year.to_string()).unwrap_or_default().into(),
            track: row.track_no,
            duration_ms: row.duration_ms,
            duration: clock(row.duration_ms).into(),
            cover: reader.cover(row.cover_hash.as_deref(), thumb),
            path: row.path.as_ref().map(PathBuf::from),
            is_liked: row.is_favorite,
            is_blocked: row.is_blacklisted,
            version,
        }
    }

    /// What tells a version from its song ("Slowed").
    pub fn version_tag(&self) -> Option<String> {
        self.version.as_ref().map(|(name, sound)| version_tag(name, sound))
    }
}

/// The core's order for a name of the view's, plays of a month counted from its first day here.
pub fn order(sort: &str) -> SongSort {
    song_sort(Some(sort), &month_start(&nemora_shell::clock::local_day()))
}

/// Every song of the library under a filter and in an order, both by the view's names.
pub fn all(reader: &Reader, filter: &str, sort: &str) -> Result<Vec<SongItem>, String> {
    Ok(read(reader, filter, sort, i64::MAX)?.iter().map(|row| SongItem::of(row, reader)).collect())
}

/// The first `most` songs of the library in an order, for a shelf: their covers are large.
pub fn first(reader: &Reader, sort: &str, most: usize) -> Result<Vec<SongItem>, String> {
    Ok(read(reader, "notSelected", sort, most as i64)?.iter().map(|row| SongItem::large(row, reader)).collect())
}

fn read(reader: &Reader, filter: &str, sort: &str, most: i64) -> Result<Vec<SongRow>, String> {
    let scope = song_scope(Some(filter), None);
    Ok(reader.db(|db| library::songs(db, &scope, &order(sort), 0, most))?.rows)
}

/// The rows with these ids, in this order.
pub fn by_ids(reader: &Reader, ids: &[String]) -> Result<Vec<SongItem>, String> {
    let rows = reader.db(|db| nemora_shell::commands::rows_for(db, ids))?;
    Ok(rows.iter().map(|row| SongItem::of(row, reader)).collect())
}

/// The rows of a queue, each with its place in it; a song that is gone has none, and one that is there
/// twice has two.
pub fn of_queue(reader: &Reader, ids: &[String]) -> Result<Vec<(usize, SongItem)>, String> {
    let mut seen = HashSet::new();
    let once: Vec<String> = ids.iter().filter(|id| seen.insert(id.as_str())).cloned().collect();
    let songs = by_ids(reader, &once)?;
    let by_id: HashMap<&str, &SongItem> = songs.iter().map(|song| (song.id.as_ref(), song)).collect();
    // A file of a song that is the only one left is known by the song's own id.
    let by_song: HashMap<&str, &SongItem> =
        songs.iter().filter(|song| song.version.is_none()).map(|song| (song_of(&song.id), song)).collect();
    let find = |id: &String| {
        let of_song = || version_of(id).is_none().then(|| by_song.get(song_of(id))).flatten();
        by_id.get(id.as_str()).or_else(of_song).map(|song| SongItem::clone(song))
    };
    Ok(ids.iter().enumerate().filter_map(|(at, id)| Some((at, find(id)?))).collect())
}

/// The order a playlist's songs were added in, the view's name of it.
pub const ADDED_ORDER: &str = "addedOrder";

/// The rows with these ids under a filter and in an order, both by the view's names.
pub fn arranged(reader: &Reader, ids: &[String], filter: &str, sort: &str) -> Result<Vec<SongItem>, String> {
    Ok(sorted(reader, ids, filter, sort)?.iter().map(|row| SongItem::of(row, reader)).collect())
}

/// The first songs with these ids in an order, for a shelf: their covers are large.
pub fn shelf(reader: &Reader, ids: &[String], sort: &str, most: usize) -> Result<Vec<SongItem>, String> {
    let rows = sorted(reader, ids, "notSelected", sort)?;
    Ok(rows.iter().take(most).map(|row| SongItem::large(row, reader)).collect())
}

fn sorted(reader: &Reader, ids: &[String], filter: &str, sort: &str) -> Result<Vec<SongRow>, String> {
    let mut rows = reader.db(|db| nemora_shell::commands::rows_for(db, ids))?;
    nemora_shell::commands::keep_by_scope(&mut rows, &song_scope(Some(filter), None));
    if sort != ADDED_ORDER {
        nemora_shell::commands::sort_rows(&mut rows, &order(sort));
    }
    Ok(rows)
}

/// What plays from a list: the songs that are not blocked.
pub fn playable(songs: &[SongItem]) -> Vec<String> {
    songs.iter().filter(|song| !song.is_blocked).map(|song| song.id.to_string()).collect()
}
