//! What the library gathers its songs into: artists, albums, genres and playlists, each as a card of
//! a page shows it, and the songs of any of them.

use std::collections::{HashMap, HashSet};
use std::hash::{BuildHasher, RandomState};
use std::path::PathBuf;

use gpui_kit::{App, AppContext, Rgba, SharedString};
use nemora_core::color::cover_glow;
use nemora_core::library::{self, Group, Member, NameSort, NamedRow};
use nemora_core::palette::{DEFAULT_PALETTE, Palette};
use nemora_core::playlists;
use nemora_core::search::fold;
use nemora_shell::commands::{self, RawPlaylist};
use nemora_shell::view::view_id;

use crate::covers::Stock;
use crate::data::Mosaic;
use crate::navigation::Page;
use crate::online::Online;
use crate::parts::Parts;
use crate::player::Source;
use crate::selection::Kind;
use crate::shelf::Reader;
use crate::songs;

/// The thumbnail the cards and the banners use (`covers.rs`, `THUMB_SIZES`).
pub const CARD_THUMB: u32 = 512;
/// The most covers a mosaic is made of.
const MOSAIC: usize = 10;

/// The playlists the application keeps by itself.
pub fn is_system(playlist: &str) -> bool {
    matches!(playlist, "Favorites" | "History" | "Rediscover")
}

