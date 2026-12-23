//! Commands behind the view's runtime adapter (`src/platform/runtime`). Each takes the arguments
//! of the 1.1.9 runtime method it serves and answers in that method's shape.

use std::collections::HashMap;

use nemora_app::net::{OnlineArtistArtworks, SpotifyArtistPage, spotify_page};
use nemora_app::songs::{month_start, song_scope, song_sort};
use nemora_core::db::Db;
use nemora_core::library::{self, Group, NameSort, SongRow, SongScope, SongSort};
use nemora_core::playlists;
use nemora_core::rediscover;
use serde_json::{Value, json};

use crate::app::{App, DefaultArtwork};
use crate::user_data;
use crate::view::{View, parse_view_id, view_id};

pub type Res<T> = Result<T, String>;

pub(crate) fn fail(e: impl std::fmt::Display) -> String {
    e.to_string()
}

/// Tells the view which of its data changed, as 1.x `dataUpdated` did.
pub fn notify(app: &impl crate::Events, types: &[&str]) {
    let _ = app.emit("nemora://data-updated", types);
}

pub(crate) fn view(app: &App) -> View<'_> {
    View { covers: &app.covers, defaults: app.defaults() }
}

/// Runs a blocking DB/JSON/scan command on Tokio's blocking pool so it neither stalls Tauri's main
/// UI thread nor occupies async worker threads while another short command (such as `getSong`) runs.
async fn run_blocking<T, F>(handle: impl crate::Host, f: F) -> Res<T>
where
    T: Send + 'static,
    F: FnOnce(&App) -> Res<T> + Send + 'static,
{
    tokio::task::spawn_blocking(move || f(handle.app())).await.map_err(|e| format!("worker join error: {e}"))?
}

// ----- app ------------------------------------------------------------------------------------

/// The first call of the view: hands over the bundled default pictures, returns the user data.
pub fn app_hydrate(app: &App, defaults: DefaultArtwork) -> Res<Value> {
    let _ = app.defaults.set(defaults);
    user_data::get(&app.read()).map_err(fail)
}

pub fn user_data_get(app: &App) -> Res<Value> {
    user_data::get(&app.read()).map_err(fail)
}

pub(crate) fn user_data_set_inner(app: &App, key: &str, value: &Value) -> Res<()> {
    if user_data::is_quiet_key(key) {
        app.write_quiet(|db| user_data::set_quiet_if_changed(db, key, value).map(|_| ())).map_err(fail)
    } else {
        app.write(|db| user_data::set(db, key, value)).map_err(fail)
    }
}

pub fn user_data_set(app: &App, key: String, value: Value) -> Res<()> {
    user_data_set_inner(app, &key, &value)
}

/// Whether the first-start import of 1.x is still running, and once it ran, old song id to new
/// song id (null while pending) for what 1.x kept in the renderer's local storage.
pub fn legacy_import_state(app: &App) -> Res<Value> {
    let ids = nemora_core::settings::device(&app.read(), "import.songIds").map_err(fail)?;
    Ok(json!({ "running": app.is_importing(), "songIds": ids }))
}

// ----- songs ----------------------------------------------------------------------------------

