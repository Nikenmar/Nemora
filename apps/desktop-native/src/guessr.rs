//! Song Guessr as its window asks for it: the pools, the song of a round, what a guess may mean and the
//! game as it was saved.

use std::collections::HashSet;
use std::path::PathBuf;

use gpui_kit::SharedString;
use nemora_app::guessr::{STORAGE_KEY, Song, State};
use nemora_app::store;
use nemora_core::library::SongRow;
use nemora_shell::guessr::{self, Pool, PoolKind};

use crate::shelf::Reader;
use crate::songs::ROW_THUMB;
use crate::things::CARD_THUMB;

/// How many songs a question for a guess gives.
pub const PAGE: usize = 40;

/// A song to guess, or one a guess may mean.
#[derive(Debug, Clone, PartialEq)]
pub struct Track {
    pub song: Song,
    pub album: Option<SharedString>,
    pub path: Option<PathBuf>,
    pub cover: Option<PathBuf>,
}

impl Track {
    fn new(row: &SongRow, reader: &Reader, thumb: u32) -> Self {
        let song = Song { song_id: guessr::id_of(row), title: row.title.clone(), artists: row.artists.clone() };
        Self {
            song,
            album: row.album.clone().filter(|album| !album.is_empty()).map(Into::into),
            path: row.path.clone().map(PathBuf::from),
            cover: reader.cover(row.cover_hash.as_deref(), thumb),
        }
    }

    pub fn artists(&self) -> Option<String> {
        (!self.song.artists.is_empty()).then(|| self.song.artists.join(", "))
    }
}

/// Where the songs to guess are taken from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Source {
    pub kind: PoolKind,
    /// Of the playlist, the genre, the artist or the album.
    pub id: Option<String>,
}

pub fn pools(reader: &Reader) -> Result<Vec<Pool>, String> {
    let index = reader.guessr()?;
    reader.db(|db| guessr::pools(db, &index))
}

/// A song to guess that is none of those asked `lately`, while there are others.
pub fn draw(reader: &Reader, source: &Source, lately: &[String]) -> Result<Option<Track>, String> {
    let (index, lately) = (reader.guessr()?, lately.iter().map(String::as_str).collect::<HashSet<_>>());
    let drawn = reader.db(|db| guessr::draw(db, &index, source.kind, source.id.as_deref(), &lately))?;
    Ok(drawn.map(|(row, _)| Track::new(row, reader, CARD_THUMB)))
}

/// The song with this title, for the stand.
pub fn of_title(reader: &Reader, title: &str) -> Result<Option<Track>, String> {
    let index = reader.guessr()?;
    let (rows, _) = guessr::search(&index, title, PAGE, 0);
    Ok(rows.into_iter().find(|row| row.title == title).map(|row| Track::new(row, reader, CARD_THUMB)))
}

/// The songs a guess may mean, the likeliest first, from this one on, and how many there are.
pub fn find(reader: &Reader, words: &str, from: usize) -> Result<(Vec<Track>, usize), String> {
    let index = reader.guessr()?;
    let (rows, count) = guessr::search(&index, words, PAGE, from);
    Ok((rows.into_iter().map(|row| Track::new(row, reader, ROW_THUMB)).collect(), count))
}

pub fn saved(reader: &Reader) -> Result<State, String> {
    Ok(reader.db(|db| store::local_text(db, STORAGE_KEY))?.map(|text| State::load(&text)).unwrap_or_default())
}

/// The moment of a song its listener goes back to most, in milliseconds.
pub fn moment(reader: &Reader, song: &str) -> Result<Option<i64>, String> {
    let song = nemora_app::songs::parse_view_id(song).0;
    Ok(reader.db(|db| nemora_core::plays::moments(db, song))?.first().map(|(at, _)| *at))
}