impl Kind {
    /// The view's word for one of them, which its names, its queues and its texts are made of.
    pub fn noun(self) -> &'static str {
        match self {
            Kind::Songs => "song",
            Kind::Artists => "artist",
            Kind::Albums => "album",
            Kind::Genres => "genre",
            Kind::Playlists => "playlist",
            Kind::Folders => "folder",
        }
    }

    pub fn page(self, id: &str) -> Page {
        let id = id.to_owned();
        match self {
            Kind::Songs => Page::Song { id },
            Kind::Artists => Page::Artist { id },
            Kind::Albums => Page::Album { id },
            Kind::Genres => Page::Genre { id },
            Kind::Playlists => Page::Playlist { id },
            Kind::Folders => Page::Folder { path: id },
        }
    }

    pub fn source(self, id: &str) -> Source {
        Source::of(self.noun(), id)
    }

    /// The picture of one that has none.
    pub fn stock(self) -> Stock {
        match self {
            Kind::Songs => Stock::Song,
            Kind::Artists => Stock::Artist,
            Kind::Albums => Stock::Album,
            Kind::Genres => Stock::Genre,
            Kind::Playlists => Stock::Playlist,
            Kind::Folders => Stock::Folder,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Thing {
    pub id: SharedString,
    pub title: SharedString,
    /// Of an album. A name is the artist's id too.
    pub artists: Vec<SharedString>,
    pub year: Option<i64>,
    pub song_count: usize,
    pub cover: Option<PathBuf>,
    /// Of an artist, from the internet; shown before the cover.
    pub online: Option<Online>,
    pub stock: Stock,
    /// The covers of some of a playlist's songs, shown instead of its own; empty when it shows that.
    pub mosaic: Vec<Option<PathBuf>>,
    /// The colour of a genre's card, from its cover.
    pub glow: Option<Rgba>,
    /// Of an artist.
    pub is_liked: bool,
    /// Of a playlist: it stands before the others.
    pub is_pinned: bool,
    /// Of a playlist, in milliseconds since the epoch.
    pub created_at: i64,
}

impl Thing {
    fn new(kind: Kind, id: impl Into<SharedString>, title: impl Into<SharedString>, song_count: usize) -> Self {
        Self {
            id: id.into(),
            title: title.into(),
            artists: Vec::new(),
            year: None,
            song_count,
            cover: None,
            online: None,
            stock: kind.stock(),
            mosaic: Vec::new(),
            glow: None,
            is_liked: false,
            is_pinned: false,
            created_at: 0,
        }
    }

    fn named(kind: Kind, row: &NamedRow, song_count: usize, reader: &Reader) -> Self {
        Self {
            cover: reader.cover(row.cover_hash.as_deref(), CARD_THUMB),
            ..Self::new(kind, row.name.clone(), row.name.clone(), song_count)
        }
    }

    /// One the library has nothing of but a name.
    pub fn unknown(kind: Kind, name: impl Into<SharedString>) -> Self {
        let name = name.into();
        Self::new(kind, name.clone(), name, 0)
    }

    fn playlist(raw: RawPlaylist, reader: &Reader) -> Self {
        let stock = match raw.id.as_str() {
            "Favorites" => Stock::Favorites,
            "History" => Stock::History,
            "Rediscover" => Stock::Rediscover,
            _ => Stock::Playlist,
        };
        Self {
            cover: reader.cover(raw.cover.as_deref(), CARD_THUMB),
            stock,
            created_at: raw.created_at,
            ..Self::new(Kind::Playlists, raw.id, raw.name, raw.songs.len())
        }
    }
}

/// All of a kind in an order of the view's, or those with these ids in theirs.
fn read(reader: &Reader, kind: Kind, ids: Option<&[String]>, sort: &str) -> Result<Vec<Thing>, String> {
    if ids.is_some_and(<[String]>::is_empty) {
        return Ok(Vec::new());
    }
    let wanted = ids.unwrap_or_default();
    let in_order = |rows: Vec<NamedRow>| -> Vec<NamedRow> {
        if ids.is_none() {
            return rows;
        }
        wanted.iter().filter_map(|id| rows.iter().find(|row| row.name == *id).cloned()).collect()
    };
    let name_sort = commands::name_sort(Some(sort));
    Ok(match kind {
        Kind::Albums => {
            let index = reader.albums()?;
            let chosen = commands::select_album_indices(&index, wanted, Some(sort));
            chosen
                .into_iter()
                .map(|at| {
                    let row = &index.rows[at];
                    Thing {
                        artists: row.artists.iter().map(SharedString::from).collect(),
                        year: row.year,
                        cover: reader.cover(row.cover_hash.as_deref(), CARD_THUMB),
                        ..Thing::new(kind, row.key.clone(), row.title.clone(), index.variant_ids[at].len())
                    }
                })
                .collect()
        }
        Kind::Artists => {
            let (rows, members, liked, loved, online) = reader.db(|db| {
                let (rows, members) = match ids {
                    Some(ids) => (library::artists_by_names(db, ids)?, library::members_for_artists(db, ids)?),
                    None => (library::artists(db, name_sort)?, library::members(db, Group::Artist)?),
                };
                let is_by_love = matches!(sort, "mostLovedAscending" | "mostLovedDescending");
                let loved = if is_by_love { playlists::favorites(db)? } else { Vec::new() };
                Ok((rows, members, commands::liked_artists(db)?, loved, commands::online_artists(db)?))
            })?;
            let songs = |name: &str| members.get(name).map_or(&[] as &[Member], Vec::as_slice);
            let mut things: Vec<Thing> = in_order(rows)
                .iter()
                .map(|row| Thing {
                    is_liked: liked.contains(&row.name),
                    online: online.get(&row.name).map(|pictures| reader.online(&pictures.picture_medium)),
                    ..Thing::named(kind, row, songs(&row.name).len(), reader)
                })
                .collect();
            if matches!(sort, "mostLovedAscending" | "mostLovedDescending") {
                let loved: std::collections::HashSet<String> = loved.into_iter().collect();
                things.sort_by_cached_key(|thing| {
                    songs(&thing.id).iter().filter(|song| loved.contains(&song.song_id)).count()
                });
                if sort == "mostLovedDescending" {
                    things.reverse();
                }
            }
            things
        }
        Kind::Genres => {
            let (rows, members) = reader.db(|db| {
                Ok(match ids {
                    Some(ids) => (library::genres_by_names(db, ids)?, library::members_for_genres(db, ids)?),
                    None => (library::genres(db, name_sort)?, library::members(db, Group::Genre)?),
                })
            })?;
            in_order(rows)
                .iter()
                .map(|row| Thing {
                    glow: glow(row),
                    ..Thing::named(kind, row, members.get(&row.name).map_or(0, Vec::len), reader)
                })
                .collect()
        }
        Kind::Playlists => {
            let (mut raw, pinned) =
                reader.db(|db| Ok((commands::read_raw_playlists(db, wanted, false)?, playlists::pinned(db)?)))?;
            let place = |playlist: &RawPlaylist| pinned.iter().position(|id| *id == playlist.id);
            if ids.is_some() {
                raw.sort_by_key(|playlist| wanted.iter().position(|id| *id == playlist.id));
            } else {
                commands::sort_playlists(&mut raw, sort);
                raw.sort_by_key(|playlist| place(playlist).unwrap_or(usize::MAX));
            }
            raw.into_iter()
                .map(|playlist| Thing { is_pinned: place(&playlist).is_some(), ..Thing::playlist(playlist, reader) })
                .collect()
        }
        Kind::Songs | Kind::Folders => Vec::new(),
    })
}

/// The colour of a genre's card: from its cover, or from the application's own when it has none.
fn glow(row: &NamedRow) -> Option<Rgba> {
    let palette = match (&row.cover_hash, &row.palette) {
        (None, _) => DEFAULT_PALETTE,
        (Some(_), palette) => palette.as_deref()?,
    };
    let [r, g, b] = cover_glow(&serde_json::from_str::<Palette>(palette).ok()?)?;
    Some(Rgba { r: f32::from(r) / 255.0, g: f32::from(g) / 255.0, b: f32::from(b) / 255.0, a: 1.0 })
}

/// Every one of a kind, in an order by the view's name.
pub fn all(reader: &Reader, kind: Kind, sort: &str) -> Result<Vec<Thing>, String> {
    read(reader, kind, None, sort)
}

/// Those with these ids, in this order. An album's title is an id too, of every album with it.
pub fn by_ids(reader: &Reader, kind: Kind, ids: &[String]) -> Result<Vec<Thing>, String> {
    read(reader, kind, Some(ids), "")
}

/// The playlists the user made, and which of them have this song.
pub fn made_by_user(reader: &Reader, song: Option<&str>) -> Result<(Vec<Thing>, HashSet<String>), String> {
    let raw = reader.db(|db| commands::read_raw_playlists(db, &[], true))?;
    let has = |list: &&RawPlaylist| song.is_some_and(|song| list.songs.iter().any(|id| id == song));
    let with = raw.iter().filter(has).map(|list| list.id.clone()).collect();
    Ok((raw.into_iter().map(|list| Thing::playlist(list, reader)).collect(), with))
}

/// The albums with songs of this artist, from A to Z.
pub fn albums_of(reader: &Reader, artist: &str) -> Result<Vec<Thing>, String> {
    let index = reader.albums()?;
    let albums = index.by_artist.get(artist).into_iter().flatten();
    let ids: Vec<String> = albums.map(|&at| index.rows[at].key.clone()).collect();
    by_ids(reader, Kind::Albums, &ids)
}

/// Those of these artists the library has, however their names are written there.
pub fn artists_of(reader: &Reader, names: &[String]) -> Result<Vec<Thing>, String> {
    if names.is_empty() {
        return Ok(Vec::new());
    }
    let rows = reader.db(|db| library::artists(db, NameSort::NameAsc))?;
    let known: HashMap<String, String> = rows.into_iter().map(|row| (fold::normalize(&row.name), row.name)).collect();
    let ids: Vec<String> = names.iter().filter_map(|name| known.get(&fold::normalize(name)).cloned()).collect();
    if ids.is_empty() { Ok(Vec::new()) } else { by_ids(reader, Kind::Artists, &ids) }
}

/// The covers of some of these songs, enough for any [mosaic](crate::covers::CoverCache::mosaic).
pub fn mosaic(reader: &Reader, mut songs: Vec<String>, order: Mosaic) -> Result<Vec<Option<PathBuf>>, String> {
    if order == Mosaic::Shuffled {
        let chance = RandomState::new();
        songs.sort_by_cached_key(|song| chance.hash_one(song));
    }
    songs.truncate(MOSAIC);
    let rows = reader.db(|db| commands::rows_for(db, &songs))?;
    Ok(rows.iter().map(|row| reader.cover(row.cover_hash.as_deref(), CARD_THUMB)).collect())
}

/// Gives each playlist with enough songs the covers of some of them.
pub fn lay_mosaics(reader: &Reader, playlists: &mut [Thing], order: Mosaic) -> Result<(), String> {
    let mut raw = reader.db(|db| commands::read_raw_playlists(db, &[], false))?;
    for playlist in playlists.iter_mut().filter(|playlist| playlist.song_count > 2) {
        if let Some(raw) = raw.iter_mut().find(|raw| raw.id == *playlist.id) {
            playlist.mosaic = mosaic(reader, std::mem::take(&mut raw.songs), order)?;
        }
    }
    Ok(())
}

/// The songs of these, one after another, as the player knows them.
pub fn songs_of(reader: &Reader, kind: Kind, ids: &[String]) -> Result<Vec<String>, String> {
    if ids.is_empty() {
        return Ok(Vec::new());
    }
    let named = |song: &Member| view_id(&song.song_id, song.variant_id, song.is_primary);
    Ok(match kind {
        Kind::Songs => ids.to_vec(),
        Kind::Albums => {
            let index = reader.albums()?;
            let chosen = commands::select_album_indices(&index, ids, None);
            let variants: Vec<i64> = chosen.iter().flat_map(|&at| index.variant_ids[at].iter().copied()).collect();
            let songs = reader.db(|db| library::members_by_variant_ids(db, &variants))?;
            variants.iter().filter_map(|variant| songs.get(variant)).map(named).collect()
        }
        Kind::Artists | Kind::Genres => {
            let songs = reader.db(|db| match kind {
                Kind::Artists => library::members_for_artists(db, ids),
                _ => library::members_for_genres(db, ids),
            })?;
            ids.iter().filter_map(|id| songs.get(id)).flatten().map(named).collect()
        }
        Kind::Playlists => {
            let mut raw = reader.db(|db| commands::read_raw_playlists(db, ids, false))?;
            raw.sort_by_key(|playlist| ids.iter().position(|id| *id == playlist.id));
            raw.into_iter().flat_map(|playlist| playlist.songs).collect()
        }
        Kind::Folders => crate::folders::songs_of(reader, ids)?,
    })
}

/// What plays from these: their songs without the blocked ones, each once.
pub fn playable(reader: &Reader, kind: Kind, ids: &[String]) -> Result<Vec<String>, String> {
    let mut known = std::collections::HashSet::new();
    let mut songs = songs_of(reader, kind, ids)?;
    songs.retain(|song| known.insert(song.clone()));
    let rows = songs::by_ids(reader, &songs)?;
    Ok(songs::playable(&rows))
}

/// Gives `then` what plays from these, read on another thread.
pub fn with_songs(
    kind: Kind,
    ids: Vec<String>,
    parts: &Parts,
    cx: &mut App,
    then: impl FnOnce(Vec<String>, &Parts, &mut App) + 'static,
) {
    let store = parts.shelf.read(cx).store().clone();
    let reading = cx.background_spawn(async move { store.read(|reader| playable(reader, kind, &ids)) });
    let parts = parts.clone();
    cx.spawn(async move |cx| match reading.await {
        Ok(songs) => cx.update(|cx| then(songs, &parts, cx)),
        Err(error) => log::warn!("the songs of a {}: {error}", kind.noun()),
    })
    .detach();
}
