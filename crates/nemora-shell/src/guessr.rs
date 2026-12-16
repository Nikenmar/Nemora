//! Song Guessr: a random song from a pool to guess, and typo-tolerant search for the guess. The
//! rules are 1.1.9's (`songGuessr.ts`): songs of at least 15 s, not blacklisted; pools of at least
//! ten songs; a round avoids the songs already asked while ten others remain.
//!
//! The native window asks [`pools`], [`draw`] and [`search`]; the web view's commands are the same
//! answers as JSON.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use nemora_app::guessr::STORAGE_KEY;
use nemora_app::store::{self, NATIVE, Stamp};
use nemora_core::db::Db;
use nemora_core::library::{self, Group, NameSort, SongRow, SongScope, SongSort};
use nemora_core::search::fold::{Variant, normalize, query_variants, text_keys};
use nemora_core::search::romanize::{has_romanizable_script, romanize};
use nemora_core::search::score::score;
use serde_json::{Value, json};

use crate::app::App;
use crate::commands::{Res, fail, view};
use crate::view::{View, asset_url, view_id};

const MINIMUM_DURATION_MS: i64 = 15_000;
const MINIMUM_POOL: usize = 10;
const DEFAULT_SEARCH_LIMIT: usize = 8;
const MAX_SEARCH_PAGE: usize = 60;

struct Key {
    text: Vec<u16>,
    penalty: f64,
}

struct Entry {
    row: SongRow,
    title: Vec<Key>,
    artists: Vec<Vec<Key>>,
    combined: Vec<Key>,
}

/// The eligible songs (one row per song) and their search keys.
pub struct Index {
    entries: Vec<Entry>,
}

/// Where the songs of a round are from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PoolKind {
    Library,
    /// Those Smart Shuffle is least sure about.
    Unsure,
    Playlist,
    Genre,
    Artist,
    Album,
}

impl PoolKind {
    /// Those with an id of their own, in the order they are offered.
    const NAMED: [Self; 4] = [Self::Playlist, Self::Genre, Self::Artist, Self::Album];

    /// The view's name for it.
    pub fn key(self) -> &'static str {
        match self {
            Self::Library => "library",
            Self::Unsure => "unsure",
            Self::Playlist => "playlist",
            Self::Genre => "genre",
            Self::Artist => "artist",
            Self::Album => "album",
        }
    }

    fn of_key(key: &str) -> Option<Self> {
        [Self::Library, Self::Unsure].into_iter().chain(Self::NAMED).find(|kind| kind.key() == key)
    }
}

/// Songs enough for a round.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pool {
    pub kind: PoolKind,
    /// Of the playlist, the genre, the artist or the album.
    pub id: Option<String>,
    pub name: String,
    pub count: usize,
}

fn keys(value: &str) -> Vec<Key> {
    let romanized = has_romanizable_script(value).then(|| romanize(value)).flatten();
    text_keys(value, romanized.as_deref())
        .into_iter()
        .map(|v| Key { text: v.text.encode_utf16().collect(), penalty: v.penalty })
        .collect()
}

/// Reads the songs of the game.
pub fn build(db: &Db) -> nemora_core::Result<Index> {
    let page = library::songs(db, &SongScope::NotBlacklisted, &SongSort::TitleAsc, 0, i64::MAX)?;
    let entries = page
        .rows
        .into_iter()
        .filter(|r| r.is_primary && r.path.is_some() && r.duration_ms >= MINIMUM_DURATION_MS)
        .map(|row| {
            let combined = keys(
                &std::iter::once(row.title.clone()).chain(row.artists.iter().cloned()).collect::<Vec<_>>().join(" "),
            );
            Entry { title: keys(&row.title), artists: row.artists.iter().map(|a| keys(a)).collect(), combined, row }
        })
        .collect();
    Ok(Index { entries })
}

/// The songs of the game, as the application keeps them between the questions.
pub fn index(app: &App) -> Res<Arc<Index>> {
    app.derived("guessr", build).map_err(fail)
}

/// The id the view has of a song of the game.
pub fn id_of(row: &SongRow) -> String {
    view_id(&row.song_id, row.variant_id, row.is_primary)
}

fn entry_json(v: &View, r: &SongRow) -> Value {
    json!({
        "songId": id_of(r),
        "title": r.title,
        "artists": r.artists,
        "album": r.album,
        "duration": r.duration_ms as f64 / 1000.0,
        "path": r.path.as_deref().map(|p| asset_url(std::path::Path::new(p))),
        "artworkPaths": v.artwork(r.cover_hash.as_deref(), &v.defaults.song),
    })
}