/// Normalizes a half-open `[start, end)` page request without overflow.
fn normalize_range(start: Option<i64>, end: Option<i64>) -> (i64, i64) {
    let start = start.unwrap_or(0).max(0);
    let limit = match end {
        None => i64::MAX,
        Some(e) if e <= start => 0,
        Some(e) => e.saturating_sub(start),
    };
    (start, limit)
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct OrderedSongKeys {
    pub revision: u64,
    pub total: i64,
    pub start: i64,
    pub end: i64,
    pub ids: Vec<String>,
    pub blocked_indices: Vec<usize>,
}

pub(crate) fn library_songs_inner(
    app: &App,
    sort_type: Option<&str>,
    filter_type: Option<&str>,
    start: Option<i64>,
    end: Option<i64>,
    today: &str,
) -> Res<Value> {
    let sort = song_sort(sort_type, &month_start(today));
    let scope = song_scope(filter_type, sort_type);
    let (norm_start, limit) = normalize_range(start, end);
    let (revision, page) =
        app.read_snapshot(|db| library::songs(db, &scope, &sort, norm_start, limit)).map_err(fail)?;
    let actual_start = norm_start.clamp(0, page.total);
    let actual_end = actual_start + page.rows.len() as i64;
    let v = view(app);
    Ok(json!({
        "data": page.rows.iter().map(|r| v.audio_info(r)).collect::<Vec<_>>(),
        "sortType": sort_type.unwrap_or("aToZ"),
        "start": actual_start,
        "end": actual_end,
        "total": page.total,
        "revision": revision,
    }))
}

pub(crate) fn library_song_keys_inner(
    app: &App,
    sort_type: Option<&str>,
    filter_type: Option<&str>,
    start: Option<i64>,
    end: Option<i64>,
    today: &str,
) -> Res<OrderedSongKeys> {
    let sort = song_sort(sort_type, &month_start(today));
    let scope = song_scope(filter_type, sort_type);
    let (norm_start, limit) = normalize_range(start, end);
    let (revision, page) =
        app.read_snapshot(|db| library::song_keys(db, &scope, &sort, norm_start, limit)).map_err(fail)?;
    let actual_start = norm_start.clamp(0, page.total);
    let actual_end = actual_start + page.rows.len() as i64;
    let mut ids = Vec::with_capacity(page.rows.len());
    let mut blocked_indices = Vec::new();
    for (idx, row) in page.rows.iter().enumerate() {
        ids.push(crate::view::key_view_id(row));
        if row.is_blacklisted {
            blocked_indices.push(idx);
        }
    }
    Ok(OrderedSongKeys { revision, total: page.total, start: actual_start, end: actual_end, ids, blocked_indices })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct LibraryCounts {
    pub songs: usize,
    pub artists: usize,
    pub albums: usize,
    pub genres: usize,
    pub playlists: usize,
}

pub(crate) fn library_counts_inner(app: &App) -> Res<LibraryCounts> {
    let rev_before = app.revision();
    let albums_idx = app.albums_index().map_err(fail)?;
    let (snap_rev, counts) = app
        .read_snapshot(|db| {
            let albums = if app.revision() == rev_before { Some(albums_idx.rows.len()) } else { None };
            library::summary_counts(db, albums)
        })
        .map_err(fail)?;
    let counts = if snap_rev != rev_before {
        let fresh_rev = app.revision();
        let fresh_albums = app.albums_index().map_err(fail)?;
        app.read_snapshot(|db| {
            let albums = if app.revision() == fresh_rev { Some(fresh_albums.rows.len()) } else { None };
            library::summary_counts(db, albums)
        })
        .map_err(fail)?
        .1
    } else {
        counts
    };
    Ok(LibraryCounts {
        songs: counts.songs,
        artists: counts.artists,
        albums: counts.albums,
        genres: counts.genres,
        playlists: counts.playlists,
    })
}

pub async fn library_counts(handle: impl crate::Host) -> Res<LibraryCounts> {
    run_blocking(handle, library_counts_inner).await
}

pub async fn library_songs(
    handle: impl crate::Host,
    sort_type: Option<String>,
    filter_type: Option<String>,
    start: Option<i64>,
    end: Option<i64>,
    today: String,
) -> Res<Value> {
    run_blocking(handle, move |app| {
        library_songs_inner(app, sort_type.as_deref(), filter_type.as_deref(), start, end, &today)
    })
    .await
}

pub async fn library_song_keys(
    handle: impl crate::Host,
    sort_type: Option<String>,
    filter_type: Option<String>,
    start: Option<i64>,
    end: Option<i64>,
    today: String,
) -> Res<OrderedSongKeys> {
    run_blocking(handle, move |app| {
        library_song_keys_inner(app, sort_type.as_deref(), filter_type.as_deref(), start, end, &today)
    })
    .await
}

/// Rows for view ids, in the given order; ids whose song has no file present are left out.
pub fn rows_for(db: &Db, ids: &[String]) -> nemora_core::Result<Vec<SongRow>> {
    let bare: Vec<String> = ids
        .iter()
        .filter(|&id| matches!(parse_view_id(id), (_, None)) && crate::view::version_of(id).is_none())
        .cloned()
        .collect();
    let primary = library::primary_variants(db, &bare)?;
    let variants: Vec<i64> = ids
        .iter()
        .filter_map(|id| match (crate::view::version_of(id), parse_view_id(id)) {
            // A version is its negative id (PLAN/18 D6).
            (Some(version), _) => Some(-version),
            (None, (_, Some(variant))) => Some(variant),
            (None, (song, None)) => primary.get(song).copied(),
        })
        .collect();
    library::rows_by_id(db, &variants)
}

/// The rows of these view ids, as the library has them now.
pub fn song_rows(app: &App, ids: &[String]) -> Res<Vec<SongRow>> {
    rows_for(&app.read(), ids).map_err(fail)
}

/// Orders rows as a 1.x sort type would.
pub fn sort_rows(rows: &mut [SongRow], sort: &SongSort) {
    use nemora_core::search::fold::normalize;
    let title = |r: &SongRow| normalize(&r.title);
    match sort {
        SongSort::TitleAsc => rows.sort_by_cached_key(title),
        SongSort::TitleDesc => {
            rows.sort_by_cached_key(title);
            rows.reverse();
        }
        SongSort::ArtistAsc | SongSort::ArtistDesc => {
            rows.sort_by_cached_key(|r| (normalize(&r.artists.join(", ")), normalize(&r.title)));
            if *sort == SongSort::ArtistDesc {
                rows.reverse();
            }
        }
        SongSort::AlbumAsc | SongSort::AlbumDesc => {
            rows.sort_by_cached_key(|r| (r.album.as_deref().map(normalize), r.disc_no, r.track_no));
            if *sort == SongSort::AlbumDesc {
                rows.reverse();
            }
        }
        SongSort::YearAsc => rows.sort_by_key(|r| (r.year.is_none(), r.year)),
        SongSort::YearDesc => rows.sort_by_key(|r| (r.year.is_none(), std::cmp::Reverse(r.year))),
        SongSort::TrackAsc => rows.sort_by_key(|r| (r.disc_no.unwrap_or(i64::MAX), r.track_no.unwrap_or(i64::MAX))),
        SongSort::TrackDesc => {
            rows.sort_by_key(|r| (r.disc_no.unwrap_or(i64::MAX), r.track_no.unwrap_or(i64::MAX)));
            rows.reverse();
        }
        SongSort::AddedAsc => rows.sort_by_key(|r| r.added_at),
        SongSort::AddedDesc => rows.sort_by_key(|r| std::cmp::Reverse(r.added_at)),
        SongSort::PlaysAsc | SongSort::PlaysSinceAsc(_) => rows.sort_by_key(|r| r.plays),
        SongSort::PlaysDesc | SongSort::PlaysSinceDesc(_) => rows.sort_by_key(|r| std::cmp::Reverse(r.plays)),
    }
}

fn keep_song_by_scope(row: &SongRow, scope: &SongScope) -> bool {
    match scope {
        SongScope::Blacklisted => row.is_blacklisted,
        SongScope::NotBlacklisted => !row.is_blacklisted,
        _ => true,
    }
}

/// Leaves the rows of a scope: the blacklisted ones, the others, or all.
pub fn keep_by_scope(rows: &mut Vec<SongRow>, scope: &SongScope) {
    rows.retain(|row| keep_song_by_scope(row, scope));
}

/// Chunked early-limit resolution for order-preserving `library_song_info` calls (H1.2).
/// Returns `(rows, ids_inspected)` so callers/tests can verify work is proportional to the prefix.
fn resolve_song_info_chunked(
    db: &Db,
    song_ids: &[String],
    scope: &SongScope,
    cap: usize,
) -> nemora_core::Result<(Vec<SongRow>, usize)> {
    let mut rows = Vec::with_capacity(cap.min(song_ids.len()));
    let mut cursor = 0usize;
    while rows.len() < cap && cursor < song_ids.len() {
        let remaining = cap - rows.len();
        let take = remaining.max(16);
        let end = (cursor + take).min(song_ids.len());
        let batch = rows_for(db, &song_ids[cursor..end])?;
        for row in batch {
            if keep_song_by_scope(&row, scope) {
                rows.push(row);
                if rows.len() >= cap {
                    break;
                }
            }
        }
        cursor = end;
    }
    Ok((rows, cursor))
}

pub(crate) fn library_song_info_inner(
    app: &App,
    song_ids: &[String],
    sort_type: Option<&str>,
    filter_type: Option<&str>,
    limit: Option<usize>,
    preserve_id_order: Option<bool>,
    today: &str,
) -> Res<Vec<Value>> {
    if song_ids.is_empty() {
        return Ok(Vec::new());
    }
    let scope = song_scope(filter_type, None);
    let needs_sort = sort_type.is_some() && !preserve_id_order.unwrap_or(false);
    let effective_limit = limit.filter(|&l| l > 0);

    let rows = if !needs_sort && let Some(cap) = effective_limit {
        let db = app.read();
        resolve_song_info_chunked(&db, song_ids, &scope, cap).map_err(fail)?.0
    } else {
        let mut rows = {
            let db = app.read();
            rows_for(&db, song_ids).map_err(fail)?
        };
        keep_by_scope(&mut rows, &scope);
        if needs_sort {
            sort_rows(&mut rows, &song_sort(sort_type, &month_start(today)));
        }
        if let Some(cap) = effective_limit {
            rows.truncate(cap);
        }
        rows
    };

    let v = view(app);
    Ok(rows.iter().map(|r| v.song_data(r)).collect())
}

pub async fn library_song_info(
    handle: impl crate::Host,
    song_ids: Vec<String>,
    sort_type: Option<String>,
    filter_type: Option<String>,
    limit: Option<usize>,
    preserve_id_order: Option<bool>,
    today: String,
) -> Res<Vec<Value>> {
    run_blocking(handle, move |app| {
        library_song_info_inner(
            app,
            &song_ids,
            sort_type.as_deref(),
            filter_type.as_deref(),
            limit,
            preserve_id_order,
            &today,
        )
    })
    .await
}

pub(crate) fn library_song_for_playback_inner(app: &App, song_id: &str) -> Res<Value> {
    let row = {
        let db = app.read();
        rows_for(&db, &[song_id.to_owned()]).map_err(fail)?.into_iter().next()
    };
    let row = row.filter(|r| r.path.is_some()).ok_or("SONG_NOT_FOUND")?;
    Ok(view(app).player_data(&row))
}

pub async fn library_song_for_playback(handle: impl crate::Host, song_id: String) -> Res<Value> {
    run_blocking(handle, move |app| library_song_for_playback_inner(app, &song_id)).await
}

// ----- artists, albums, genres ----------------------------------------------------------------

pub fn name_sort(sort: Option<&str>) -> NameSort {
    match sort {
        Some("zToA") => NameSort::NameDesc,
        Some("noOfSongsAscending") => NameSort::SongsAsc,
        Some("noOfSongsDescending") => NameSort::SongsDesc,
        _ => NameSort::NameAsc,
    }
}

/// Keeps the entries whose key is asked for, in the asked order; all of them when nothing is.
/// Preserves multi-match ordering from `rows`, preserves intentional duplicates in `wanted`,
/// skips unknown keys, and never duplicates a single row when multiple key aliases coincide.
fn pick<T: Clone>(rows: Vec<T>, wanted: &[String], key: impl Fn(&T) -> Vec<&str>) -> Vec<T> {
    if wanted.is_empty() {
        return rows;
    }
    let mut index: HashMap<String, Vec<usize>> = HashMap::with_capacity(rows.len());
    for (pos, row) in rows.iter().enumerate() {
        let mut seen_for_row: Vec<&str> = Vec::new();
        for k in key(row) {
            if seen_for_row.contains(&k) {
                continue;
            }
            seen_for_row.push(k);
            index.entry(k.to_owned()).or_default().push(pos);
        }
    }
    let mut out = Vec::with_capacity(wanted.len());
    for w in wanted {
        if let Some(positions) = index.get(w) {
            for &pos in positions {
                out.push(rows[pos].clone());
            }
        }
    }
    out
}

struct RawArtists {
    rows: Vec<library::NamedRow>,
    members: HashMap<String, Vec<library::Member>>,
    liked: std::collections::HashSet<String>,
    online: Value,
    hearts: Option<std::collections::HashSet<String>>,
}

fn read_raw_artists(
    db: &Db,
    wanted: &[String],
    sort: Option<&str>,
    limit: usize,
    need_hearts: bool,
) -> nemora_core::Result<RawArtists> {
    let mut rows = if wanted.is_empty() {
        library::artists(db, name_sort(sort))?
    } else {
        pick(library::artists_by_names(db, wanted)?, wanted, |r| vec![r.name.as_str()])
    };
    if limit > 0 {
        rows.truncate(limit);
    }
    if rows.is_empty() {
        return Ok(RawArtists {
            rows,
            members: HashMap::new(),
            liked: std::collections::HashSet::new(),
            online: Value::Null,
            hearts: None,
        });
    }
    let members = if wanted.is_empty() {
        library::members(db, Group::Artist)?
    } else {
        let names: Vec<String> = rows.iter().map(|r| r.name.clone()).collect();
        library::members_for_artists(db, &names)?
    };
    let liked = liked_artists(db)?;
    let online = nemora_core::settings::device(db, ONLINE_ARTWORKS)?.unwrap_or_default();
    let hearts = if need_hearts { Some(playlists::favorites(db)?.into_iter().collect()) } else { None };
    Ok(RawArtists { rows, members, liked, online, hearts })
}

fn format_artists(
    v: &View,
    idx: &library::AlbumsIndex,
    raw: RawArtists,
    filter_type: Option<&str>,
    sort_type: Option<&str>,
    final_limit: Option<usize>,
) -> Vec<Value> {
    if raw.rows.is_empty() {
        return Vec::new();
    }
    let mut artists: Vec<Value> = raw
        .rows
        .iter()
        .map(|r| {
            let mut artist = v.artist(r, raw.members.get(&r.name).map_or(&[], Vec::as_slice));
            let artist_albums: Vec<Value> = idx
                .by_artist
                .get(&r.name)
                .into_iter()
                .flatten()
                .map(|&i| {
                    let a = &idx.rows[i];
                    json!({ "albumId": a.key, "title": a.title })
                })
                .collect();
            artist["albums"] = json!(artist_albums);
            artist["isAFavorite"] = json!(raw.liked.contains(&r.name));
            if let Some(artworks) = raw.online.get(&r.name).filter(|a| a.is_object()) {
                artist["onlineArtworkPaths"] = artworks.clone();
            }
            artist
        })
        .collect();
    if filter_type == Some("favorites") {
        artists.retain(|a| a["isAFavorite"] == true);
    }
    if let Some(hearts) = raw.hearts.as_ref()
        && matches!(sort_type, Some("mostLovedAscending" | "mostLovedDescending"))
    {
        let loved = |a: &Value| {
            a["songs"]
                .as_array()
                .into_iter()
                .flatten()
                .filter(|s| s["songId"].as_str().is_some_and(|id| hearts.contains(parse_view_id(id).0)))
                .count()
        };
        artists.sort_by_cached_key(|a| loved(a));
        if sort_type == Some("mostLovedDescending") {
            artists.reverse();
        }
    }
    if let Some(limit) = final_limit.filter(|&l| l > 0) {
        artists.truncate(limit);
    }
    artists
}

pub(crate) fn artists_of(
    db: &Db,
    v: &View,
    wanted: &[String],
    sort: Option<&str>,
    limit: usize,
) -> nemora_core::Result<Vec<Value>> {
    artists_of_indexed(db, v, None, wanted, sort, limit)
}

fn artists_of_indexed(
    db: &Db,
    v: &View,
    albums_idx: Option<&library::AlbumsIndex>,
    wanted: &[String],
    sort: Option<&str>,
    limit: usize,
) -> nemora_core::Result<Vec<Value>> {
    let raw = read_raw_artists(db, wanted, sort, limit, false)?;
    if raw.rows.is_empty() {
        return Ok(Vec::new());
    }
    let owned_idx;
    let idx = match albums_idx {
        Some(i) => i,
        None => {
            owned_idx = library::albums_index(db)?;
            &owned_idx
        }
    };
    Ok(format_artists(v, idx, raw, None, None, None))
}

/// Hearted artists: a shared document, so it syncs like song hearts.
const LIKED_ARTISTS: &str = "artists.liked";
/// Artist pictures found online, by artist name: this device's cache, not synced.
const ONLINE_ARTWORKS: &str = "artists.online";
/// When Spotify and Deezer last had no pictures of an artist, by name, in milliseconds.
const WITHOUT_PICTURES: &str = "artists.withoutPictures";

pub fn liked_artists(db: &Db) -> nemora_core::Result<std::collections::HashSet<String>> {
    Ok(hearted(db)?.into_iter().collect())
}

/// The hearted artists in the order they were.
fn hearted(db: &Db) -> nemora_core::Result<Vec<String>> {
    let liked = playlists::shared_setting(db, LIKED_ARTISTS)?;
    Ok(liked.and_then(|liked| serde_json::from_value(liked).ok()).unwrap_or_default())
}

/// The heart of any of `from`, who are there no more, goes to all of `to`, who took their place.
pub(crate) fn pass_on_hearts(db: &Db, from: &[String], to: &[String]) -> nemora_core::Result<()> {
    let liked = hearted(db)?;
    let mut passed = liked.clone();
    crate::tags_cmd::replace_names(&mut passed, from, to);
    if passed == liked { Ok(()) } else { playlists::set_shared_setting(db, LIKED_ARTISTS, &json!(passed)) }
}

/// The pictures of artists found online, by name.
pub fn online_artists(db: &Db) -> nemora_core::Result<HashMap<String, OnlineArtistArtworks>> {
    let found = match nemora_core::settings::device(db, ONLINE_ARTWORKS)? {
        Some(Value::Object(found)) => found,
        _ => Default::default(),
    };
    Ok(found.into_iter().filter_map(|(name, pictures)| Some((name, serde_json::from_value(pictures).ok()?))).collect())
}

pub fn artists_toggle_like(
    handle: impl crate::Events,
    app: &App,
    artist_ids: Vec<String>,
    like: Option<bool>,
) -> Res<LikesChanged> {
    let (mut likes, mut dislikes) = (Vec::new(), Vec::new());
    app.write(|db| {
        let mut liked = hearted(db)?;
        for id in &artist_ids {
            let value = like.unwrap_or(!liked.contains(id));
            liked.retain(|a| a != id);
            if value {
                liked.push(id.clone());
                likes.push(id.clone());
            } else {
                dislikes.push(id.clone());
            }
        }
        playlists::set_shared_setting(db, LIKED_ARTISTS, &json!(liked))
    })
    .map_err(fail)?;
    notify(&handle, &["artists/likes"]);
    Ok(LikesChanged { dislikes, likes })
}

/// Which ids a like toggle liked and which it unliked (PLAN/21: typed; fields in the order the
/// untyped answer's keys had).
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct LikesChanged {
    pub dislikes: Vec<String>,
    pub likes: Vec<String>,
}

/// Keeps the pictures the network found for an artist.
pub fn artist_set_online_artworks(
    handle: impl crate::Events,
    app: &App,
    artist_id: String,
    artworks: Value,
) -> Res<()> {
    keep_online_artworks(app, &artist_id, artworks).map_err(fail)?;
    notify(&handle, &["artists/artworks"]);
    Ok(())
}

/// [`artist_set_online_artworks`] without telling the views, for many artists one after another.
pub fn keep_online_artworks(app: &App, artist_id: &str, artworks: Value) -> nemora_core::Result<()> {
    // Nothing derived reads them: a quiet write keeps the caches.
    app.write_quiet(|db| {
        let mut online = nemora_core::settings::device(db, ONLINE_ARTWORKS)?.unwrap_or_else(|| json!({}));
        online[artist_id] = artworks;
        let mut without = nemora_core::settings::device(db, WITHOUT_PICTURES)?.unwrap_or_else(|| json!({}));
        if let Some(without) = without.as_object_mut()
            && without.remove(artist_id).is_some()
        {
            nemora_core::settings::set_device(db, WITHOUT_PICTURES, &Value::Object(without.clone()))?;
        }
        nemora_core::settings::set_device(db, ONLINE_ARTWORKS, &online)
    })
}

/// When the network last had no pictures of these artists, in milliseconds.
pub fn artists_without_pictures(db: &Db) -> nemora_core::Result<HashMap<String, i64>> {
    let found = match nemora_core::settings::device(db, WITHOUT_PICTURES)? {
        Some(Value::Object(found)) => found,
        _ => Default::default(),
    };
    Ok(found.into_iter().filter_map(|(name, at)| Some((name, at.as_i64()?))).collect())
}

/// Notes that the network has no pictures of an artist at `at_ms`.
pub fn keep_artist_without_pictures(app: &App, artist_id: &str, at_ms: i64) -> nemora_core::Result<()> {
    app.write_quiet(|db| {
        let mut without = nemora_core::settings::device(db, WITHOUT_PICTURES)?.unwrap_or_else(|| json!({}));
        without[artist_id] = json!(at_ms);
        nemora_core::settings::set_device(db, WITHOUT_PICTURES, &without)
    })
}

/// What was read of an artist's page on Spotify, if it ever was.
pub fn spotify_artist_page(db: &Db, artist_id: &str) -> nemora_core::Result<Option<SpotifyArtistPage>> {
    let kept = nemora_core::settings::device(db, &format!("{}{artist_id}", spotify_page::KEPT_UNDER))?;
    Ok(kept.and_then(|kept| serde_json::from_value(kept).ok()))
}

/// Keeps what was read of an artist's page on Spotify, in place of what was before.
pub fn keep_spotify_artist_page(app: &App, artist_id: &str, page: &SpotifyArtistPage) -> nemora_core::Result<()> {
    let page = serde_json::to_value(page)?;
    // Nothing derived reads it: a quiet write keeps the caches.
    app.write_quiet(|db| {
        nemora_core::settings::set_device(db, &format!("{}{artist_id}", spotify_page::KEPT_UNDER), &page)
    })
}

struct RawAlbums {
    selected_indices: Vec<usize>,
    member_map: HashMap<i64, library::Member>,
}

/// The places in the index of the albums with these keys or titles, or of all of them in an order.
pub fn select_album_indices(idx: &library::AlbumsIndex, wanted: &[String], sort: Option<&str>) -> Vec<usize> {
    let sort_order = name_sort(sort);
    if wanted.is_empty() {
        let mut all: Vec<usize> = (0..idx.rows.len()).collect();
        if sort_order != NameSort::NameAsc {
            let mut rows = idx.rows.clone();
            library::sort_album_rows(&mut rows, sort_order);
            all = rows.iter().filter_map(|r| idx.by_key.get(&r.key).copied()).collect();
        }
        all
    } else {
        let mut chosen = Vec::with_capacity(wanted.len());
        for w in wanted {
            let mut matches: Vec<usize> = Vec::new();
            if let Some(&pos) = idx.by_key.get(w) {
                matches.push(pos);
            }
            if let Some(positions) = idx.by_title.get(w) {
                for &pos in positions {
                    if !matches.contains(&pos) {
                        matches.push(pos);
                    }
                }
            }
            if matches.len() > 1 && sort_order != NameSort::NameAsc {
                let mut rows: Vec<library::AlbumRow> = matches.iter().map(|&i| idx.rows[i].clone()).collect();
                library::sort_album_rows(&mut rows, sort_order);
                matches = rows.iter().filter_map(|r| idx.by_key.get(&r.key).copied()).collect();
            }
            chosen.extend(matches);
        }
        chosen
    }
}

fn read_raw_albums(
    db: &Db,
    idx: &library::AlbumsIndex,
    selected_indices: Vec<usize>,
) -> nemora_core::Result<RawAlbums> {
    if selected_indices.is_empty() {
        return Ok(RawAlbums { selected_indices, member_map: HashMap::new() });
    }
    let needed_variants: Vec<i64> = selected_indices.iter().flat_map(|&i| idx.variant_ids[i].iter().copied()).collect();
    let member_map = library::members_by_variant_ids(db, &needed_variants)?;
    Ok(RawAlbums { selected_indices, member_map })
}

fn format_albums(v: &View, idx: &library::AlbumsIndex, raw: RawAlbums) -> Vec<Value> {
    raw.selected_indices
        .iter()
        .map(|&i| {
            let row = &idx.rows[i];
            let album_members: Vec<library::Member> =
                idx.variant_ids[i].iter().filter_map(|vid| raw.member_map.get(vid).cloned()).collect();
            v.album(row, &album_members)
        })
        .collect()
}

pub(crate) fn albums_of(db: &Db, v: &View, wanted: &[String], sort: Option<&str>) -> nemora_core::Result<Vec<Value>> {
    albums_of_indexed(db, v, None, wanted, sort)
}

fn albums_of_indexed(
    db: &Db,
    v: &View,
    albums_idx: Option<&library::AlbumsIndex>,
    wanted: &[String],
    sort: Option<&str>,
) -> nemora_core::Result<Vec<Value>> {
    let owned_idx;
    let idx = match albums_idx {
        Some(i) => i,
        None => {
            owned_idx = library::albums_index(db)?;
            &owned_idx
        }
    };
    let selected_indices = select_album_indices(idx, wanted, sort);
    let raw = read_raw_albums(db, idx, selected_indices)?;
    Ok(format_albums(v, idx, raw))
}

struct RawGenres {
    rows: Vec<library::NamedRow>,
    members: HashMap<String, Vec<library::Member>>,
}

fn read_raw_genres(db: &Db, wanted: &[String], sort: Option<&str>) -> nemora_core::Result<RawGenres> {
    let rows = if wanted.is_empty() {
        library::genres(db, name_sort(sort))?
    } else {
        pick(library::genres_by_names(db, wanted)?, wanted, |r| vec![r.name.as_str()])
    };
    if rows.is_empty() {
        return Ok(RawGenres { rows, members: HashMap::new() });
    }
    let members = if wanted.is_empty() {
        library::members(db, Group::Genre)?
    } else {
        let names: Vec<String> = rows.iter().map(|r| r.name.clone()).collect();
        library::members_for_genres(db, &names)?
    };
    Ok(RawGenres { rows, members })
}

fn format_genres(v: &View, raw: RawGenres) -> Vec<Value> {
    raw.rows.iter().map(|r| v.genre(r, raw.members.get(&r.name).map_or(&[], Vec::as_slice))).collect()
}

pub(crate) fn genres_of(db: &Db, v: &View, wanted: &[String], sort: Option<&str>) -> nemora_core::Result<Vec<Value>> {
    let raw = read_raw_genres(db, wanted, sort)?;
    Ok(format_genres(v, raw))
}

pub async fn library_artists(
    handle: impl crate::Host,
    ids_or_names: Option<Vec<String>>,
    sort_type: Option<String>,
    filter_type: Option<String>,
    limit: Option<usize>,
) -> Res<Vec<Value>> {
    run_blocking(handle, move |app| {
        let albums_idx = app.albums_index().map_err(fail)?;
        let wanted = ids_or_names.unwrap_or_default();
        let need_hearts = matches!(sort_type.as_deref(), Some("mostLovedAscending" | "mostLovedDescending"));
        let raw = {
            let db = app.read();
            read_raw_artists(&db, &wanted, sort_type.as_deref(), 0, need_hearts).map_err(fail)?
        };
        Ok(format_artists(&view(app), &albums_idx, raw, filter_type.as_deref(), sort_type.as_deref(), limit))
    })
    .await
}

pub async fn library_albums(
    handle: impl crate::Host,
    ids_or_titles: Option<Vec<String>>,
    sort_type: Option<String>,
) -> Res<Vec<Value>> {
    run_blocking(handle, move |app| {
        let albums_idx = app.albums_index().map_err(fail)?;
        let wanted = ids_or_titles.unwrap_or_default();
        let selected_indices = select_album_indices(&albums_idx, &wanted, sort_type.as_deref());
        let raw = {
            let db = app.read();
            read_raw_albums(&db, &albums_idx, selected_indices).map_err(fail)?
        };
        Ok(format_albums(&view(app), &albums_idx, raw))
    })
    .await
}

pub async fn library_genres(
    handle: impl crate::Host,
    ids_or_names: Option<Vec<String>>,
    sort_type: Option<String>,
) -> Res<Vec<Value>> {
    run_blocking(handle, move |app| {
        let wanted = ids_or_names.unwrap_or_default();
        let raw = {
            let db = app.read();
            read_raw_genres(&db, &wanted, sort_type.as_deref()).map_err(fail)?
        };
        Ok(format_genres(&view(app), raw))
    })
    .await
}

// ----- playlists ------------------------------------------------------------------------------

/// The view id of each present song, for documents that store song ids.
fn present_ids(db: &Db, songs: Vec<String>) -> nemora_core::Result<Vec<String>> {
    let primary = library::primary_variants(db, &songs)?;
    Ok(songs.into_iter().filter(|s| primary.contains_key(s)).collect())
}

/// A playlist with the view ids of its songs and the hash of its picture.
pub struct RawPlaylist {
    pub id: String,
    pub name: String,
    pub songs: Vec<String>,
    pub created_at: i64,
    pub cover: Option<String>,
}

/// The playlists with these ids, or every one, in the order the library keeps them.
pub fn read_raw_playlists(db: &Db, wanted: &[String], mutable_only: bool) -> nemora_core::Result<Vec<RawPlaylist>> {
    let is_system_id = |id: &str| matches!(id, "Favorites" | "History" | "Rediscover");
    let wanted_set: Option<std::collections::HashSet<&str>> =
        if wanted.is_empty() { None } else { Some(wanted.iter().map(String::as_str).collect()) };
    let need_system = |id: &str| !mutable_only && wanted_set.as_ref().is_none_or(|s| s.contains(id));
    let need_custom = wanted_set.as_ref().is_none_or(|s| s.iter().any(|id| !is_system_id(id)));

    let mut out = Vec::new();
    let any_system = need_system("Favorites") || need_system("History") || need_system("Rediscover");
    if any_system {
        // 1.x's creation dates when the profile came from it, else this library's.
        let created = nemora_core::settings::device(db, nemora_core::import::SYSTEM_CREATED)?.unwrap_or_default();
        let library_created = db.meta("created_at")?.and_then(|v| v.parse::<i64>().ok()).unwrap_or(0);
        let mut push_system = |id: &str, raw: Vec<String>| -> nemora_core::Result<()> {
            let songs = present_ids(db, raw)?;
            let since = created[id].as_i64().unwrap_or(library_created);
            out.push(RawPlaylist { id: id.to_owned(), name: id.to_owned(), songs, created_at: since, cover: None });
            Ok(())
        };
        if need_system("Favorites") {
            push_system("Favorites", playlists::favorites(db)?)?;
        }
        if need_system("History") {
            push_system("History", nemora_core::plays::history(db, 500, history_cleared_at(db))?)?;
        }
        if need_system("Rediscover") {
            push_system("Rediscover", rediscover::kept(db))?;
        }
    }
    if need_custom {
        let show_missing = playlists::show_missing_in_playlists(db)?;
        for row in playlists::list(db)? {
            if wanted_set.as_ref().is_some_and(|s| !s.contains(row.id.as_str())) {
                continue;
            }
            let songs: Vec<String> = playlists::items(db, &row.id, show_missing)?
                .into_iter()
                .filter_map(|i| {
                    let song = i.song_id.as_deref()?;
                    Some(match i.version_id {
                        Some(version) => format!("{song}:v{version}"),
                        None => view_id(song, i.variant_id?, true),
                    })
                })
                .collect();
            let cover = row.custom_cover.or_else(|| row.covers.into_iter().next());
            out.push(RawPlaylist { id: row.id, name: row.name, songs, created_at: row.created_at, cover });
        }
    }
    Ok(out)
}

/// Orders playlists as a 1.x sort type would; an unknown one leaves them as they are.
pub fn sort_playlists(playlists: &mut [RawPlaylist], sort: &str) {
    use nemora_core::search::fold::normalize;
    match sort {
        "aToZ" => playlists.sort_by_cached_key(|p| normalize(&p.name)),
        "zToA" => {
            playlists.sort_by_cached_key(|p| normalize(&p.name));
            playlists.reverse();
        }
        "noOfSongsAscending" => playlists.sort_by_key(|p| p.songs.len()),
        "noOfSongsDescending" => playlists.sort_by_key(|p| std::cmp::Reverse(p.songs.len())),
        _ => {}
    }
}

fn format_playlists(v: &View, mut raw: Vec<RawPlaylist>, wanted: &[String], sort: Option<&str>) -> Vec<Value> {
    let format = |p: RawPlaylist| v.playlist(&p.id, &p.name, p.songs, p.created_at, p.cover.as_deref());
    if wanted.is_empty() {
        sort_playlists(&mut raw, sort.unwrap_or_default());
        return raw.into_iter().map(format).collect();
    }
    // Index by playlistId (first match per id) and emit in exact `wanted` order.
    let mut by_id: HashMap<String, Value> = HashMap::with_capacity(raw.len());
    for p in raw {
        by_id.entry(p.id.clone()).or_insert_with(|| format(p));
    }
    wanted.iter().filter_map(|w| by_id.get(w).cloned()).collect()
}

fn playlists_of(
    db: &Db,
    v: &View,
    wanted: &[String],
    sort: Option<&str>,
    mutable_only: bool,
) -> nemora_core::Result<Vec<Value>> {
    let raw = read_raw_playlists(db, wanted, mutable_only)?;
    Ok(format_playlists(v, raw, wanted, sort))
}

pub async fn library_playlists(
    handle: impl crate::Host,
    ids: Option<Vec<String>>,
    sort_type: Option<String>,
    mutable_only: Option<bool>,
) -> Res<Vec<Value>> {
    run_blocking(handle, move |app| {
        let wanted = ids.unwrap_or_default();
        let raw = {
            let db = app.read();
            read_raw_playlists(&db, &wanted, mutable_only.unwrap_or(false)).map_err(fail)?
        };
        Ok(format_playlists(&view(app), raw, &wanted, sort_type.as_deref()))
    })
    .await
}

// ----- search ---------------------------------------------------------------------------------

fn parse_search_filter(filter: &str) -> nemora_core::search::Filter {
    use nemora_core::search::Filter;
    match filter {
        "Songs" => Filter::Songs,
        "Artists" => Filter::Artists,
        "Albums" => Filter::Albums,
        "Playlists" => Filter::Playlists,
        "Genres" => Filter::Genres,
        _ => Filter::All,
    }
}

#[derive(Debug, Clone, Default, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct SearchPreviewLimits {
    pub songs: usize,
    pub artists: usize,
    pub albums: usize,
    pub playlists: usize,
    pub genres: usize,
}

const MAX_PREVIEW_LIMIT: usize = 200;

/// Ranked search over the present library, as 1.1.9's search page reads it. The search history is
/// the view's (it lives in the user data).
pub(crate) fn library_search_inner(app: &App, filter: &str, value: &str) -> Res<Value> {
    use nemora_core::search::search;
    let filter = parse_search_filter(filter);
    let corpus = app.corpus().map_err(fail)?;
    let found = search(&corpus, filter, value);
    let albums_idx = if !found.artists.is_empty() || !found.albums.is_empty() {
        Some(app.albums_index().map_err(fail)?)
    } else {
        None
    };
    let variants: Vec<i64> = found.songs.iter().filter_map(|id| id.parse().ok()).collect();
    let album_indices = match albums_idx.as_deref() {
        Some(idx) if !found.albums.is_empty() => select_album_indices(idx, &found.albums, None),
        _ => Vec::new(),
    };

    let (song_rows, raw_artists, raw_albums, raw_genres, raw_playlists) = {
        let db = app.read();
        let song_rows = library::rows_by_id(&db, &variants).map_err(fail)?;
        let raw_artists = if found.artists.is_empty() {
            None
        } else {
            Some(read_raw_artists(&db, &found.artists, None, 0, false).map_err(fail)?)
        };
        let raw_albums = match albums_idx.as_deref() {
            Some(idx) if !album_indices.is_empty() => Some(read_raw_albums(&db, idx, album_indices).map_err(fail)?),
            _ => None,
        };
        let raw_genres =
            if found.genres.is_empty() { None } else { Some(read_raw_genres(&db, &found.genres, None).map_err(fail)?) };
        let raw_playlists = if found.playlists.is_empty() {
            None
        } else {
            Some(read_raw_playlists(&db, &found.playlists, true).map_err(fail)?)
        };
        (song_rows, raw_artists, raw_albums, raw_genres, raw_playlists)
    };

    let v = view(app);
    let songs: Vec<Value> = song_rows.iter().map(|r| v.song_data(r)).collect();
    let artists = match (albums_idx.as_deref(), raw_artists) {
        (Some(idx), Some(raw)) => format_artists(&v, idx, raw, None, None, None),
        _ => Vec::new(),
    };
    let albums = match (albums_idx.as_deref(), raw_albums) {
        (Some(idx), Some(raw)) => format_albums(&v, idx, raw),
        _ => Vec::new(),
    };
    let genres = raw_genres.map_or_else(Vec::new, |raw| format_genres(&v, raw));
    let playlists = raw_playlists.map_or_else(Vec::new, |raw| format_playlists(&v, raw, &found.playlists, None));
    Ok(json!({
        "songs": songs, "artists": artists, "albums": albums, "playlists": playlists, "genres": genres,
        "availableResults": found.suggestions, "didYouMean": found.did_you_mean,
    }))
}

pub async fn library_search(handle: impl crate::Host, filter: String, value: String) -> Res<Value> {
    run_blocking(handle, move |app| library_search_inner(app, &filter, &value)).await
}

/// Preview search for the first screen: runs the exact same full ranking, returns true full totals
/// per category, but materializes only the requested visible prefix of each category.
pub(crate) fn library_search_preview_inner(
    app: &App,
    filter: &str,
    value: &str,
    limits: SearchPreviewLimits,
) -> Res<Value> {
    use nemora_core::search::search;
    let filter = parse_search_filter(filter);
    let corpus = app.corpus().map_err(fail)?;
    let found = search(&corpus, filter, value);

    let song_cap = limits.songs.min(MAX_PREVIEW_LIMIT);
    let artist_cap = limits.artists.min(MAX_PREVIEW_LIMIT);
    let album_cap = limits.albums.min(MAX_PREVIEW_LIMIT);
    let playlist_cap = limits.playlists.min(MAX_PREVIEW_LIMIT);
    let genre_cap = limits.genres.min(MAX_PREVIEW_LIMIT);

    let albums_idx = if (!found.artists.is_empty() && artist_cap > 0) || (!found.albums.is_empty() && album_cap > 0) {
        Some(app.albums_index().map_err(fail)?)
    } else {
        None
    };
    let variants: Vec<i64> = found.songs.iter().filter_map(|id| id.parse().ok()).collect();
    let song_total = variants.len();
    let artist_slice = &found.artists[..artist_cap.min(found.artists.len())];
    let album_slice = &found.albums[..album_cap.min(found.albums.len())];
    let genre_slice = &found.genres[..genre_cap.min(found.genres.len())];
    let playlist_slice = &found.playlists[..playlist_cap.min(found.playlists.len())];
    let album_indices = match albums_idx.as_deref() {
        Some(idx) if !album_slice.is_empty() => select_album_indices(idx, album_slice, None),
        _ => Vec::new(),
    };

    let (revision, (song_rows, raw_artists, raw_albums, raw_genres, raw_playlists)) = app
        .read_snapshot(|db| {
            let mut song_rows = Vec::new();
            if song_cap > 0 && !variants.is_empty() {
                let mut cursor = 0usize;
                while song_rows.len() < song_cap && cursor < variants.len() {
                    let take = (song_cap - song_rows.len()).max(8);
                    let end = (cursor + take).min(variants.len());
                    for row in library::rows_by_id(db, &variants[cursor..end])? {
                        song_rows.push(row);
                        if song_rows.len() >= song_cap {
                            break;
                        }
                    }
                    cursor = end;
                }
            }
            let raw_artists =
                if artist_slice.is_empty() { None } else { Some(read_raw_artists(db, artist_slice, None, 0, false)?) };
            let raw_albums = match albums_idx.as_deref() {
                Some(idx) if !album_indices.is_empty() => Some(read_raw_albums(db, idx, album_indices.clone())?),
                _ => None,
            };
            let raw_genres = if genre_slice.is_empty() { None } else { Some(read_raw_genres(db, genre_slice, None)?) };
            let raw_playlists =
                if playlist_slice.is_empty() { None } else { Some(read_raw_playlists(db, playlist_slice, true)?) };
            Ok((song_rows, raw_artists, raw_albums, raw_genres, raw_playlists))
        })
        .map_err(fail)?;

    let v = view(app);
    let songs: Vec<Value> = song_rows.iter().map(|r| v.song_data(r)).collect();
    let artists = match (albums_idx.as_deref(), raw_artists) {
        (Some(idx), Some(raw)) => format_artists(&v, idx, raw, None, None, None),
        _ => Vec::new(),
    };
    let albums = match (albums_idx.as_deref(), raw_albums) {
        (Some(idx), Some(raw)) => format_albums(&v, idx, raw),
        _ => Vec::new(),
    };
    let genres = raw_genres.map_or_else(Vec::new, |raw| format_genres(&v, raw));
    let playlists = raw_playlists.map_or_else(Vec::new, |raw| format_playlists(&v, raw, playlist_slice, None));

    Ok(json!({
        "songs": songs,
        "artists": artists,
        "albums": albums,
        "playlists": playlists,
        "genres": genres,
        "totals": {
            "songs": song_total,
            "artists": found.artists.len(),
            "albums": found.albums.len(),
            "playlists": found.playlists.len(),
            "genres": found.genres.len(),
        },
        "availableResults": found.suggestions,
        "didYouMean": found.did_you_mean,
        "revision": revision,
    }))
}

pub async fn library_search_preview(
    handle: impl crate::Host,
    filter: String,
    value: String,
    limits: SearchPreviewLimits,
) -> Res<Value> {
    run_blocking(handle, move |app| library_search_preview_inner(app, &filter, &value, limits)).await
}

/// Compact ordered song keys for a search query (exact same order as `library_search().songs`),
/// avoiding full `AudioInfo` materialization when clicking a track from search preview.
pub(crate) fn library_search_song_keys_inner(app: &App, filter: &str, value: &str) -> Res<OrderedSongKeys> {
    use nemora_core::search::search;
    let filter = parse_search_filter(filter);
    let corpus = app.corpus().map_err(fail)?;
    let found = search(&corpus, filter, value);
    let variants: Vec<i64> = found.songs.iter().filter_map(|id| id.parse().ok()).collect();
    let (revision, key_rows) = app.read_snapshot(|db| library::keys_by_id(db, &variants)).map_err(fail)?;
    let total = key_rows.len() as i64;
    let mut ids = Vec::with_capacity(key_rows.len());
    let mut blocked_indices = Vec::new();
    for (idx, row) in key_rows.iter().enumerate() {
        ids.push(crate::view::key_view_id(row));
        if row.is_blacklisted {
            blocked_indices.push(idx);
        }
    }
    Ok(OrderedSongKeys { revision, total, start: 0, end: total, ids, blocked_indices })
}

pub async fn library_search_song_keys(handle: impl crate::Host, filter: String, value: String) -> Res<OrderedSongKeys> {
    run_blocking(handle, move |app| library_search_song_keys_inner(app, &filter, &value)).await
}

/// When the user last cleared the history; sessions before it stay in the statistics.
fn history_cleared_at(db: &Db) -> i64 {
    nemora_core::settings::device(db, "history.clearedAt").ok().flatten().and_then(|v| v.as_i64()).unwrap_or(0)
}

/// A view id as a playlist item: the song, and the tags of the row the user picked.
fn as_item(db: &Db, id: &str) -> nemora_core::Result<(String, Option<String>)> {
    let (song, variant) = parse_view_id(id);
    let hint = match (crate::view::version_of(id), variant) {
        (Some(version), _) => Some(nemora_core::versions::hint(version)),
        (None, Some(v)) => library::variant_signature(db, v)?,
        (None, None) => None,
    };
    Ok((song.to_owned(), hint))
}

fn find_playlist(db: &Db, id: &str) -> nemora_core::Result<Option<playlists::PlaylistRow>> {
    Ok(playlists::list(db)?.into_iter().find(|p| p.id == id))
}

pub(crate) fn message(handle: &impl crate::Events, code: &str, data: Value) {
    let _ = handle.emit("nemora://message", json!({ "code": code, "data": data }));
}

/// Emits a localized partial-scan warning (without leaking full private paths) when a scan
/// encountered unreadable roots or directories. Returns true when the report was partial.
pub(crate) fn report_partial_scan(
    handle: &impl crate::Events,
    app: &App,
    report: &nemora_core::scan::ScanReport,
    background: bool,
) -> bool {
    if let Some(notice) = app.evaluate_partial_scan(report, background) {
        message(
            handle,
            "RESYNC_PARTIAL",
            json!({
                "folderCount": notice.folder_count,
                "issueCount": notice.issue_count,
                "reason": notice.reason,
                "folderName": notice.folder_name,
            }),
        );
    }
    report.is_partial()
}

pub fn playlist_create(
    handle: impl crate::Events,
    app: &App,
    name: String,
    song_ids: Option<Vec<String>>,
    artwork_path: Option<String>,
) -> Res<Value> {
    if playlists::list(&app.read()).map_err(fail)?.iter().any(|p| p.name == name) {
        return Ok(json!({ "success": false, "message": format!("Playlist with name '{name}' already exists.") }));
    }
    let id = app
        .write(|db| {
            let id = playlists::create(db, &name)?;
            let items =
                song_ids.unwrap_or_default().iter().map(|s| as_item(db, s)).collect::<nemora_core::Result<Vec<_>>>()?;
            if !items.is_empty() {
                playlists::add(db, &id, &items, None)?;
            }
            if let Some(path) = artwork_path.as_deref().filter(|p| !p.is_empty()) {
                playlists::set_custom_cover(db, &app.covers, &id, &std::fs::read(path)?)?;
            }
            Ok(id)
        })
        .map_err(fail)?;
    notify(&handle, &["playlists/newPlaylist"]);
    let playlist = playlists_of(&app.read(), &view(app), std::slice::from_ref(&id), None, true).map_err(fail)?;
    Ok(json!({ "success": true, "playlist": playlist.first() }))
}

/// Result of adding songs to a playlist (S3).
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct PlaylistAddResult {
    pub added: usize,
    pub already_present: usize,
    pub playlist_id: String,
}

pub(crate) fn add_songs_to_playlist_inner(app: &App, playlist_id: &str, song_ids: &[String]) -> Res<PlaylistAddResult> {
    if playlist_id == "Favorites" {
        let (added, already_present) = app
            .write(|db| {
                let existing: std::collections::HashSet<String> = playlists::favorites(db)?.into_iter().collect();
                let mut seen_in_batch: std::collections::HashSet<String> = std::collections::HashSet::new();
                let mut to_add: Vec<String> = Vec::new();
                let mut already_present = 0usize;
                for id in song_ids {
                    let base = parse_view_id(id).0.to_owned();
                    if !seen_in_batch.insert(base.clone()) {
                        continue;
                    }
                    if existing.contains(&base) {
                        already_present += 1;
                    } else {
                        to_add.push(base);
                    }
                }
                for song in &to_add {
                    playlists::set_favorite(db, song, true)?;
                }
                Ok((to_add.len(), already_present))
            })
            .map_err(fail)?;
        return Ok(PlaylistAddResult { added, already_present, playlist_id: playlist_id.to_owned() });
    }
    let result = app
        .write(|db| {
            if find_playlist(db, playlist_id)?.is_none() {
                return Ok(None);
            }
            let present: std::collections::HashSet<String> =
                playlists::items(db, playlist_id, true)?.into_iter().filter_map(|i| i.song_id).collect();
            let mut seen_in_batch: std::collections::HashSet<String> = std::collections::HashSet::new();
            let mut already_present = 0usize;
            let mut items = Vec::new();
            for id in song_ids {
                let item = as_item(db, id)?;
                if !seen_in_batch.insert(item.0.clone()) {
                    continue;
                }
                if present.contains(&item.0) {
                    already_present += 1;
                    continue;
                }
                items.push(item);
            }
            if !items.is_empty() {
                playlists::add(db, playlist_id, &items, None)?;
            }
            Ok(Some(PlaylistAddResult { added: items.len(), already_present, playlist_id: playlist_id.to_owned() }))
        })
        .map_err(fail)?;
    result.ok_or_else(|| "PLAYLIST_NOT_FOUND".to_owned())
}

/// Adds songs to a playlist, leaving out those already in it; adding to Favorites hearts them.
pub fn playlist_add_songs(
    handle: impl crate::Events,
    app: &App,
    playlist_id: String,
    song_ids: Vec<String>,
) -> Res<PlaylistAddResult> {
    let result = add_songs_to_playlist_inner(app, &playlist_id, &song_ids)?;
    if playlist_id == "Favorites" {
        if result.added > 0 {
            notify(&handle, &["songs/likes", "playlists/favorites"]);
        }
    } else if result.added > 0 {
        notify(&handle, &["playlists/newSong"]);
    }
    Ok(result)
}

pub fn playlist_rename(handle: impl crate::Events, app: &App, playlist_id: String, name: String) -> Res<()> {
    if find_playlist(&app.read(), &playlist_id).map_err(fail)?.is_none() {
        message(&handle, "PLAYLIST_NOT_FOUND", Value::Null);
        return Ok(());
    }
    app.write(|db| playlists::rename(db, &playlist_id, &name)).map_err(fail)?;
    notify(&handle, &["playlists/updatedPlaylist"]);
    message(&handle, "PLAYLIST_RENAME_SUCCESS", Value::Null);
    Ok(())
}

pub fn playlist_remove(handle: impl crate::Events, app: &App, playlist_ids: Vec<String>) -> Res<bool> {
    app.write(|db| playlist_ids.iter().try_for_each(|id| playlists::delete(db, id))).map_err(fail)?;
    notify(&handle, &["playlists/deletedPlaylist"]);
    Ok(true)
}

/// Removes every occurrence of a song from a playlist; from Favorites it takes the heart away.
pub fn playlist_remove_song(
    handle: impl crate::Events,
    app: &App,
    playlist_id: String,
    song_id: String,
) -> Res<Success> {
    let song = parse_view_id(&song_id).0.to_owned();
    if playlist_id == "Favorites" {
        app.write(|db| playlists::set_favorite(db, &song, false)).map_err(fail)?;
        notify(&handle, &["songs/likes", "playlists/favorites"]);
        return Ok(Success { success: true });
    }
    let removed = app
        .write(|db| {
            let positions: Vec<i64> = playlists::items(db, &playlist_id, true)?
                .into_iter()
                .filter(|i| i.song_id.as_deref() == Some(song.as_str()))
                .map(|i| i.position)
                .collect();
            playlists::remove(db, &playlist_id, &positions)?;
            Ok(!positions.is_empty())
        })
        .map_err(fail)?;
    notify(&handle, &["playlists/deletedSong"]);
    Ok(Success { success: removed })
}

/// Whether it happened (PLAN/21: typed).
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct Success {
    pub success: bool,
}

/// Whether it happened, and why not (PLAN/21: typed; no `message` when it did).
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct Outcome {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    pub success: bool,
}

pub fn playlist_set_artwork(handle: impl crate::Events, app: &App, playlist_id: String, path: String) -> Res<Value> {
    let picture = std::fs::read(&path).map_err(fail)?;
    let hash = app.write(|db| playlists::set_custom_cover(db, &app.covers, &playlist_id, &picture)).map_err(fail)?;
    notify(&handle, &["playlists"]);
    Ok(view(app).artwork(Some(&hash), ""))
}

/// Imports an M3U/M3U8 file: into the playlist of the same name if there is one, else as a new one.
pub fn playlist_import(handle: impl crate::Events, app: &App, path: String) -> Res<()> {
    let file = std::path::Path::new(&path);
    let name = file.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let bytes = std::fs::read(file).map_err(fail)?;
    let text = String::from_utf8_lossy(&bytes);
    let found = playlists::match_m3u(&app.read(), &text).map_err(fail)?;
    if found.entries == 0 {
        message(&handle, "PLAYLIST_IMPORT_FAILED_DUE_TO_INVALID_FILE_DATA", Value::Null);
        return Ok(());
    }
    let existing = playlists::list(&app.read()).map_err(fail)?.into_iter().find(|p| p.name == name);
    match existing {
        Some(playlist) => {
            app.write(|db| playlists::add(db, &playlist.id, &found.songs, None)).map_err(fail)?;
            message(
                &handle,
                "PLAYLIST_IMPORT_TO_EXISTING_PLAYLIST",
                json!({ "count": found.songs.len(), "name": playlist.name }),
            );
        }
        None => {
            app.write(|db| {
                let id = playlists::create(db, &name)?;
                playlists::add(db, &id, &found.songs, None)
            })
            .map_err(fail)?;
            message(&handle, "PLAYLIST_IMPORT_SUCCESS", json!({ "name": name, "count": found.songs.len() }));
        }
    }
    notify(&handle, &["playlists"]);
    Ok(())
}

pub fn playlist_export(handle: impl crate::Events, app: &App, playlist_id: String, path: String) -> Res<()> {
    let name = find_playlist(&app.read(), &playlist_id).map_err(fail)?.map(|p| p.name).unwrap_or_default();
    let written = playlists::export_m3u(&app.read(), &playlist_id)
        .map_err(fail)
        .and_then(|text| std::fs::write(&path, text).map_err(fail));
    match written {
        Ok(()) => message(&handle, "PLAYLIST_EXPORT_SUCCESS", json!({ "name": name })),
        Err(_) => message(&handle, "PLAYLIST_EXPORT_FAILED", json!({ "name": name })),
    }
    Ok(())
}

/// Clears the History playlist. The sessions stay: they are the statistics.
pub fn history_clear(handle: impl crate::Events, app: &App, now: i64) -> Res<Success> {
    app.write(|db| nemora_core::settings::set_device(db, "history.clearedAt", &json!(now))).map_err(fail)?;
    notify(&handle, &["playlists/history"]);
    Ok(Success { success: true })
}

/// Makes another Rediscover for `today`, of loved songs not heard for `threshold_days`; without a
/// number, the first one of the day while there is none.
pub fn rediscover_refresh(
    handle: impl crate::Events,
    app: &App,
    threshold_days: Option<i64>,
    today: String,
) -> Res<Count> {
    let is_new = match threshold_days.filter(|&days| days > 0) {
        Some(days) => {
            app.write(|db| db.with_write_tx(|db| rediscover::another(db, days, &today))).map_err(fail)?;
            true
        }
        None => crate::foryou::begin_rediscover(app, &today)?,
    };
    if is_new {
        notify(&handle, &["playlists/rediscover"]);
    }
    Ok(Count { count: rediscover::kept(&app.read()).len() })
}

/// How many (PLAN/21: typed).
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct Count {
    pub count: usize,
}

// ----- lyrics ---------------------------------------------------------------------------------

/// The song a view path names: a file path, or the `nemora` URL of one.
fn song_for_path(db: &Db, path: &str) -> nemora_core::Result<Option<String>> {
    let path = crate::view::local_path_from_asset_url(path).unwrap_or_else(|| path.to_owned());
    library::song_at(db, &path)
}

/// The lyrics of the song at `path` as stored text: what the library has, else what the core
/// finds (the `.lrc` file, the tags, LRCLIB when `network`), which it then keeps.
pub async fn lyrics_get(app: &App, path: String, network: bool) -> Res<Option<StoredLyrics>> {
    // A benchmark run is offline (bench.rs).
    let network = network && crate::bench::dir().is_none();
    let Some(song) = song_for_path(&app.read(), &path).map_err(fail)? else { return Ok(None) };
    if app.write(|db| nemora_core::lyrics::get(db, &song, network)).map_err(fail)?.is_none() {
        return Ok(None);
    }
    let Some((text, source)) = nemora_core::lyrics::stored(&app.read(), &song).map_err(fail)? else {
        return Ok(None);
    };
    Ok(Some(StoredLyrics { source, synced: nemora_core::lyrics::is_synced(&text), text }))
}

/// What LRCLIB has for the song at `path`, whatever is stored. With `is_kept` it takes the place of
/// lyrics found before; the user's own are never replaced.
pub fn lyrics_online(handle: impl crate::Events, app: &App, path: String, is_kept: bool) -> Res<Option<StoredLyrics>> {
    if crate::bench::dir().is_some() {
        return Ok(None);
    }
    let Some(song) = song_for_path(&app.read(), &path).map_err(fail)? else { return Ok(None) };
    let lookup = nemora_core::lyrics::lookup(&app.read(), &song).map_err(fail)?;
    let Some(text) = lookup.and_then(|lookup| lookup.fetch_online()) else { return Ok(None) };
    if is_kept && app.write(|db| nemora_core::lyrics::replace_found(db, &song, &text)).map_err(fail)? {
        notify(&handle, &["songs/lyrics"]);
    }
    Ok(Some(StoredLyrics { source: "lrclib".to_owned(), synced: nemora_core::lyrics::is_synced(&text), text }))
}

/// A song's stored lyrics: the text, where it came from, whether it is synced (PLAN/21: typed).
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct StoredLyrics {
    pub source: String,
    pub synced: bool,
    pub text: String,
}

/// Keeps lyrics the view found elsewhere under their source (no source asks this since Musixmatch
/// went; the command stays for one that will); like any found text they
/// never replace the user's own, and replace a found text only when they are synced and it is not.
pub fn lyrics_store_found(
    handle: impl crate::Events,
    app: &App,
    path: String,
    text: String,
    source: String,
) -> Res<bool> {
    if source == "user" || !nemora_core::lyrics::SOURCES.contains(&source.as_str()) {
        return Err(format!("unknown lyrics source {source}"));
    }
    let Some(song) = song_for_path(&app.read(), &path).map_err(fail)? else { return Ok(false) };
    let saved = app.write(|db| nemora_core::lyrics::save(db, &song, &text, &source)).map_err(fail)?;
    if saved {
        notify(&handle, &["songs/lyrics"]);
    }
    Ok(saved)
}

/// Keeps the user's lyrics for the song at `path`; a found text never replaces them.
pub fn lyrics_save(handle: impl crate::Events, app: &App, path: String, text: String) -> Res<bool> {
    let Some(song) = song_for_path(&app.read(), &path).map_err(fail)? else { return Ok(false) };
    app.write(|db| nemora_core::lyrics::save(db, &song, &text, "user")).map_err(fail)?;
    notify(&handle, &["songs/lyrics"]);
    Ok(true)
}

// ----- statistics -----------------------------------------------------------------------------

/// The statistics page (1.x `StatsData`) over the 2.0 roll-ups. Every figure follows the range;
/// only the calendar is the trailing 53 weeks by definition.
pub async fn stats_dashboard(handle: impl crate::Host, time_range: String, today: String) -> Res<Value> {
    run_blocking(handle, move |app| {
        use nemora_core::elo::Winner;
        use nemora_core::stats::{Range, dashboard};
        let range = match time_range.as_str() {
            "last12Months" => Range::Last12Months,
            "last30Days" => Range::Last30Days,
            other => other.strip_prefix("year:").and_then(|y| y.parse().ok()).map_or(Range::AllTime, Range::Year),
        };
        let (d, standings, recent, rows, total_duels) = {
            let db = app.read();
            let d = dashboard(&db, range, &today).map_err(fail)?;
            let (standings, _) = nemora_core::elo::standings(&db, 10, 0).map_err(fail)?;
            let recent = nemora_core::elo::recent_duels(&db, 10).map_err(fail)?;
            let mut wanted: Vec<String> = standings.iter().map(|s| s.song_id.clone()).collect();
            wanted.extend(recent.iter().flat_map(|d| [d.a.clone(), d.b.clone()]));
            let rows: HashMap<String, SongRow> =
                rows_for(&db, &wanted).map_err(fail)?.into_iter().map(|r| (r.song_id.clone(), r)).collect();
            let total_duels = nemora_core::elo::total_duels(&db).map_err(fail)?;
            (d, standings, recent, rows, total_duels)
        };
        let v = view(app);
        let cover = |hash: &Option<String>| v.artwork(hash.as_deref(), &v.defaults.song)["artworkPath"].clone();
        let song_entry = |e: &nemora_core::stats::SongEntry| {
            json!({
                "songId": e.song_id, "title": e.title, "artists": e.artists, "artworkPath": cover(&e.cover_hash),
                "listensInRange": e.plays, "skips": e.skips,
            })
        };
        let names = |list: &[nemora_core::stats::NameEntry], artist: bool| -> Vec<Value> {
            list.iter()
                .map(|n| {
                    let mut entry = json!({ "name": n.name, "listens": n.plays });
                    if artist {
                        entry["artistId"] = json!(n.name);
                    }
                    entry
                })
                .collect()
        };
        let day = |b: &nemora_core::stats::Bucket| json!({ "date": b.label, "listens": b.plays });
        let title = |id: &str| rows.get(id).map_or_else(String::new, |r| r.title.clone());
        let top_rated: Vec<Value> = standings
            .iter()
            .filter_map(|s| {
                let r = rows.get(&s.song_id)?;
                Some(json!({
                    "songId": s.song_id, "title": r.title, "artists": r.artists,
                    "artworkPath": cover(&r.cover_hash), "listensInRange": 0,
                    "rating": s.rating.rating, "effectiveRating": s.effective, "isProvisional": s.provisional,
                    "games": s.rating.games, "wins": s.rating.wins, "losses": s.rating.losses, "draws": s.rating.draws,
                }))
            })
            .collect();
        let recent_duels: Vec<Value> = recent
            .iter()
            .map(|d| {
                json!({
                    "at": d.at, "titleA": title(&d.a), "titleB": title(&d.b), "winner": match d.winner { Winner::A => "A", Winner::B => "B", Winner::Draw => "draw" },
                    "deltaA": d.delta_a, "deltaB": d.delta_b,
                })
            })
            .collect();
        let range_scope = "range";
        Ok(json!({
            "timeRange": time_range,
            "scopes": {
                "totalListens": range_scope, "fullListens": range_scope, "skips": range_scope,
                "distinctSongsPlayed": range_scope, "approxListeningTimeSec": range_scope, "favorites": "allTime",
                "activity": range_scope, "calendar": "allTime", "topSongs": range_scope, "topArtists": range_scope,
                "topAlbums": range_scope, "topGenres": range_scope, "mostSkipped": range_scope, "elo": "allTime",
            },
            "availableYears": d.available_years,
            "hourHistogram": d.hours,
            "weekdayHistogram": d.weekdays,
            "hourDataSince": d.hours_since.as_deref().and_then(nemora_core::time::parse_day).map(|days| days * 86_400_000),
            "totals": {
                "distinctSongsPlayed": d.totals.distinct_songs, "totalListens": d.totals.plays,
                "fullListens": d.totals.full, "skips": d.totals.skips,
                "approxListeningTimeSec": d.totals.listening_ms / 1000, "favorites": d.totals.favorites,
            },
            "activity": d.activity.iter().map(|b| json!({ "label": b.label, "listens": b.plays })).collect::<Vec<_>>(),
            "calendar": {
                "days": d.calendar.days.iter().map(day).collect::<Vec<_>>(),
                "currentStreak": d.calendar.current_streak,
                "longestStreak": d.calendar.longest_streak,
                "mostActiveDay": d.calendar.most_active_day.as_ref().map(day),
            },
            "topSongs": d.top_songs.iter().map(song_entry).collect::<Vec<_>>(),
            "topArtists": names(&d.top_artists, true),
            "topAlbums": names(&d.top_albums, false),
            "topGenres": names(&d.top_genres, false),
            "mostSkipped": d.most_skipped.iter().map(song_entry).collect::<Vec<_>>(),
            "elo": {
                "totalDuels": total_duels,
                "topRated": top_rated,
                "recentDuels": recent_duels,
            },
        }))
    })
    .await
}

// ----- stats files and recap -------------------------------------------------------------------

/// Writes this profile as a stats export (`nora-cmr-stats-export`), readable by 1.x and Android.
pub fn stats_export(app: &App, path: String, tier_shuffle_intensity: Option<f64>, now: i64) -> Res<Success> {
    use nemora_core::transfer::{ExportOptions, export_stats};
    let export_id = nemora_core::ids::random();
    let text = export_stats(
        &app.read(),
        &ExportOptions {
            app_version: env!("CARGO_PKG_VERSION"),
            export_id: &export_id,
            exported_at: &nemora_core::time::iso_ms(now),
            tier_shuffle_intensity,
        },
    )
    .map_err(fail)?;
    std::fs::write(&path, text).map_err(fail)?;
    Ok(Success { success: true })
}

/// What came of reading a stats export.
pub struct StatsMerged {
    pub report: nemora_core::transfer::TransferReport,
    /// The settings the export carries, as the view names them.
    pub preferences: Option<Value>,
}

impl StatsMerged {
    /// What the user should know of where the export is from.
    pub fn note(&self) -> Option<&'static str> {
        if self.report.from_this_device {
            Some("This export was made on this device: only history it did not hold yet was merged.")
        } else if self.report.from_known_install {
            Some("This export comes from an install already merged here: only history it did not hold yet was merged.")
        } else {
            None
        }
    }
}

