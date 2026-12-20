//! Data and side-effect seam for the network subsystem
//! (`apps/desktop/src/platform/core/net/repository.ts`, `blacklist/isBlacklisted.ts`,
//! `playlists/pathUtils.ts`).

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::safe_storage::SafeStorageError;

/// Reference to an artist stored on a song or album (`{ artistId, name }`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NamedArtistRef {
    pub artist_id: String,
    pub name: String,
}

/// Reference to an album stored on a song (`{ albumId, name }`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NamedAlbumRef {
    pub album_id: String,
    pub name: String,
}

/// Reference to a genre stored on a song (`{ genreId, name }`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NamedGenreRef {
    pub genre_id: String,
    pub name: String,
}

/// Song entry listed on a `SavableAlbum` or `SavableArtist` (`{ title, songId }`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TitledSongRef {
    pub title: String,
    pub song_id: String,
}

/// Album entry listed on a `SavableArtist` (`{ title, albumId }`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TitledAlbumRef {
    pub title: String,
    pub album_id: String,
}

/// Local or default artwork paths returned by the library (`ArtworkPaths`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ArtworkPaths {
    pub is_default_artwork: bool,
    pub artwork_path: String,
    pub optimized_artwork_path: String,
}

/// Online artist image URLs fetched from Deezer (`OnlineArtistArtworks`).
///
/// Field names stay snake_case to match the web view's JSON schema.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OnlineArtistArtworks {
    pub picture_small: String,
    pub picture_medium: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub picture_xl: Option<String>,
    /// The service whose pictures these are after Spotify was asked (`spotify` or `deezer`); none for
    /// those kept before, or while Spotify did not answer.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub found_by: Option<String>,
    /// The artist's id on Spotify, when these are Spotify's pictures: their page there is read for
    /// what is told of them. None for those kept before 3.1.0 kept it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub spotify_id: Option<String>,
    /// When Spotify was asked last and had no one, for pictures Deezer found: it is asked again a
    /// month later. None for those kept before 3.1.0 kept it, which are asked again at once.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub spotify_asked_at: Option<i64>,
}

/// One swatch of a Vibrant palette (`NodeVibrantPaletteSwatch`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PaletteSwatch {
    pub hsl: [f64; 3],
    pub hex: String,
    pub population: f64,
}

/// Extracted color palette (`PaletteData`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PaletteData {
    #[serde(rename = "paletteId")]
    pub palette_id: String,
    #[serde(rename = "DarkMuted", default, skip_serializing_if = "Option::is_none")]
    pub dark_muted: Option<PaletteSwatch>,
    #[serde(rename = "DarkVibrant", default, skip_serializing_if = "Option::is_none")]
    pub dark_vibrant: Option<PaletteSwatch>,
    #[serde(rename = "LightMuted", default, skip_serializing_if = "Option::is_none")]
    pub light_muted: Option<PaletteSwatch>,
    #[serde(rename = "LightVibrant", default, skip_serializing_if = "Option::is_none")]
    pub light_vibrant: Option<PaletteSwatch>,
    #[serde(rename = "Muted", default, skip_serializing_if = "Option::is_none")]
    pub muted: Option<PaletteSwatch>,
    #[serde(rename = "Vibrant", default, skip_serializing_if = "Option::is_none")]
    pub vibrant: Option<PaletteSwatch>,
}

/// Blacklisted song IDs and folder paths (`Blacklist`).
#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Blacklist {
    pub song_blacklist: Vec<String>,
    pub folder_blacklist: Vec<String>,
}

/// Library song record (`SavableSongData`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SavableSongData {
    pub song_id: String,
    pub title: String,
    pub duration: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub artists: Option<Vec<NamedArtistRef>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub album: Option<NamedAlbumRef>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub genres: Option<Vec<NamedGenreRef>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub album_artists: Option<Vec<NamedArtistRef>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bitrate: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub track_no: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub disc_no: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub no_of_channels: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub year: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sample_rate: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub palette_id: Option<String>,
    #[serde(rename = "isAFavorite")]
    pub is_a_favorite: bool,
    pub is_artwork_available: bool,
    pub path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub created_date: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub modified_date: Option<f64>,
    pub added_date: f64,
}

/// Library album record (`SavableAlbum`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SavableAlbum {
    pub album_id: String,
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub artists: Option<Vec<NamedArtistRef>>,
    pub songs: Vec<TitledSongRef>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub year: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub artwork_name: Option<String>,
}

/// Library artist record (`SavableArtist`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SavableArtist {
    pub artist_id: String,
    pub songs: Vec<TitledSongRef>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub albums: Option<Vec<TitledAlbumRef>>,
    pub name: String,
    #[serde(rename = "isAFavorite")]
    pub is_a_favorite: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub artwork_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub online_artwork_paths: Option<OnlineArtistArtworks>,
}

/// Library artist record enriched with resolved `artworkPaths` (`Artist`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Artist {
    #[serde(flatten)]
    pub savable: SavableArtist,
    pub artwork_paths: ArtworkPaths,
}

/// Song data attached to matched Last.fm album or similar tracks (`AudioInfo`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AudioInfo {
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub artists: Option<Vec<NamedArtistRef>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub album: Option<NamedAlbumRef>,
    pub duration: f64,
    pub artwork_paths: ArtworkPaths,
    pub path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub year: Option<f64>,
    pub song_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub palette_data: Option<PaletteData>,
    pub added_date: f64,
    #[serde(rename = "isAFavorite")]
    pub is_a_favorite: bool,
    pub is_blacklisted: bool,
}