/// Song ids of each pool of a type, keyed by pool id, with the pool's name.
fn pools_of(db: &Db, index: &Index, kind: PoolKind) -> nemora_core::Result<Vec<(String, String, HashSet<String>)>> {
    let eligible: HashSet<&str> = index.entries.iter().map(|e| e.row.song_id.as_str()).collect();
    let keep = |songs: Vec<String>| -> HashSet<String> {
        songs.into_iter().filter(|s| eligible.contains(s.as_str())).collect()
    };
    let mut out: Vec<(String, String, HashSet<String>)> = match kind {
        PoolKind::Playlist => {
            let mut lists = Vec::new();
            for p in nemora_core::playlists::list(db)? {
                let songs =
                    nemora_core::playlists::items(db, &p.id, false)?.into_iter().filter_map(|i| i.song_id).collect();
                lists.push((p.id, p.name, keep(songs)));
            }
            lists
        }
        PoolKind::Genre | PoolKind::Artist => {
            let group = if kind == PoolKind::Genre { Group::Genre } else { Group::Artist };
            library::members(db, group)?
                .into_iter()
                .map(|(name, members)| (name.clone(), name, keep(members.into_iter().map(|m| m.song_id).collect())))
                .collect()
        }
        PoolKind::Album => {
            let titles: HashMap<String, String> =
                library::albums(db, NameSort::NameAsc)?.into_iter().map(|a| (a.key, a.title)).collect();
            library::members(db, Group::Album)?
                .into_iter()
                .map(|(key, members)| {
                    let name = titles.get(&key).cloned().unwrap_or_default();
                    (key, name, keep(members.into_iter().map(|m| m.song_id).collect()))
                })
                .collect()
        }
        PoolKind::Library | PoolKind::Unsure => Vec::new(),
    };
    out.retain(|(_, name, songs)| songs.len() >= MINIMUM_POOL && !name.trim().is_empty());
    out.sort_by(|a, b| a.1.cmp(&b.1).then_with(|| a.0.cmp(&b.0)));
    Ok(out)
}

/// Every pool there is, the whole library first.
pub fn pools(db: &Db, index: &Index) -> nemora_core::Result<Vec<Pool>> {
    let unnamed = |kind: PoolKind, count| Pool { kind, id: None, name: kind.key().to_owned(), count };
    let mut pools = vec![unnamed(PoolKind::Library, index.entries.len())];
    // PLAN/15 G1: the songs Smart Shuffle is least sure about.
    let unsure = nemora_core::suggest::unsure_songs(db, UNSURE_POOL)?;
    if unsure.len() >= MINIMUM_POOL {
        pools.push(unnamed(PoolKind::Unsure, unsure.len()));
    }
    for kind in PoolKind::NAMED {
        let named = pools_of(db, index, kind)?;
        pools.extend(named.into_iter().map(|(id, name, songs)| Pool { kind, id: Some(id), name, count: songs.len() }));
    }
    Ok(pools)
}

pub fn guessr_pools(app: &App) -> Res<Vec<Value>> {
    let index = index(app)?;
    let pools = pools(&app.read(), &index).map_err(fail)?;
    let pool = |Pool { kind, id, name, count }| match id {
        Some(id) => json!({ "type": kind.key(), "id": id, "name": name, "count": count }),
        None => json!({ "type": kind.key(), "name": name, "count": count }),
    };
    Ok(pools.into_iter().map(pool).collect())
}

/// How many of the songs Smart Shuffle is least sure about make the "unsure" pool.
const UNSURE_POOL: usize = 150;

/// A song's favourite moments (PLAN/15 M2, G2): `[position_ms, times]`, the most visited first.
pub async fn song_moments(app: &App, song_id: String) -> Res<Vec<(i64, i64)>> {
    let song = crate::view::parse_view_id(&song_id).0.to_owned();
    nemora_core::plays::moments(&app.read(), &song).map_err(fail)
}

/// Remembers a finished round about one song (PLAN/15 D2): `attempts` is the attempt that found
/// it, none when the round ran out.
pub async fn guessr_record(app: &App, song_id: String, attempts: Option<u8>, pool_kind: Option<String>) -> Res<()> {
    record(app, &song_id, attempts, pool_kind.as_deref())
}

/// [`guessr_record`] for a caller that can wait.
pub fn record(app: &App, song_id: &str, attempts: Option<u8>, pool_kind: Option<&str>) -> Res<()> {
    let song = crate::view::parse_view_id(song_id).0;
    app.write(|db| nemora_core::guessr::record_round(db, song, attempts, false, pool_kind)).map_err(fail)
}

/// Keeps the saved game (`nemora_app::guessr::State`) beside the view's other keys. `saved` is asked
/// once nothing else writes, so of two that write at once the later one has the last word.
pub fn keep(app: &App, saved: impl FnOnce() -> String) -> Res<()> {
    let stamp = Stamp { now: nemora_core::time::now_ms() as f64, lib_rev: app.revision(), by: NATIVE };
    app.write_quiet(|db| store::write(db, &HashMap::from([(STORAGE_KEY.to_owned(), saved())]), stamp))
        .map(drop)
        .map_err(fail)
}