/// Merges a stats export into this profile. Counters merge by maximum per source and day, so the
/// 1.x choice between "separate devices" and "same origin" has nothing left to decide.
pub fn stats_merge(handle: impl crate::Events, app: &App, text: &str) -> nemora_core::Result<StatsMerged> {
    let report = app.write(|db| nemora_core::transfer::import_stats_export(db, text))?;
    let preferences =
        serde_json::from_str::<Value>(text).ok().map(|v| v["preferences"].clone()).filter(|p| p.is_object());
    notify(&handle, &["songs", "playlists", "songs/listeningData"]);
    Ok(StatsMerged { report, preferences })
}

/// [`stats_merge`] of a file, as the view hears of it.
pub fn stats_import(handle: impl crate::Events, app: &App, path: String) -> Res<Value> {
    let text = std::fs::read_to_string(&path).map_err(fail)?;
    let merged = match stats_merge(handle, app, &text) {
        Ok(merged) => merged,
        Err(error) => {
            return Ok(json!({ "success": false, "message": error.to_string(), "matchedSongs": 0,
            "unmatchedSongs": 0, "mergedListens": 0, "eloMerged": false }));
        }
    };
    let (report, notes) = (&merged.report, Vec::from_iter(merged.note()));
    Ok(json!({
        "success": true,
        "matchedSongs": report.matched,
        "unmatchedSongs": report.pending,
        "mergedListens": report.listening_days,
        "eloMerged": report.elo_merged,
        "alreadyImported": report.already_imported,
        "playlistsImported": report.playlists,
        "tierlistsImported": report.tierlists,
        "importedPreferences": merged.preferences,
        "notes": notes,
    }))
}

