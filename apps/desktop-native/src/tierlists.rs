//! Tierlists as the pages show them: their cards, and the songs one can be made of.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;

use gpui_kit::SharedString;
use nemora_app::events::Batch;
use nemora_app::sound::song_of;
use nemora_app::tierlist::{Source, Tierlist, track_key};
use nemora_core::library;
use nemora_shell::{commands, duels};

use crate::data::Mosaic;
use crate::folders;
use crate::selection::Kind;
use crate::shelf::Reader;
use crate::songs::SongItem;
use crate::things;

/// The covers a card looks for: as many as its mosaic has, and some to spare.
const COVERS: usize = 12;
/// The cards whose covers are made ready before a tierlist is opened: about as many as a window shows.
const FIRST: usize = 100;

/// A tierlist as its card shows it.
#[derive(Debug, Clone, PartialEq)]
pub struct Summary {
    pub id: SharedString,
    pub name: SharedString,
    /// How many playlists its songs come from.
    pub playlists: usize,
    /// How many songs stand in its tiers.
    pub ranked: usize,
    /// Of its best songs, then of those that wait; empty when there is one at most.
    pub covers: Vec<Option<PathBuf>>,
    /// Of the cards its page begins with.
    pub first: Vec<PathBuf>,
}

/// Every tierlist, in an order by the view's name.
pub fn all(reader: &Reader, sort: &str, covers: Mosaic) -> Result<Vec<Summary>, String> {
    let docs = reader.db(|db| duels::tierlist_docs(db, &[], Some(sort)))?;
    let lists = docs.into_iter().map(|doc| serde_json::from_value(doc).map_err(|error| error.to_string()));
    lists.map(|list| summary(reader, list?, covers)).collect()
}

fn summary(reader: &Reader, list: Tierlist, order: Mosaic) -> Result<Summary, String> {
    let ranked: Vec<String> = list.ranked().cloned().collect();
    // A song that left the library keeps its place unseen, so it is not counted.
    let there = reader.db(|db| library::primary_variants(db, &ranked))?;
    let mut best: Vec<String> = ranked.into_iter().filter(|id| there.contains_key(id)).collect();
    let count = best.len();
    if count < FIRST {
        let mut seen: HashSet<String> = best.iter().cloned().collect();
        let waiting = things::songs_of(reader, Kind::Playlists, &list.source_playlist_ids)?;
        best.extend(waiting.into_iter().filter(|id| seen.insert(id.clone())));
    }
    best.truncate(FIRST);
    let rows = reader.db(|db| commands::rows_for(db, &best))?;
    let first = rows.iter().filter_map(|row| SongItem::large(row, reader).cover).collect();
    best.truncate(COVERS);
    Ok(Summary {
        id: list.id.into(),
        name: list.name.into(),
        playlists: list.source_playlist_ids.len(),
        ranked: count,
        covers: if best.len() < 2 { Vec::new() } else { things::mosaic(reader, best, order)? },
        first,
    })
}

/// The tierlist with this id; none when it is gone.
pub fn by_id(reader: &Reader, id: &str) -> Result<Option<Tierlist>, String> {
    let docs = reader.db(|db| duels::tierlist_docs(db, &[id.to_owned()], None))?;
    docs.into_iter().next().map(serde_json::from_value).transpose().map_err(|error| error.to_string())
}

/// What a tierlist can be made of, with the songs to draw.
#[derive(Debug, Default)]
pub struct Stuff {
    pub source: Source,
    /// Those offered and those ranked, by the song's own id: a tierlist ranks songs, not their files
    /// and versions.
    pub songs: HashMap<String, SongItem>,
}

/// Reads the songs of the folders and the playlists of a tierlist, and those it has ranked already.
pub fn stuff(reader: &Reader, list: &Tierlist) -> Result<Stuff, String> {
    let mut offered = match list.source_folder_paths.as_slice() {
        [] => Vec::new(),
        folders => folders::songs_of(reader, folders)?,
    };
    // The folders go first: of two copies of a recording the folder's is the one that stays.
    offered.extend(things::songs_of(reader, Kind::Playlists, &list.source_playlist_ids)?);
    let mut seen = HashSet::new();
    let offered: Vec<String> =
        offered.iter().map(|id| song_of(id)).filter(|id| seen.insert(*id)).map(str::to_owned).collect();
    let ranked = list.ranked().filter(|id| !seen.contains(id.as_str()));
    let wanted: Vec<String> = offered.iter().chain(ranked).cloned().collect();
    let rows = reader.db(|db| commands::rows_for(db, &wanted))?;
    let key = |row: &library::SongRow| track_key(&row.title, row.artists.iter().map(String::as_str));
    let keys = rows.iter().map(|row| (row.song_id.clone(), key(row))).collect();
    let songs = rows.iter().map(|row| (row.song_id.clone(), SongItem::large(row, reader))).collect();
    Ok(Stuff { source: Source::new(offered, &keys), songs })
}

/// Whether the batch is about tierlists.
pub fn is_changed(batch: &Batch) -> bool {
    batch.kinds().iter().any(|kind| kind.starts_with("tierlists"))
}

/// Whether the batch is about the songs a tierlist is made of.
pub fn is_stuff_changed(batch: &Batch) -> bool {
    batch.songs_structural || batch.music_folders || batch.kinds().iter().any(|kind| kind.starts_with("playlists"))
}
