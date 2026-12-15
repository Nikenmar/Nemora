//! Searching the library: what a search finds, as the pages show it, and the searches that are kept.

use std::path::PathBuf;

use gpui_kit::App;
use nemora_app::user_data;
use nemora_core::library::{self, SongRow};
use nemora_core::lyrics_index;
use nemora_core::search::{Filter, Results, search};
use nemora_shell::Host;
use nemora_shell::view::key_view_id;

use crate::parts::Parts;
use crate::selection::Kind;
use crate::shelf::Reader;
use crate::songs::{self, SongItem};
use crate::things::{self, CARD_THUMB, Thing};

/// The kinds of things that are gathered from songs, in the order their results are shown in.
pub const GATHERED: [Kind; 4] = [Kind::Artists, Kind::Albums, Kind::Playlists, Kind::Genres];
/// The results of a kind that are shown before all of them are asked for: songs, and cards, of which
/// the widest window has no room for more in a line.
pub const FIRST_SONGS: usize = 5;
const FIRST_CARDS: usize = 24;
/// The songs found by their lyrics.
const FIRST_LINES: usize = 6;

/// The first results of a kind, and how many there are.
#[derive(Debug, Clone, PartialEq)]
pub struct Group<T> {
    pub first: Vec<T>,
    pub total: usize,
}

impl<T> Default for Group<T> {
    fn default() -> Self {
        Self { first: Vec::new(), total: 0 }
    }
}

/// A line of a song's lyrics that has the words searched for.
#[derive(Debug, Clone, PartialEq)]
pub struct Line {
    pub song: SongItem,
    /// When it is sung, in seconds; none when the lyrics do not tell.
    pub start: Option<f64>,
    pub text: String,
    pub before: Option<String>,
    pub after: Option<String>,
}

/// What a search finds.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Found {
    pub songs: Group<SongItem>,
    /// The cover of the first of them, larger than that of a row.
    pub cover: Option<PathBuf>,
    pub lines: Vec<Line>,
    /// Of each kind of [`GATHERED`].
    pub things: [Group<Thing>; 4],
    /// The spelling the best of the songs has, when they matched with mistakes only.
    pub did_you_mean: Option<String>,
    /// Searches that would find something, when this one does not.
    pub suggestions: Vec<String>,
}

impl Found {
    pub fn is_empty(&self) -> bool {
        self.songs.total == 0 && self.lines.is_empty() && self.things.iter().all(|group| group.total == 0)
    }
}

/// The view's name of a kind of results.
pub fn filter_name(kind: Option<Kind>) -> &'static str {
    match kind {
        Some(Kind::Songs) => "Songs",
        Some(Kind::Artists) => "Artists",
        Some(Kind::Albums) => "Albums",
        Some(Kind::Playlists) => "Playlists",
        Some(Kind::Genres) => "Genres",
        _ => "All",
    }
}

/// The kind with this name of the view's; none for all of them.
pub fn filter_named(name: &str) -> Option<Kind> {
    GATHERED.into_iter().chain([Kind::Songs]).find(|kind| filter_name(Some(*kind)) == name)
}

fn filter(kind: Option<Kind>) -> Filter {
    match kind {
        Some(Kind::Songs) => Filter::Songs,
        Some(Kind::Artists) => Filter::Artists,
        Some(Kind::Albums) => Filter::Albums,
        Some(Kind::Playlists) => Filter::Playlists,
        Some(Kind::Genres) => Filter::Genres,
        _ => Filter::All,
    }
}

/// The ids of a kind among the results.
fn ids(results: &Results, kind: Kind) -> &[String] {
    match kind {
        Kind::Artists => &results.artists,
        Kind::Albums => &results.albums,
        Kind::Playlists => &results.playlists,
        Kind::Genres => &results.genres,
        _ => &results.songs,
    }
}

/// The songs with these numbers of the core's, in this order.
fn rows(reader: &Reader, numbers: &[String]) -> Result<Vec<SongRow>, String> {
    let numbers: Vec<i64> = numbers.iter().filter_map(|number| number.parse().ok()).collect();
    reader.db(|db| library::rows_by_id(db, &numbers))
}