/// Data and side-effect port mirroring `apps/desktop/src/platform/core/net/repository.ts`.
pub trait NetworkRepository {
    fn get_songs(&self) -> Vec<SavableSongData>;
    fn get_albums(&self) -> Vec<SavableAlbum>;
    fn get_artists(&self) -> Vec<SavableArtist>;
    fn set_artists(&mut self, artists: Vec<SavableArtist>);
    fn get_user_data(&self) -> Value;
    fn get_songs_outside_library(&self) -> Vec<Value>;
    fn get_blacklist(&self) -> Blacklist;
    fn get_song_artwork_path(&self, song_id: &str, is_artwork_available: bool) -> ArtworkPaths;
    fn get_artist_artwork_path(&self, artwork_name: Option<&str>) -> ArtworkPaths;
    fn get_album_artwork_path(&self, artwork_name: Option<&str>) -> ArtworkPaths;
    fn get_selected_palette_data(&self, palette_id: Option<&str>) -> Option<PaletteData>;
    fn generate_palette(&mut self, image_url: &str) -> Option<PaletteData>;
    fn decrypt(&self, encrypted: &str) -> Result<String, SafeStorageError>;
    fn emit_data_update(&mut self, data_type: &str, data: Option<&[String]>);
}

/// Win32-compatible path normalization mirroring `apps/desktop/src/platform/core/playlists/pathUtils.ts`.
pub fn normalize_win32_path(value: &str) -> String {
    if value.is_empty() {
        return ".".to_owned();
    }

    let bytes = value.as_bytes();
    let (drive, mut rest) = if bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' {
        (&value[..2], &value[2..])
    } else {
        ("", value)
    };

    let mut root = String::new();
    if drive.is_empty()
        && let Some(after_slashes) = rest
            .strip_prefix("\\\\")
            .or_else(|| rest.strip_prefix("//"))
            .or_else(|| rest.strip_prefix("\\/"))
            .or_else(|| rest.strip_prefix("/\\"))
        && let Some(sep1) = after_slashes.find(['/', '\\'])
        && sep1 > 0
    {
        let host = &after_slashes[..sep1];
        let after_host = &after_slashes[sep1 + 1..];
        let share_end = after_host.find(['/', '\\']).unwrap_or(after_host.len());
        if share_end > 0 {
            let share = &after_host[..share_end];
            root = format!("\\\\{host}\\{share}");
            rest = &after_host[share_end..];
        }
    }

    let starts_with_sep = rest.starts_with(['/', '\\']);
    let is_rooted = if !drive.is_empty() { starts_with_sep } else { !root.is_empty() || starts_with_sep };

    let mut segments: Vec<&str> = Vec::new();
    for segment in rest.split(['/', '\\']) {
        if segment.is_empty() || segment == "." {
            continue;
        }
        if segment == ".." {
            if segments.last().is_some_and(|last| *last != "..") {
                segments.pop();
            } else if !is_rooted {
                segments.push("..");
            }
            continue;
        }
        segments.push(segment);
    }

    let joined = segments.join("\\");
    if !drive.is_empty() {
        return if is_rooted { format!("{drive}\\{joined}") } else { format!("{drive}{joined}") };
    }
    if !root.is_empty() {
        return if joined.is_empty() { root } else { format!("{root}\\{joined}") };
    }
    if is_rooted {
        return format!("\\{joined}");
    }
    if joined.is_empty() { ".".to_owned() } else { joined }
}

/// Checks whether a song is blacklisted by ID or containing folder, mirroring
/// `apps/desktop/src/platform/core/blacklist/isBlacklisted.ts::isSongBlacklisted`.
pub fn is_song_blacklisted(blacklist: &Blacklist, song_id: &str, song_path: &str) -> bool {
    let norm_song = normalize_win32_path(song_path);
    let is_folder_blacklisted =
        blacklist.folder_blacklist.iter().any(|folder| norm_song.contains(&normalize_win32_path(folder)));
    let is_song_in_blacklist = blacklist.song_blacklist.iter().any(|id| id == song_id);
    is_folder_blacklisted || is_song_in_blacklist
}

/// Converts a `SavableSongData` into an `AudioInfo` using `repository`, mirroring
/// `getAudioInfoFromSavableSongData` in `lastFm/getSimilarTracks.ts`.
pub fn audio_info_from_savable_song<R: NetworkRepository + ?Sized>(
    repository: &R,
    song: &SavableSongData,
) -> AudioInfo {
    let blacklist = repository.get_blacklist();
    let is_blacklisted = is_song_blacklisted(&blacklist, &song.song_id, &song.path);
    AudioInfo {
        title: song.title.clone(),
        artists: song.artists.clone(),
        album: song.album.clone(),
        duration: song.duration,
        artwork_paths: repository.get_song_artwork_path(&song.song_id, song.is_artwork_available),
        path: song.path.clone(),
        year: song.year,
        song_id: song.song_id.clone(),
        palette_data: repository.get_selected_palette_data(song.palette_id.as_deref()),
        added_date: song.added_date,
        is_a_favorite: song.is_a_favorite,
        is_blacklisted,
    }
}