/// Recap slides of a month or a year.
pub fn stats_recap(app: &App, period: Value, utc_offset_min: i64) -> Res<Value> {
    use nemora_core::recap::{Period, recap};
    let year = period["year"].as_i64().ok_or("no year")?;
    let period = match period["kind"].as_str() {
        Some("month") => {
            Period::Month { year, month: period["month"].as_i64().filter(|m| (1..=12).contains(m)).ok_or("bad month")? }
        }
        _ => Period::Year { year },
    };
    serde_json::to_value(recap(&app.read(), period, utc_offset_min).map_err(fail)?).map_err(fail)
}

// ----- playback facts -------------------------------------------------------------------------

/// One thing the player saw, as the view reports it.
#[derive(serde::Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub enum FactInput {
    #[serde(rename_all = "camelCase")]
    Play { at_ms: i64, position_ms: i64 },
    #[serde(rename_all = "camelCase")]
    Pause { at_ms: i64, position_ms: i64 },
    #[serde(rename_all = "camelCase")]
    Seek { at_ms: i64, from_ms: i64, to_ms: i64 },
    #[serde(rename_all = "camelCase")]
    End { at_ms: i64, position_ms: i64, reason: String },
}

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct SessionInput {
    song_id: String,
    started_at: i64,
    utc_offset_min: i64,
    duration_ms: i64,
    source_kind: Option<String>,
    source_id: Option<String>,
    facts: Vec<FactInput>,
    /// Why the song started (`plays::StartReason`); older renderers send nothing.
    #[serde(default)]
    start_reason: Option<String>,
}