/// A song to guess and how many it was chosen from, or nothing when the pool has none. `excluded`:
/// the ids of the songs asked lately.
pub fn draw<'a>(
    db: &Db,
    index: &'a Index,
    kind: PoolKind,
    id: Option<&str>,
    excluded: &HashSet<&str>,
) -> nemora_core::Result<Option<(&'a SongRow, usize)>> {
    let among = |songs: HashSet<String>| index.entries.iter().filter(move |e| songs.contains(&e.row.song_id)).collect();
    let pool: Vec<&Entry> = match kind {
        PoolKind::Library => index.entries.iter().collect(),
        PoolKind::Unsure => among(nemora_core::suggest::unsure_songs(db, UNSURE_POOL)?.into_iter().collect()),
        PoolKind::Playlist | PoolKind::Genre | PoolKind::Artist | PoolKind::Album => {
            let named = pools_of(db, index, kind)?.into_iter().find(|(pool, _, _)| Some(pool.as_str()) == id);
            named.map(|(_, _, songs)| among(songs)).unwrap_or_default()
        }
    };
    if pool.is_empty() {
        return Ok(None);
    }
    let fresh: Vec<&Entry> = pool.iter().copied().filter(|e| !excluded.contains(id_of(&e.row).as_str())).collect();
    let choose = if fresh.len() >= MINIMUM_POOL { &fresh } else { &pool };
    Ok(Some((&choose[chance(choose.len())].row, pool.len())))
}

/// A place among `count`, by chance.
pub fn chance(count: usize) -> usize {
    let nanos = crate::bench::seed().map(|seed| seed as usize).unwrap_or_else(|| {
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.subsec_nanos() as usize)
    });
    nanos % count.max(1)
}

pub fn guessr_round(app: &App, options: Value) -> Res<Value> {
    let index = index(app)?;
    let Some(kind) = options["poolType"].as_str().and_then(PoolKind::of_key) else { return Ok(Value::Null) };
    let excluded: HashSet<&str> =
        options["excludedSongIds"].as_array().into_iter().flatten().filter_map(|v| v.as_str()).collect();
    let drawn = draw(&app.read(), &index, kind, options["poolId"].as_str(), &excluded).map_err(fail)?;
    Ok(drawn
        .map_or(Value::Null, |(answer, size)| json!({ "answer": entry_json(&view(app), answer), "poolSize": size })))
}

fn best(queries: &[(Vec<u16>, f64)], keys: &[Key]) -> f64 {
    let mut best = f64::INFINITY;
    for (q, qp) in queries {
        for k in keys {
            let s = score(q, &k.text) + qp + k.penalty;
            if s < best {
                best = s;
            }
        }
    }
    best
}

/// The songs of the game a guess may mean, the likeliest first: `limit` of them from `offset`, and how
/// many there are.
pub fn search<'a>(index: &'a Index, query: &str, limit: usize, offset: usize) -> (Vec<&'a SongRow>, usize) {
    if normalize(query.trim()).is_empty() {
        return (Vec::new(), 0);
    }
    let queries: Vec<(Vec<u16>, f64)> = query_variants(query)
        .into_iter()
        .map(|Variant { text, penalty }| (text.encode_utf16().collect(), penalty))
        .collect();
    let mut ranked: Vec<(f64, usize)> = index
        .entries
        .iter()
        .enumerate()
        .filter_map(|(i, e)| {
            let mut s = best(&queries, &e.title);
            for artist in &e.artists {
                s = s.min(best(&queries, artist) + 1.0);
            }
            s = s.min(best(&queries, &e.combined) + 2.0);
            s.is_finite().then_some((s, i))
        })
        .collect();
    ranked.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal).then(a.1.cmp(&b.1)));
    let page = ranked.iter().skip(offset).take(limit.min(MAX_SEARCH_PAGE));
    (page.map(|(_, i)| &index.entries[*i].row).collect(), ranked.len())
}

pub fn guessr_search(app: &App, query: String, limit: Option<usize>, offset: Option<usize>) -> Res<Value> {
    let index = index(app)?;
    let (rows, total) = search(&index, &query, limit.unwrap_or(DEFAULT_SEARCH_LIMIT), offset.unwrap_or(0));
    let v = view(app);
    let candidate = |r: &&SongRow| {
        json!({
            "songId": id_of(r),
            "title": r.title,
            "artists": r.artists,
            "artworkPath": v.artwork(r.cover_hash.as_deref(), &v.defaults.song)["artworkPath"],
        })
    };
    Ok(json!({ "candidates": rows.iter().map(candidate).collect::<Vec<_>>(), "total": total }))
}