/// The first results of every kind, or of one.
pub fn find(reader: &Reader, query: &str, kind: Option<Kind>) -> Result<Found, String> {
    let results = search(&*reader.corpus()?, filter(kind), query);
    let rows = rows(reader, &results.songs[..results.songs.len().min(FIRST_SONGS)])?;
    let cover = rows.first().and_then(|row| reader.cover(row.cover_hash.as_deref(), CARD_THUMB));
    let first = rows.iter().map(|row| SongItem::of(row, reader)).collect();
    let songs = Group { first, total: results.songs.len() };
    let mut groups: [Group<Thing>; 4] = Default::default();
    for (group, kind) in groups.iter_mut().zip(GATHERED) {
        let ids = ids(&results, kind);
        let first = things::by_ids(reader, kind, &ids[..ids.len().min(FIRST_CARDS)])?;
        *group = Group { first, total: ids.len() };
    }
    let lines = if matches!(kind, None | Some(Kind::Songs)) { lines(reader, query)? } else { Vec::new() };
    let Results { did_you_mean, suggestions, .. } = results;
    Ok(Found { songs, cover, lines, things: groups, did_you_mean, suggestions })
}

/// The songs with a line that has these words.
fn lines(reader: &Reader, query: &str) -> Result<Vec<Line>, String> {
    let hits = reader.db(|db| lyrics_index::search(db, query.trim(), FIRST_LINES))?;
    let ids: Vec<String> = hits.iter().map(|hit| hit.song_id.clone()).collect();
    let songs = if ids.is_empty() { Vec::new() } else { songs::by_ids(reader, &ids)? };
    let song_of = |id: &str| songs.iter().find(|song| song.id.split(':').next() == Some(id)).cloned();
    let lines = hits.into_iter().filter_map(|hit| {
        let song = song_of(&hit.song_id)?;
        Some(Line { song, start: hit.start, text: hit.text, before: hit.before, after: hit.after })
    });
    Ok(lines.collect())
}

/// Every song found.
pub fn all_songs(reader: &Reader, query: &str) -> Result<Vec<SongItem>, String> {
    let rows = rows(reader, &search(&*reader.corpus()?, Filter::Songs, query).songs)?;
    Ok(rows.iter().map(|row| SongItem::of(row, reader)).collect())
}

/// Every one found of a kind that is gathered from songs.
pub fn all_things(reader: &Reader, query: &str, kind: Kind) -> Result<Vec<Thing>, String> {
    things::by_ids(reader, kind, ids(&search(&*reader.corpus()?, filter(Some(kind)), query), kind))
}

/// What plays from all the songs found.
pub fn playable(reader: &Reader, query: &str) -> Result<Vec<String>, String> {
    let found = search(&*reader.corpus()?, Filter::Songs, query).songs;
    let numbers: Vec<i64> = found.iter().filter_map(|number| number.parse().ok()).collect();
    let keys = reader.db(|db| library::keys_by_id(db, &numbers))?;
    Ok(keys.iter().filter(|key| !key.is_blacklisted).map(key_view_id).collect())
}

/// What was searched for, the latest first.
pub fn recent(reader: &Reader) -> Result<Vec<String>, String> {
    reader.db(user_data::recent_searches)
}

/// Puts a search before the others that are kept.
pub fn remember(query: String, parts: &Parts, cx: &App) {
    let keep = move |host: &nemora_shell::native::Native| {
        host.app().write_quiet(|db| user_data::remember_search(db, &query)).map_err(|error| error.to_string())
    };
    parts.work("keep a search", cx, keep, |_, _, _| {});
}

/// Forgets a search, or all of them, then does `then`.
pub fn forget(query: Option<String>, parts: &Parts, cx: &App, then: impl FnOnce(&mut App) + 'static) {
    let forget = move |host: &nemora_shell::native::Native| {
        let forget = |db: &mut nemora_core::db::Db| user_data::forget_search(db, query.as_deref());
        host.app().write_quiet(forget).map_err(|error| error.to_string())
    };
    parts.work("forget searches", cx, forget, |_, _, cx| then(cx));
}