/// Stores one finished session of one song; the core decides whether it was a play, a skip or a
/// full listen (listening definitions 2.0).
pub async fn play_record(handle: impl crate::Host, app: &App, session: SessionInput) -> Res<Value> {
    use nemora_core::plays::{EndReason, Fact, Session, StartReason};
    let start = session.start_reason.as_deref().map_or(StartReason::Unknown, StartReason::parse);
    let facts = session
        .facts
        .into_iter()
        .map(|f| match f {
            FactInput::Play { at_ms, position_ms } => Fact::Play { at_ms, position_ms },
            FactInput::Pause { at_ms, position_ms } => Fact::Pause { at_ms, position_ms },
            FactInput::Seek { at_ms, from_ms, to_ms } => Fact::Seek { at_ms, from_ms, to_ms },
            FactInput::End { at_ms, position_ms, reason } => {
                Fact::End { at_ms, position_ms, reason: EndReason::parse(&reason).unwrap_or(EndReason::Stopped) }
            }
        })
        .collect();
    let session = Session {
        song_id: session.song_id,
        started_at: session.started_at,
        utc_offset_min: session.utc_offset_min,
        duration_ms: session.duration_ms,
        source_kind: session.source_kind,
        source_id: session.source_id,
        facts,
    };
    let e = record_session(handle, app, session, start).await?;
    Ok(json!({
        "isPlay": e.is_play, "isFull": e.is_full, "isSkip": e.is_skip, "heardMs": e.heard_ms, "scrobble": e.scrobble,
    }))
}

/// Stores a session; its song may be named by a row's id, a version's too.
pub(crate) async fn record_session(
    handle: impl crate::Host,
    app: &App,
    mut session: nemora_core::plays::Session,
    start: nemora_core::plays::StartReason,
) -> Res<nemora_core::plays::Evaluation> {
    let version = crate::view::version_of(&session.song_id);
    session.song_id = parse_view_id(&session.song_id).0.to_owned();
    let recorded = app
        .write(|db| {
            let recorded = nemora_core::plays::record_with(db, &session, start)?;
            // Which version it was (PLAN/18 D6): a fact, never a statistic of its own.
            if let Some(version) = version {
                nemora_core::versions::mark_play(db, &recorded.event_id, version)?;
            }
            Ok(recorded)
        })
        .map_err(fail)?;
    notify(&handle, &["songs/listeningData", "playlists/history", "userData/recentlyPlayedSongs"]);
    // The play dropped Smart Shuffle's prepared inputs; read them again now, off the main thread, so
    // turning it on or reordering the queue never waits for them (PLAN/15 performance).
    let warm = handle.clone();
    tokio::task::spawn_blocking(move || {
        let _ = warm.app().derived("shuffle", nemora_core::shuffle::prepare);
    });
    Ok(recorded.evaluation)
}

// ----- hearts and blacklist -------------------------------------------------------------------

