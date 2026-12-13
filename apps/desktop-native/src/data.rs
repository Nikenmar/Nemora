//! What the G1 probe shows, read from a Nemora profile through the core: the Songs list in its
//! default order (A to Z, every song) and the playing song.
//!
//! The profile is opened read-only. The stand passes a copy of the reference profile
//! (docs/gpui/03-parity.md, section 1), never the user's own.

use std::path::{Path, PathBuf};

use nemora_core::covers::CoverStore;
use nemora_core::db::Db;
use nemora_core::library::{self, SongRow, SongScope, SongSort};

/// The thumbnail the Songs rows and the player bar use (`covers.rs`, `THUMB_SIZES`).
const ROW_THUMB: u32 = 128;

/// One row of the Songs list, as the web view prints it.
#[derive(Debug, Clone, PartialEq)]
pub struct SongItem {
    pub title: String,
    pub artists: String,
    pub album: String,
    pub year: String,
    pub duration: String,
    pub cover: Option<PathBuf>,
}

/// The song in the player bar and how far into it the player is.
#[derive(Debug, Clone, PartialEq)]
pub struct NowPlaying {
    pub title: String,
    pub artists: String,
    pub cover: Option<PathBuf>,
    pub position_ms: i64,
    pub duration_ms: i64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Library {
    pub songs: Vec<SongItem>,
    pub now_playing: Option<NowPlaying>,
}

/// `mm:ss` as the view writes durations (`calculateTime`): minutes padded to two digits.
pub fn clock(ms: i64) -> String {
    let seconds = ms.max(0) / 1000;
    format!("{:02}:{:02}", seconds / 60, seconds % 60)
}

fn item(row: &SongRow, covers: &CoverStore) -> SongItem {
    SongItem {
        title: row.title.clone(),
        artists: row.artists.join(", "),
        album: row.album.clone().unwrap_or_default(),
        year: row.year.map(|year| year.to_string()).unwrap_or_default(),
        duration: clock(row.duration_ms),
        cover: cover(row, covers),
    }
}

fn cover(row: &SongRow, covers: &CoverStore) -> Option<PathBuf> {
    let hash = row.cover_hash.as_deref()?;
    let path = covers.thumbnail_path(hash, ROW_THUMB);
    path.is_file().then_some(path)
}

/// Reads the whole Songs list and, if `playing` names a song title, the player bar's song at
/// `progress` (0..1) of its length, as the stand sets it (`shots.mjs`: 40% in).
pub fn load(profile: &Path, playing: Option<&str>, progress: f64) -> Result<Library, String> {
    let db = Db::open_read_only(&profile.join("nemora.db")).map_err(|e| format!("open the profile: {e}"))?;
    let covers = CoverStore::new(profile.join("covers"));
    let page = library::songs(&db, &SongScope::All, &SongSort::TitleAsc, 0, i64::MAX)
        .map_err(|e| format!("read the songs: {e}"))?;
    let now_playing = playing.and_then(|title| {
        page.rows.iter().find(|row| row.title == title).map(|row| NowPlaying {
            title: row.title.clone(),
            artists: row.artists.join(", "),
            cover: cover(row, &covers),
            position_ms: ((row.duration_ms as f64 / 1000.0 * progress).round() * 1000.0) as i64,
            duration_ms: row.duration_ms,
        })
    });
    Ok(Library { songs: page.rows.iter().map(|row| item(row, &covers)).collect(), now_playing })
}

#[cfg(test)]
mod tests {
    use super::clock;

    #[test]
    fn durations_read_as_the_view_writes_them() {
        assert_eq!(clock(182_400), "03:02");
        assert_eq!(clock(59_999), "00:59");
        assert_eq!(clock(3_725_000), "62:05");
    }
}