pub fn favorites_toggle(
    handle: impl crate::Events,
    app: &App,
    song_ids: Vec<String>,
    like: Option<bool>,
) -> Res<LikesChanged> {
    let (mut likes, mut dislikes) = (Vec::new(), Vec::new());
    app.write(|db| {
        let current: std::collections::HashSet<String> = playlists::favorites(db)?.into_iter().collect();
        for id in &song_ids {
            let song = parse_view_id(id).0;
            let value = like.unwrap_or(!current.contains(song));
            playlists::set_favorite(db, song, value)?;
            if value { likes.push(id.clone()) } else { dislikes.push(id.clone()) }
        }
        Ok(())
    })
    .map_err(fail)?;
    notify(&handle, &["songs/likes", "playlists", "playlists/favorites"]);
    Ok(LikesChanged { dislikes, likes })
}

pub fn library_blacklist(app: &App) -> Res<Value> {
    let db = app.read();
    Ok(json!({
        "songBlacklist": playlists::blacklisted(&db).map_err(fail)?,
        "folderBlacklist": nemora_core::settings::excluded_folders(&db).map_err(fail)?,
    }))
}

pub fn blacklist_songs(handle: impl crate::Events, app: &App, song_ids: Vec<String>, value: bool) -> Res<()> {
    app.write(|db| song_ids.iter().try_for_each(|id| playlists::set_blacklisted(db, parse_view_id(id).0, value)))
        .map_err(fail)?;
    notify(&handle, &["blacklist", "blacklist/songBlacklist", "songs"]);
    Ok(())
}

/// Blacklists or restores folders. A music folder itself cannot be blacklisted: that is removing
/// it, which has its own action.
pub fn blacklist_folders(
    handle: impl crate::Events,
    app: &App,
    folder_paths: Vec<String>,
    value: Option<bool>,
) -> Res<()> {
    app.write(|db| {
        let roots: Vec<String> = nemora_core::settings::music_folders(db)?
            .into_iter()
            .map(|f| f.path.to_string_lossy().into_owned())
            .collect();
        let excluded = nemora_core::settings::excluded_folders(db)?;
        for path in folder_paths.iter().filter(|p| !roots.contains(p)) {
            let value = value.unwrap_or(!excluded.contains(path));
            nemora_core::settings::set_folder_excluded(db, path, value)?;
        }
        Ok(())
    })
    .map_err(fail)?;
    notify(&handle, &["blacklist", "blacklist/folderBlacklist", "songs"]);
    Ok(())
}

// ----- folders and scanning -------------------------------------------------------------------

pub fn library_folder_structures(app: &App) -> Res<Vec<Value>> {
    user_data::music_folders(&app.read()).map_err(fail)
}

/// 1.x `MusicFolder`s: all music folders, or the asked ones wherever they are in the trees.
pub async fn library_folders(
    handle: impl crate::Host,
    folder_paths: Option<Vec<String>>,
    sort_type: Option<String>,
) -> Res<Vec<Value>> {
    run_blocking(handle, move |app| {
        let (trees, blacklisted) = {
            let db = app.read();
            let trees = crate::folders::trees(&db).map_err(fail)?;
            let blacklisted = nemora_core::settings::excluded_folders(&db).map_err(fail)?;
            (trees, blacklisted)
        };
        let wanted = folder_paths.unwrap_or_default();
        let mut nodes: Vec<&crate::folders::Node> = Vec::new();
        if wanted.is_empty() {
            nodes.extend(trees.iter());
        } else {
            crate::folders::select(trees.iter(), &wanted, &mut nodes);
        }
        let sort_type = sort_type.unwrap_or_default();
        crate::folders::sort(&mut nodes, &sort_type);
        let mut out: Vec<Value> = nodes.into_iter().map(|n| crate::folders::music_folder(n, &blacklisted)).collect();
        match sort_type.as_str() {
            "blacklistedFolders" => out.retain(|f| f["isBlacklisted"] == true),
            "whitelistedFolders" => out.retain(|f| f["isBlacklisted"] == false),
            _ => {}
        }
        Ok(out)
    })
    .await
}

/// Adds music folders and scans them; answers with the songs found in them.
pub async fn folders_add(handle: impl crate::Host, app: &App, paths: Vec<String>) -> Res<Vec<Value>> {
    // Spelled as the scan stores paths, so `E:/Music` finds the files of `E:\Music`.
    let roots: Vec<String> = paths
        .iter()
        .map(|p| std::path::Path::new(p).components().collect::<std::path::PathBuf>().to_string_lossy().into_owned())
        .collect();
    let scan_roots = roots.clone();
    let (report, rows) = run_blocking(handle.clone(), move |app| {
        app.write(|db| {
            scan_roots.iter().try_for_each(|p| nemora_core::settings::add_music_folder(db, std::path::Path::new(p)))
        })
        .map_err(fail)?;
        let report = app.scan().map_err(fail)?;
        let rows = {
            let db = app.read();
            let ids: Vec<i64> = library::files(&db)
                .map_err(fail)?
                .into_iter()
                .filter(|f| scan_roots.iter().any(|p| f.path.starts_with(p.as_str())))
                .map(|f| f.variant_id)
                .collect();
            library::rows_by_id(&db, &ids).map_err(fail)?
        };
        Ok((report, rows))
    })
    .await?;
    report_partial_scan(&handle, app, &report, false);
    // songs/newSong too: the song lists listen for it, not for plain `songs` (as watch.rs tells them).
    notify(
        &handle,
        &["songs", "songs/newSong", "artists", "albums", "genres", "genres/newGenre", "userData/musicFolder"],
    );
    crate::watch::sync(&handle);
    let v = view(app);
    Ok(rows.iter().map(|r| v.song_data(r)).collect())
}

pub fn folders_remove(handle: impl crate::Host, app: &App, path: String) -> Res<()> {
    app.write(|db| nemora_core::settings::remove_music_folder(db, std::path::Path::new(&path))).map_err(fail)?;
    notify(&handle, &["songs", "artists", "albums", "genres", "userData/musicFolder"]);
    crate::watch::sync(&handle);
    Ok(())
}

/// Moves files to the recycle bin, or deletes them for good, then lets the scan notice.
pub async fn songs_delete_files(
    handle: impl crate::Host,
    app: &App,
    paths: Vec<String>,
    permanent: bool,
) -> Res<Outcome> {
    let outcome = run_blocking(handle.clone(), move |app| {
        for path in &paths {
            let result = if permanent {
                std::fs::remove_file(path).map_err(fail)
            } else {
                crate::shellops::trash_item(path.clone())
            };
            if let Err(error) = result {
                return Ok(Err(error));
            }
        }
        let report = app.scan().map_err(fail)?;
        Ok(Ok(report))
    })
    .await?;
    let report = match outcome {
        Ok(report) => report,
        Err(error) => return Ok(Outcome { message: Some(error), success: false }),
    };
    report_partial_scan(&handle, app, &report, false);
    notify(&handle, &["songs/deletedSong", "songs", "artists", "albums", "genres"]);
    Ok(Outcome { message: None, success: true })
}

/// Brings the library in line with the music folders.
pub async fn library_rescan(handle: impl crate::Host, app: &App) -> Res<Value> {
    let report = run_blocking(handle.clone(), |app| app.scan().map_err(fail)).await?;
    let partial = report_partial_scan(&handle, app, &report, false);
    let changed = report.added + report.updated + report.restored + report.missing > 0;
    if changed {
        notify(&handle, &["songs", "artists", "albums", "genres", "playlists", "userData/musicFolder"]);
    }
    // Re-sync the OS watcher so a folder that came back online is watched again.
    crate::watch::sync(&handle);
    Ok(json!({
        "files": report.files, "added": report.added, "updated": report.updated,
        "restored": report.restored, "missing": report.missing, "failed": report.failed.len(),
        "partial": partial, "issues": report.issues.len(),
    }))
}

/// Per-song listening data in the 1.x shape: totals and day counts grouped by year.
pub async fn library_listening(handle: impl crate::Host, song_ids: Vec<String>) -> Res<Vec<Value>> {
    run_blocking(handle, move |app| {
        let raw = {
            let db = app.read();
            let mut entries = Vec::with_capacity(song_ids.len());
            for id in song_ids {
                let song = parse_view_id(&id).0;
                let days = nemora_core::stats::song_days(&db, song).map_err(fail)?;
                let totals = nemora_core::stats::song_totals(&db, song).map_err(fail)?;
                entries.push((id, days, totals));
            }
            entries
        };
        let mut out = Vec::with_capacity(raw.len());
        for (id, days, totals) in raw {
            let mut by_year: HashMap<i64, Vec<(i64, i64)>> = HashMap::new();
            for (day, plays) in days {
                let Some(d) = nemora_core::time::parse_day(&day) else { continue };
                let (y, _, _) = nemora_core::time::civil_from_days(d);
                by_year.entry(y).or_default().push((d * 86_400_000, plays));
            }
            let mut years: Vec<_> = by_year.into_iter().collect();
            years.sort_by_key(|(y, _)| *y);
            out.push(json!({
                "songId": id,
                "skips": totals.skips,
                "fullListens": totals.full,
                "inNoOfPlaylists": 0,
                "listens": years.into_iter().map(|(year, listens)| json!({ "year": year, "listens": listens })).collect::<Vec<_>>(),
                "seeks": [],
            }));
        }
        Ok(out)
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_artist_without_pictures_is_noted_until_some_come() {
        let dir = std::env::temp_dir().join(format!("nemora-artist-pictures-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let app = App::open(&dir).unwrap();
        keep_artist_without_pictures(&app, "Band", 1_000).unwrap();
        keep_artist_without_pictures(&app, "Other", 2_000).unwrap();
        assert_eq!(artists_without_pictures(&app.read()).unwrap().get("Band"), Some(&1_000));
        let before = app.revision();
        let pictures = json!({ "picture_small": "s", "picture_medium": "m", "found_by": "spotify" });
        keep_online_artworks(&app, "Band", pictures).unwrap();
        assert_eq!(online_artists(&app.read()).unwrap()["Band"].found_by.as_deref(), Some("spotify"));
        let without = artists_without_pictures(&app.read()).unwrap();
        assert_eq!(without.keys().collect::<Vec<_>>(), ["Other"]);
        assert_eq!(app.revision(), before, "the lists' caches stay");
        drop(app);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn an_artists_page_is_kept_apart_from_the_user_data() {
        let dir = std::env::temp_dir().join(format!("nemora-artist-page-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let app = App::open(&dir).unwrap();
        assert_eq!(spotify_artist_page(&app.read(), "Band").unwrap(), None);
        let page = json!({ "listeners": "12 monthly listeners", "about": "They play." });
        let page = SpotifyArtistPage::read("0aBcDeFgHiJkLmNoPqRsTu", &page, None, 7);
        let before = app.revision();
        keep_spotify_artist_page(&app, "Band", &page).unwrap();
        assert_eq!(spotify_artist_page(&app.read(), "Band").unwrap(), Some(page));
        assert_eq!(spotify_artist_page(&app.read(), "Other").unwrap(), None);
        assert_eq!(app.revision(), before, "the lists' caches stay");
        let user = nemora_app::user_data::get(&app.read()).unwrap();
        assert!(user.as_object().unwrap().keys().all(|key| !key.starts_with("artistPage.")), "{user}");
        drop(app);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn newest_lists_the_newest_songs_first() {
        // "Newest" and Home's Recently Added send `dateAddedAscending`; "Oldest" sends the other.
        assert_eq!(song_sort(Some("dateAddedAscending"), "2026-10-01"), SongSort::AddedDesc);
        assert_eq!(song_sort(Some("dateAddedDescending"), "2026-10-01"), SongSort::AddedAsc);
    }

    fn write_minimal_wav(path: &std::path::Path, half_period: usize) {
        let samples = 4410usize;
        let data_bytes = (samples * 4) as u32;
        let mut buf = Vec::with_capacity(44 + data_bytes as usize);
        buf.extend_from_slice(b"RIFF");
        buf.extend_from_slice(&(36 + data_bytes).to_le_bytes());
        buf.extend_from_slice(b"WAVEfmt ");
        buf.extend_from_slice(&16u32.to_le_bytes());
        buf.extend_from_slice(&1u16.to_le_bytes());
        buf.extend_from_slice(&2u16.to_le_bytes());
        buf.extend_from_slice(&44100u32.to_le_bytes());
        buf.extend_from_slice(&(44100u32 * 4).to_le_bytes());
        buf.extend_from_slice(&4u16.to_le_bytes());
        buf.extend_from_slice(&16u16.to_le_bytes());
        buf.extend_from_slice(b"data");
        buf.extend_from_slice(&data_bytes.to_le_bytes());
        let period = half_period.max(2);
        for i in 0..samples {
            let v: i16 = if (i / period).is_multiple_of(2) { 16000 } else { -16000 };
            buf.extend_from_slice(&v.to_le_bytes());
            buf.extend_from_slice(&v.to_le_bytes());
        }
        std::fs::write(path, buf).unwrap();
    }

    #[test]
    fn playlist_add_reports_counts_dedups_batch_and_rejects_missing_playlist() {
        let dir = std::env::temp_dir().join(format!("nemora-s3-playlist-add-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let music = dir.join("music");
        std::fs::create_dir_all(&music).unwrap();
        write_minimal_wav(&music.join("one.wav"), 10);
        write_minimal_wav(&music.join("two.wav"), 17);

        let app = App::open(&dir).unwrap();
        let (s1, s2, s1_version, playlist_id) = app
            .write(|db| {
                nemora_core::scan::scan_folders(db, &app.covers, std::slice::from_ref(&music))?;
                let page = library::songs(db, &SongScope::All, &SongSort::TitleAsc, 0, 10)?;
                assert_eq!(page.rows.len(), 2);
                let s1 = page.rows[0].song_id.clone();
                let s2 = page.rows[1].song_id.clone();
                let vid = nemora_core::versions::create(
                    db,
                    &s1,
                    &nemora_core::versions::Version {
                        id: 0,
                        song_id: s1.clone(),
                        name: "Slowed".into(),
                        semitones: -2.0,
                        keep_pitch: false,
                        reverb: 0.2,
                        size: "hall".into(),
                    },
                )?;
                let pid = playlists::create(db, "Mix")?;
                Ok((s1, s2, format!("{}:v{vid}", page.rows[0].song_id), pid))
            })
            .unwrap();

        // Missing playlist returns clear error before any insert
        let missing = add_songs_to_playlist_inner(&app, "does-not-exist", std::slice::from_ref(&s1));
        assert_eq!(missing.unwrap_err(), "PLAYLIST_NOT_FOUND");

        // Batch with input duplicates adds each base song once and keeps batch duplicates separate from alreadyPresent
        let first = add_songs_to_playlist_inner(&app, &playlist_id, &[s1.clone(), s1_version, s2.clone()]).unwrap();
        assert_eq!(first, PlaylistAddResult { added: 2, already_present: 0, playlist_id: playlist_id.clone() });

        // Re-adding existing songs plus input duplicates reports already_present cleanly and adds 0
        let second = add_songs_to_playlist_inner(&app, &playlist_id, &[s1.clone(), s1.clone()]).unwrap();
        assert_eq!(second, PlaylistAddResult { added: 0, already_present: 1, playlist_id: playlist_id.clone() });

        // Favorites counts new vs already-present hearts
        let fav1 = add_songs_to_playlist_inner(&app, "Favorites", &[s1.clone(), s1.clone()]).unwrap();
        assert_eq!(fav1, PlaylistAddResult { added: 1, already_present: 0, playlist_id: "Favorites".into() });
        let fav2 = add_songs_to_playlist_inner(&app, "Favorites", &[s1, s2]).unwrap();
        assert_eq!(fav2, PlaylistAddResult { added: 1, already_present: 1, playlist_id: "Favorites".into() });

        // Empty selection is a clean no-op
        let empty = add_songs_to_playlist_inner(&app, &playlist_id, &[]).unwrap();
        assert_eq!(empty, PlaylistAddResult { added: 0, already_present: 0, playlist_id });

        drop(app);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn d1_library_songs_and_keys_share_order_revision_and_range_normalization() {
        let dir = std::env::temp_dir().join(format!("nemora-d1-cmd-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let music = dir.join("music");
        std::fs::create_dir_all(&music).unwrap();
        write_minimal_wav(&music.join("a_track.wav"), 8);
        write_minimal_wav(&music.join("b_track.wav"), 13);
        write_minimal_wav(&music.join("c_track.wav"), 21);

        let app = App::open(&dir).unwrap();
        app.write(|db| {
            nemora_core::scan::scan_folders(db, &app.covers, std::slice::from_ref(&music))?;
            Ok(())
        })
        .unwrap();

        let full = library_songs_inner(&app, Some("aToZ"), Some("notSelected"), None, None, "2026-12-13").unwrap();
        let keys = library_song_keys_inner(&app, Some("aToZ"), Some("notSelected"), None, None, "2026-12-13").unwrap();
        let full_rev = full["revision"].as_u64().unwrap();
        assert_eq!(keys.revision, full_rev);
        assert_eq!(keys.total, 3);
        assert_eq!(keys.start, 0);
        assert_eq!(keys.end, 3);
        let full_ids: Vec<String> =
            full["data"].as_array().unwrap().iter().map(|r| r["songId"].as_str().unwrap().to_owned()).collect();
        assert_eq!(keys.ids, full_ids);
        assert!(keys.blocked_indices.is_empty());

        // Range normalization: negative start, reversed range, past end, partial slice
        let neg = library_songs_inner(&app, Some("aToZ"), None, Some(-5), Some(2), "2026-12-13").unwrap();
        assert_eq!(
            (neg["start"].as_i64(), neg["end"].as_i64(), neg["data"].as_array().unwrap().len()),
            (Some(0), Some(2), 2)
        );
        let rev_range = library_songs_inner(&app, Some("aToZ"), None, Some(2), Some(1), "2026-12-13").unwrap();
        assert_eq!(
            (rev_range["start"].as_i64(), rev_range["end"].as_i64(), rev_range["data"].as_array().unwrap().len()),
            (Some(2), Some(2), 0)
        );
        let past_end = library_song_keys_inner(&app, Some("aToZ"), None, Some(50), Some(100), "2026-12-13").unwrap();
        assert_eq!((past_end.start, past_end.end, past_end.ids.len(), past_end.total), (3, 3, 0, 3));

        // Mutating blacklist keeps `total == 3` on `All`, but MUST bump `revision` and report `blocked_indices`
        let target_id = keys.ids[1].clone();
        app.write(|db| playlists::set_blacklisted(db, parse_view_id(&target_id).0, true)).unwrap();
        let keys_after = library_song_keys_inner(&app, Some("aToZ"), None, None, None, "2026-12-13").unwrap();
        assert_eq!(keys_after.total, 3);
        assert!(keys_after.revision > full_rev, "revision must advance even when total is unchanged");
        assert_eq!(keys_after.blocked_indices, vec![1]);

        // Adding a version bumps revision and exposes `<songId>:v<id>` (never negative numbers)
        let prev_rev = keys_after.revision;
        app.write(|db| {
            nemora_core::versions::create(
                db,
                parse_view_id(&keys.ids[0]).0,
                &nemora_core::versions::Version {
                    id: 0,
                    song_id: parse_view_id(&keys.ids[0]).0.to_owned(),
                    name: "Nightcore".into(),
                    semitones: 2.0,
                    keep_pitch: false,
                    reverb: 0.0,
                    size: "room".into(),
                },
            )?;
            Ok(())
        })
        .unwrap();
        let keys_ver = library_song_keys_inner(&app, Some("aToZ"), None, None, None, "2026-12-13").unwrap();
        assert!(keys_ver.revision > prev_rev);
        assert_eq!(keys_ver.total, 4);
        assert!(keys_ver.ids[1].contains(":v"), "expected version view id, got {:?}", keys_ver.ids);
        assert!(keys_ver.ids.iter().all(|id| !id.starts_with('-')));

        // Quiet write must NOT bump library revision
        let stable_rev = keys_ver.revision;
        app.write_quiet(|db| nemora_core::settings::set_device(db, "test.quiet", &json!(123))).unwrap();
        let keys_quiet = library_song_keys_inner(&app, Some("aToZ"), None, None, None, "2026-12-13").unwrap();
        assert_eq!(keys_quiet.revision, stable_rev);

        drop(app);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn d3_search_preview_and_song_keys_match_full_search_across_filters_and_limits() {
        let dir = std::env::temp_dir().join(format!("nemora-d3-search-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let music = dir.join("music");
        std::fs::create_dir_all(&music).unwrap();
        for i in 0..10usize {
            write_minimal_wav(&music.join(format!("alpha_track_{i:02}.wav")), 5 + i * 3);
        }

        let app = App::open(&dir).unwrap();
        app.write(|db| {
            nemora_core::scan::scan_folders(db, &app.covers, std::slice::from_ref(&music))?;
            let page = library::songs(db, &SongScope::All, &SongSort::TitleAsc, 0, 20)?;
            assert_eq!(page.total, 10);
            playlists::set_blacklisted(db, &page.rows[2].song_id, true)?;
            let pl1 = playlists::create(db, "Alpha Mix 1")?;
            let pl2 = playlists::create(db, "Alpha Mix 2")?;
            playlists::add(db, &pl1, &[(page.rows[0].song_id.clone(), None)], None)?;
            playlists::add(db, &pl2, &[(page.rows[1].song_id.clone(), None)], None)?;
            Ok(())
        })
        .unwrap();

        for filter in ["All", "Songs", "Artists", "Albums", "Playlists", "Genres"] {
            for query in ["alpha", "alhpa", "zzzz_no_match"] {
                let full = library_search_inner(&app, filter, query).unwrap();
                for limits in [
                    SearchPreviewLimits { songs: 5, artists: 2, albums: 2, playlists: 1, genres: 1 },
                    SearchPreviewLimits { songs: 5, artists: 5, albums: 4, playlists: 4, genres: 3 },
                    SearchPreviewLimits { songs: 20, artists: 12, albums: 10, playlists: 10, genres: 8 },
                ] {
                    let preview = library_search_preview_inner(&app, filter, query, limits.clone()).unwrap();
                    let full_songs = full["songs"].as_array().unwrap();
                    let prev_songs = preview["songs"].as_array().unwrap();
                    assert_eq!(preview["totals"]["songs"].as_u64().unwrap() as usize, full_songs.len());
                    assert_eq!(prev_songs, &full_songs[..limits.songs.min(full_songs.len())]);

                    let full_pl = full["playlists"].as_array().unwrap();
                    let prev_pl = preview["playlists"].as_array().unwrap();
                    assert_eq!(preview["totals"]["playlists"].as_u64().unwrap() as usize, full_pl.len());
                    assert_eq!(prev_pl, &full_pl[..limits.playlists.min(full_pl.len())]);

                    assert_eq!(preview["availableResults"], full["availableResults"]);
                    assert_eq!(preview["didYouMean"], full["didYouMean"]);
                    assert!(preview["revision"].as_u64().unwrap() >= 1);
                }

                // Compact search song keys match full search songs 1:1 in IDs, order, and blacklist flags
                let keys = library_search_song_keys_inner(&app, filter, query).unwrap();
                let full_songs = full["songs"].as_array().unwrap();
                assert_eq!(keys.total as usize, full_songs.len());
                let expected_ids: Vec<String> =
                    full_songs.iter().map(|s| s["songId"].as_str().unwrap().to_owned()).collect();
                let expected_blocked: Vec<usize> =
                    full_songs.iter().enumerate().filter(|(_, s)| s["isBlacklisted"] == true).map(|(i, _)| i).collect();
                assert_eq!(keys.ids, expected_ids);
                assert_eq!(keys.blocked_indices, expected_blocked);
            }
        }

        drop(app);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn d4_pick_preserves_order_duplicates_multi_match_and_dedups_aliases() {
        #[derive(Clone, Debug, PartialEq, Eq)]
        struct Item(&'static str, &'static str);
        let rows = vec![Item("k1", "Alpha"), Item("k2", "Shared"), Item("k3", "Shared"), Item("same", "same")];
        // [B, A, B, unknown] preserves intentional duplicates and skips unknown
        let wanted = vec!["k2".into(), "k1".into(), "k2".into(), "missing".into()];
        assert_eq!(
            pick(rows.clone(), &wanted, |r| vec![r.0, r.1]),
            vec![Item("k2", "Shared"), Item("k1", "Alpha"), Item("k2", "Shared")]
        );
        // Multiple rows matching one title keep original row order
        assert_eq!(
            pick(rows.clone(), &["Shared".into()], |r| vec![r.0, r.1]),
            vec![Item("k2", "Shared"), Item("k3", "Shared")]
        );
        // When key == title on a single row, that row is emitted once (not twice)
        assert_eq!(pick(rows, &["same".into()], |r| vec![r.0, r.1]), vec![Item("same", "same")]);
    }

    #[test]
    fn d4_targeted_group_and_playlist_reads_match_full_catalog_byte_for_byte() {
        let dir = std::env::temp_dir().join(format!("nemora-d4-reads-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let music = dir.join("music");
        std::fs::create_dir_all(&music).unwrap();
        let a = music.join("a.wav");
        let b = music.join("b.wav");
        let c = music.join("c.wav");
        write_minimal_wav(&a, 7);
        write_minimal_wav(&b, 11);
        write_minimal_wav(&c, 19);

        let app = App::open(&dir).unwrap();
        let (s1, s2, pl_a, pl_b) = app
            .write(|db| {
                nemora_core::scan::scan_folders(db, &app.covers, std::slice::from_ref(&music))?;
                let page = library::songs(db, &SongScope::All, &SongSort::TitleAsc, 0, 10)?;
                let s1 = page.rows[0].song_id.clone();
                let s2 = page.rows[1].song_id.clone();
                playlists::set_favorite(db, &s1, true)?;
                let pl_a = playlists::create(db, "Playlist A")?;
                let pl_b = playlists::create(db, "Playlist B")?;
                playlists::add(db, &pl_a, &[(s1.clone(), None)], None)?;
                playlists::add(db, &pl_b, &[(s2.clone(), None)], None)?;
                nemora_core::settings::set_device(db, "playlists.rediscover", &json!([s1]))?;
                Ok((s1, s2, pl_a, pl_b))
            })
            .unwrap();
        let _ = (s1, s2);

        let albums_idx = app.albums_index().unwrap();
        let db = app.read();
        let v = view(&app);

        // Full vs targeted playlists: exact JSON parity for Rediscover, Favorites, History, custom, duplicates & unknown
        let full_pl = playlists_of(&db, &v, &[], None, false).unwrap();
        for key in ["Rediscover", "Favorites", "History", pl_a.as_str(), pl_b.as_str()] {
            let expected: Vec<Value> = full_pl.iter().filter(|p| p["playlistId"] == key).cloned().collect();
            let got = playlists_of(&db, &v, &[key.to_owned()], None, false).unwrap();
            assert_eq!(got, expected, "playlist mismatch for {key}");
        }
        // Duplicate wanted + unknown key
        let dup_pl =
            playlists_of(&db, &v, &[pl_b.clone(), "Rediscover".into(), pl_b.clone(), "nope".into()], None, false)
                .unwrap();
        assert_eq!(dup_pl.len(), 3);
        assert_eq!(dup_pl[0]["playlistId"], pl_b);
        assert_eq!(dup_pl[1]["playlistId"], "Rediscover");
        assert_eq!(dup_pl[2]["playlistId"], pl_b);

        // mutable_only skips system playlists even if explicitly asked
        assert!(playlists_of(&db, &v, &["Rediscover".into()], None, true).unwrap().is_empty());

        // Full vs targeted artists & genres & albums (including empty / unknown)
        let full_artists = artists_of_indexed(&db, &v, Some(&albums_idx), &[], Some("aToZ"), 0).unwrap();
        for artist in &full_artists {
            let name = artist["name"].as_str().unwrap().to_owned();
            let one = artists_of_indexed(&db, &v, Some(&albums_idx), std::slice::from_ref(&name), None, 0).unwrap();
            assert_eq!(one, vec![artist.clone()]);
        }
        assert!(
            artists_of_indexed(&db, &v, Some(&albums_idx), &["Unknown Artist".into()], None, 0).unwrap().is_empty()
        );

        let full_albums = albums_of_indexed(&db, &v, Some(&albums_idx), &[], Some("aToZ")).unwrap();
        for album in &full_albums {
            let id = album["albumId"].as_str().unwrap().to_owned();
            let one = albums_of_indexed(&db, &v, Some(&albums_idx), std::slice::from_ref(&id), None).unwrap();
            assert_eq!(one, vec![album.clone()]);
        }
        assert!(albums_of_indexed(&db, &v, Some(&albums_idx), &["nope".into()], None).unwrap().is_empty());

        let full_genres = genres_of(&db, &v, &[], Some("aToZ")).unwrap();
        for genre in &full_genres {
            let name = genre["name"].as_str().unwrap().to_owned();
            let one = genres_of(&db, &v, std::slice::from_ref(&name), None).unwrap();
            assert_eq!(one, vec![genre.clone()]);
        }
        assert!(genres_of(&db, &v, &["Unknown Genre".into()], None).unwrap().is_empty());

        drop(db);
        drop(app);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn d5_recent_searches_keeps_caches_warm_while_real_mutations_invalidate() {
        let dir = std::env::temp_dir().join(format!("nemora-d5-cache-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let music = dir.join("music");
        std::fs::create_dir_all(&music).unwrap();
        write_minimal_wav(&music.join("mgmt_track.wav"), 9);

        let app = App::open(&dir).unwrap();
        app.write(|db| {
            nemora_core::scan::scan_folders(db, &app.covers, std::slice::from_ref(&music))?;
            Ok(())
        })
        .unwrap();

        // Warm search corpus + song order + albums index
        let rev0 = app.revision();
        let before = library_search_inner(&app, "Songs", "mgmt").unwrap();
        let _ = library_songs_inner(&app, Some("aToZ"), None, Some(0), Some(50), "2026-12-13").unwrap();
        let _ = app.albums_index().unwrap();
        assert_eq!(app.derived_build_count("search"), 1);
        assert_eq!(app.derived_build_count("albums_index"), 1);

        // Identical recentSearches write (default []) -> quiet no-op, caches stay warm
        user_data_set_inner(&app, "recentSearches", &json!([])).unwrap();
        // New recentSearches value -> quiet write, caches STILL stay warm!
        user_data_set_inner(&app, "recentSearches", &json!(["mgmt"])).unwrap();
        // Window geometry quiet write -> caches stay warm!
        user_data_set_inner(&app, "windowState", &json!("maximized")).unwrap();

        assert_eq!(app.revision(), rev0);
        let after = library_search_inner(&app, "Songs", "mgmt").unwrap();
        assert_eq!(after, before);
        assert_eq!(app.derived_build_count("search"), 1, "search corpus must NOT rebuild on recentSearches");
        assert_eq!(app.derived_build_count("albums_index"), 1);
        assert_eq!(user_data::get(&app.read()).unwrap()["recentSearches"], json!(["mgmt"]));

        // Real library mutation (e.g. creating a playlist or recording a play) MUST invalidate & rebuild!
        app.write(|db| {
            playlists::create(db, "New Mgmt Mix")?;
            Ok(())
        })
        .unwrap();
        assert!(app.revision() > rev0);
        let after_mutation = library_search_inner(&app, "All", "mgmt").unwrap();
        assert_eq!(after_mutation["playlists"].as_array().unwrap().len(), 1);
        assert_eq!(app.derived_build_count("search"), 2, "real library mutation must rebuild search corpus");

        drop(app);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn h1_song_info_chunked_early_limit_matches_full_scan_on_all_edge_cases() {
        let dir = std::env::temp_dir().join(format!("nemora-h1-chunked-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let music = dir.join("music");
        std::fs::create_dir_all(&music).unwrap();
        // 24 distinct tracks so we cross the 16-item chunk boundary cleanly
        for i in 0..24 {
            write_minimal_wav(&music.join(format!("track_{i:02}.wav")), 5 + i);
        }

        let app = App::open(&dir).unwrap();
        let (all_ids, version_id, explicit_variant, blacklisted_id) = app
            .write(|db| {
                nemora_core::scan::scan_folders(db, &app.covers, std::slice::from_ref(&music))?;
                let page = library::songs(db, &SongScope::All, &SongSort::TitleAsc, 0, 50)?;
                assert_eq!(page.rows.len(), 24);
                let ids: Vec<String> = page.rows.iter().map(|r| r.song_id.clone()).collect();
                let first_vid = page.rows[1].variant_id;
                let vid = nemora_core::versions::create(
                    db,
                    &ids[2],
                    &nemora_core::versions::Version {
                        id: 0,
                        song_id: ids[2].clone(),
                        name: "Nightcore".into(),
                        semitones: 2.0,
                        keep_pitch: false,
                        reverb: 0.0,
                        size: "room".into(),
                    },
                )?;
                playlists::set_blacklisted(db, &ids[0], true)?;
                playlists::set_blacklisted(db, &ids[1], true)?;
                Ok((ids.clone(), format!("{}:v{vid}", ids[2]), format!("{}:{first_vid}", ids[1]), ids[0].clone()))
            })
            .unwrap();

        // Helper reproducing the original full-resolution behavior
        let reference =
            |ids: &[String], sort: Option<&str>, filter: Option<&str>, limit: Option<usize>, preserve: Option<bool>| {
                let db = app.read();
                let mut rows = rows_for(&db, ids).unwrap();
                let scope = song_scope(filter, None);
                if !matches!(scope, SongScope::All) {
                    rows.retain(|r| keep_song_by_scope(r, &scope));
                }
                if sort.is_some() && !preserve.unwrap_or(false) {
                    sort_rows(&mut rows, &song_sort(sort, "2026-12-01"));
                }
                if let Some(l) = limit.filter(|&l| l > 0) {
                    rows.truncate(l);
                }
                let v = view(&app);
                rows.iter().map(|r| v.song_data(r)).collect::<Vec<_>>()
            };

        // 1. Missing first ID, unknown variant, duplicates, version ID, explicit variant, gap across chunk boundary 16
        let mut mixed = vec![
            "missing-first".to_owned(),
            format!("{}:999999", all_ids[3]),
            blacklisted_id.clone(),
            explicit_variant.clone(),
            version_id.clone(),
            all_ids[4].clone(),
            all_ids[4].clone(),
        ];
        // Pad past the 16-item chunk boundary with missing IDs then valid IDs
        mixed.extend((0..12).map(|i| format!("missing-gap-{i}")));
        mixed.extend(all_ids[5..].iter().cloned());

        for (sort, filter, limit, preserve) in [
            (None, None, Some(12), Some(true)),
            (None, Some("whitelistedSongs"), Some(12), Some(true)),
            (None, Some("blacklistedSongs"), Some(2), Some(true)),
            (Some("allTimeMostListened"), None, Some(10), Some(true)), // Favorites preserves ID order even with sort_type!
            (Some("zToA"), None, Some(8), Some(false)), // Sorting branch sorts full set before truncating
            (None, None, Some(0), Some(true)),          // limit=0 returns all
            (None, None, None, Some(true)),             // limit=None returns all
            (None, None, Some(1), Some(true)),          // single item
        ] {
            let got = library_song_info_inner(&app, &mixed, sort, filter, limit, preserve, "2026-12-13").unwrap();
            let exp = reference(&mixed, sort, filter, limit, preserve);
            assert_eq!(got, exp, "mismatch for sort={sort:?} filter={filter:?} limit={limit:?} preserve={preserve:?}");
        }

        // 2. Empty list and single valid item
        assert!(library_song_info_inner(&app, &[], None, None, Some(12), Some(true), "2026-12-13").unwrap().is_empty());
        let one =
            library_song_info_inner(&app, &all_ids[3..4], None, None, Some(12), Some(true), "2026-12-13").unwrap();
        assert_eq!(one, reference(&all_ids[3..4], None, None, Some(12), Some(true)));

        // 3. Work is proportional to prefix on a long history list (400 IDs, limit 12 inspects only first chunk of 16)
        let long_history: Vec<String> = (0..400).map(|i| all_ids[3 + (i % 20)].clone()).collect();
        let (chunked_rows, inspected) = {
            let db = app.read();
            resolve_song_info_chunked(&db, &long_history, &SongScope::All, 12).unwrap()
        };
        assert_eq!(chunked_rows.len(), 12);
        assert_eq!(inspected, 16, "early limit must stop after first chunk without scanning all 400 IDs");

        drop(app);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn h2_library_counts_matches_five_full_endpoints_across_all_edge_cases() {
        let dir = std::env::temp_dir().join(format!("nemora-h2-counts-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let root_a = dir.join("root_a");
        let root_b = dir.join("root_b");
        let excluded_sub = root_a.join("hidden");
        std::fs::create_dir_all(&excluded_sub).unwrap();
        std::fs::create_dir_all(&root_b).unwrap();

        let app = App::open(&dir).unwrap();
        let assert_matches_five = |label: &str| {
            let got = library_counts_inner(&app).unwrap();
            let songs_val = library_songs_inner(&app, Some("aToZ"), None, None, None, "2026-12-13").unwrap();
            let expected_songs = songs_val["data"].as_array().unwrap().len();
            let albums_idx = app.albums_index().unwrap();
            let db = app.read();
            let v = view(&app);
            let expected_artists = artists_of_indexed(&db, &v, Some(&albums_idx), &[], Some("aToZ"), 0).unwrap().len();
            let expected_albums = albums_of_indexed(&db, &v, Some(&albums_idx), &[], Some("aToZ")).unwrap().len();
            let expected_genres = genres_of(&db, &v, &[], Some("aToZ")).unwrap().len();
            let expected_playlists = playlists_of(&db, &v, &[], None, false).unwrap().len();
            drop(db);
            assert_eq!(
                got,
                LibraryCounts {
                    songs: expected_songs,
                    artists: expected_artists,
                    albums: expected_albums,
                    genres: expected_genres,
                    playlists: expected_playlists,
                },
                "count mismatch at stage: {label}"
            );
            got
        };

        // 1. Empty profile: 0/0/0/0, 3 system playlists
        let empty = assert_matches_five("empty profile");
        assert_eq!(empty, LibraryCounts { songs: 0, artists: 0, albums: 0, genres: 0, playlists: 3 });

        // 2. Populated profile: copies, extra variants, versions, two same-title albums with
        // different album_artists, empty custom playlist, excluded subfolder
        let f1 = root_a.join("one.wav");
        let f1_variant = root_a.join("one_retagged.wav");
        let f1_copy = root_a.join("one_copy.wav");
        let f2 = root_a.join("two.wav");
        let f3 = excluded_sub.join("three.wav");
        let f4 = root_b.join("four.wav");
        write_minimal_wav(&f1, 7);
        write_minimal_wav(&f2, 11);
        write_minimal_wav(&f3, 17);
        write_minimal_wav(&f4, 23);
        std::fs::copy(&f1, &f1_variant).unwrap();
        nemora_core::tags::write_tags(
            &f1,
            &nemora_core::tags::TagEdit {
                title: "One".into(),
                artists: vec!["Alpha".into()],
                album_artists: vec!["Alpha".into()],
                album: Some("Greatest Hits".into()),
                genres: vec!["Rock".into()],
                ..Default::default()
            },
        )
        .unwrap();
        // Exact copy of f1 (same audio + same tags -> merged into 1 variant)
        std::fs::copy(&f1, &f1_copy).unwrap();
        // Second tag variant of f1 (same audio, different title -> separate variant row)
        nemora_core::tags::write_tags(
            &f1_variant,
            &nemora_core::tags::TagEdit {
                title: "One (Alt)".into(),
                artists: vec!["Alpha".into()],
                album_artists: vec!["Alpha".into()],
                album: Some("Greatest Hits".into()),
                genres: vec!["Rock".into()],
                ..Default::default()
            },
        )
        .unwrap();
        // Same album title "Greatest Hits" with different album_artist -> must count as 2 albums
        nemora_core::tags::write_tags(
            &f2,
            &nemora_core::tags::TagEdit {
                title: "Two".into(),
                artists: vec!["Beta".into()],
                album_artists: vec!["Beta".into()],
                album: Some("Greatest Hits".into()),
                genres: vec!["Jazz".into()],
                ..Default::default()
            },
        )
        .unwrap();

        app.write(|db| {
            nemora_core::settings::add_music_folder(db, &root_a)?;
            nemora_core::settings::add_music_folder(db, &root_b)?;
            nemora_core::scan::scan_folders(db, &app.covers, &[root_a.clone(), root_b.clone()])?;
            let page = library::songs(db, &SongScope::All, &SongSort::TitleAsc, 0, 20)?;
            let s1 = page.rows.iter().find(|r| r.title == "One").expect("One track present").song_id.clone();
            // Add a version of s1 ("One")
            nemora_core::versions::create(
                db,
                &s1,
                &nemora_core::versions::Version {
                    id: 0,
                    song_id: s1.clone(),
                    name: "Slowed".into(),
                    semitones: -2.0,
                    keep_pitch: false,
                    reverb: 0.1,
                    size: "room".into(),
                },
            )?;
            // Create an empty custom playlist and a deleted custom playlist
            let _empty_pl = playlists::create(db, "Empty Custom")?;
            let del_pl = playlists::create(db, "To Delete")?;
            playlists::delete(db, &del_pl)?;
            // Exclude subfolder
            nemora_core::settings::set_folder_excluded(db, &excluded_sub.to_string_lossy(), true)?;
            Ok(())
        })
        .unwrap();

        let populated = assert_matches_five(
            "populated with versions, duplicate-title albums, excluded folder, empty+deleted playlists",
        );
        assert_eq!(populated.albums, 2, "two same-title albums with different album_artists must count as 2");
        assert_eq!(populated.playlists, 4, "3 system + 1 live empty custom (deleted excluded)");
        assert_eq!(populated.songs, 6, "5 present variants (f1, f1_variant, f2, f3, f4) + 1 version");

        // 3. Delete one file (f4) and rescan -> counts shrink by 1
        std::fs::remove_file(&f4).unwrap();
        app.scan().unwrap();
        let after_delete = assert_matches_five("after deleting f4");
        assert_eq!(after_delete.songs, populated.songs - 1);

        // 4. S5 partial scan: rename root_b away (inaccessible) -> existing rows stay protected; restore -> still exact
        let offline_b = dir.join("root_b_offline");
        std::fs::rename(&root_b, &offline_b).unwrap();
        let report_partial = app.scan().unwrap();
        assert!(report_partial.is_partial());
        assert_matches_five("during S5 inaccessible root");
        std::fs::rename(&offline_b, &root_b).unwrap();
        let report_back = app.scan().unwrap();
        assert!(!report_back.is_partial());
        assert_matches_five("after S5 root returns");

        // 5. Delete the last remaining files of s1 ("One" + copy + alt variant) -> drops both variants AND its version
        std::fs::remove_file(&f1).unwrap();
        std::fs::remove_file(&f1_copy).unwrap();
        std::fs::remove_file(&f1_variant).unwrap();
        app.scan().unwrap();
        let after_version_gone = assert_matches_five("after removing last files of song with version");
        assert_eq!(after_version_gone.songs, after_delete.songs - 3);
        assert_eq!(after_version_gone.albums, 1);

        drop(app);
        let _ = std::fs::remove_dir_all(&dir);
    }
}

/// PLAN/21: the typed answers write the same JSON, byte for byte, as the untyped ones did.
#[cfg(test)]
mod typed_answers {
    use super::*;

    fn same(typed: impl serde::Serialize, untyped: Value) {
        assert_eq!(serde_json::to_string(&typed).unwrap(), serde_json::to_string(&untyped).unwrap());
    }

    #[test]
    fn as_the_untyped_answers_wrote_them() {
        let (likes, dislikes) = (vec!["a".to_owned()], vec!["b".to_owned(), "c".to_owned()]);
        same(
            LikesChanged { dislikes: dislikes.clone(), likes: likes.clone() },
            json!({ "likes": likes, "dislikes": dislikes }),
        );
        same(Success { success: false }, json!({ "success": false }));
        same(Count { count: 7 }, json!({ "count": 7 }));
        same(
            StoredLyrics { source: "lrclib".into(), synced: true, text: "[00:01.00]x".into() },
            json!({ "synced": true, "text": "[00:01.00]x", "source": "lrclib" }),
        );
        same(Outcome { message: None, success: true }, json!({ "success": true }));
        same(Outcome { message: Some("no".into()), success: false }, json!({ "success": false, "message": "no" }));
        same(
            crate::lyrics_library::LyricsLibraryStatus { done: 3, error: None, running: true, total: 9 },
            json!({ "done": 3, "total": 9, "running": true, "error": Option::<String>::None }),
        );
        same(
            crate::energy::EnergyStatus { analysed: 2, running: false, total: 5 },
            json!({ "analysed": 2, "total": 5, "running": false }),
        );
        same(
            crate::duels::SkipContext {
                counted: 4,
                current: Some(crate::duels::ListeningNow { browsing: false, listening: 0.75 }),
                ignored: 1,
            },
            json!({ "counted": 4, "ignored": 1, "current": json!({ "browsing": false, "listening": 0.75 }) }),
        );
        same(
            crate::duels::SkipContext { counted: 0, current: None, ignored: 0 },
            json!({ "counted": 0, "ignored": 0, "current": Option::<Value>::None }),
        );
    }
}
