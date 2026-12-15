//! Combined Deezer + Last.fm artist lookup
//! (`apps/desktop/src/platform/core/net/getArtistInfoFromNet.ts`).

use serde::{Deserialize, Serialize};
use serde_json::Value;
use thiserror::Error;

use super::build_env::BuildEnv;
use super::client::{
    HttpRequest, HttpResponse, HttpTransport, NetClient, PrivacyEntry, build_url_with_query, encode_uri_component,
    js_trim,
};
use super::is_online::OnlineCheck;
use super::last_fm::artist_info::{LastFmArtistInfoApi, LastFmArtistInfoError, get_artist_info_from_last_fm};
use super::repository::{Artist, NetworkRepository, OnlineArtistArtworks, PaletteData, SavableArtist};
use super::similarity::first_closest_match;
use super::song_info_lastfm::LastFmTag;

const DEEZER_BASE_URL: &str = "https://api.deezer.com/";

/// One Deezer `/search/artist` result entry (`DeezerArtistInfo`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeezerArtistInfo {
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub picture_small: Option<String>,
    #[serde(default)]
    pub picture_medium: Option<String>,
    #[serde(default)]
    pub picture_big: Option<String>,
    #[serde(default)]
    pub picture_xl: Option<String>,
}

/// Similar artist entry attached to [`ArtistInfoFromNet`] (`SimilarArtist`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SimilarArtist {
    pub name: String,
    pub url: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub artist_data: Option<Artist>,
}

/// Partitioned similar artists (`SimilarArtistInfo`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SimilarArtistInfo {
    pub available_artists: Vec<SimilarArtist>,
    pub un_available_artists: Vec<SimilarArtist>,
}

/// Result of [`get_artist_info_from_net`] (`ArtistInfoFromNet`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ArtistInfoFromNet {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub artist_artworks: Option<OnlineArtistArtworks>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub artist_palette: Option<PaletteData>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub artist_bio: Option<String>,
    pub similar_artists: SimilarArtistInfo,
    pub tags: Vec<LastFmTag>,
}

/// Failure from [`get_artist_info_from_net`].
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum ArtistInfoError {
    #[error("NO_ARTISTS_FOUND")]
    NoArtistsFound,
    #[error("no artists found with the given name {0}")]
    ArtistNotFound(String),
    #[error(transparent)]
    LastFm(#[from] LastFmArtistInfoError),
    #[error("Failed to fetch artist info or artworks from deezer network from last-fm network.")]
    FetchFailed,
    #[error("Artist bio missing from Last.fm payload")]
    MissingBio,
}

/// Builds the Deezer `/search/artist` GET request (pure; accounted under [`PrivacyEntry::Pages`]).
///
/// Preserves the 3.0.5 double-encoding quirk: `artistName.trim()` is passed through
/// `encodeURIComponent` before `URLSearchParams.set('q', ...)`, encoding `%` as `%25`.
pub fn build_deezer_artist_search_request(artist_name: &str) -> HttpRequest {
    let double_encoded_value = encode_uri_component(js_trim(artist_name));
    let url = build_url_with_query(DEEZER_BASE_URL, Some("/search/artist"), &[("q", &double_encoded_value)]);
    HttpRequest::get(url, PrivacyEntry::Pages)
}

/// Parses a Deezer `/search/artist` HTTP response (pure). Returns an empty list on HTTP, JSON,
/// or zero-total failures, matching `getArtistInfoFromDeezer`.
pub fn parse_deezer_artist_search_response(response: &HttpResponse) -> Vec<DeezerArtistInfo> {
    if !response.is_ok() {
        return Vec::new();
    }
    let Ok(payload) = serde_json::from_str::<Value>(&response.body) else {
        return Vec::new();
    };
    let total = payload.get("total").and_then(Value::as_f64).unwrap_or(0.0);
    if total <= 0.0 {
        return Vec::new();
    }
    let Some(data) = payload.get("data") else {
        return Vec::new();
    };
    serde_json::from_value(data.clone()).unwrap_or_default()
}

/// Checks whether `image_url` matches JavaScript `/\/artist\/\w+\//` (ASCII `[A-Za-z0-9_]+`
/// between `/artist/` and `/`), rejecting Deezer's empty-hash placeholder URLs.
pub fn valid_deezer_artist_image(image_url: Option<&str>) -> Option<&str> {
    let url = image_url?;
    let bytes = url.as_bytes();
    let needle = b"/artist/";
    let mut start = 0;
    while let Some(pos) = url[start..].find("/artist/") {
        let mut cursor = start + pos + needle.len();
        let word_start = cursor;
        while cursor < bytes.len() && (bytes[cursor].is_ascii_alphanumeric() || bytes[cursor] == b'_') {
            cursor += 1;
        }
        if cursor > word_start && cursor < bytes.len() && bytes[cursor] == b'/' {
            return Some(url);
        }
        start += pos + 1;
    }
    None
}

fn first_non_empty<'a>(options: &[Option<&'a str>]) -> Option<&'a str> {
    options.iter().copied().flatten().find(|s| !s.is_empty())
}

/// Picks the closest Deezer artist match for `artist_name` and extracts valid artwork URLs (pure).
///
/// Mirrors the TypeScript quirk that evaluates the `||` fallback chain BEFORE checking
/// [`valid_deezer_artist_image`], so a non-empty placeholder URL in `picture_small` blocks falling
/// back to `picture_medium`.
pub fn select_artist_artworks(artist_name: &str, candidates: &[DeezerArtistInfo]) -> Option<OnlineArtistArtworks> {
    if candidates.is_empty() {
        return None;
    }
    let closest = first_closest_match(artist_name, candidates, |item| Some(item.name.as_str()))?;
    let small_raw = first_non_empty(&[
        closest.picture_small.as_deref(),
        closest.picture_medium.as_deref(),
        closest.picture_big.as_deref(),
        closest.picture_xl.as_deref(),
    ]);
    let medium_raw = first_non_empty(&[
        closest.picture_medium.as_deref(),
        closest.picture_big.as_deref(),
        closest.picture_xl.as_deref(),
        closest.picture_small.as_deref(),
    ]);
    let picture_xl = valid_deezer_artist_image(closest.picture_xl.as_deref()).map(str::to_owned);
    let picture_small = valid_deezer_artist_image(small_raw)?.to_owned();
    let picture_medium = valid_deezer_artist_image(medium_raw)?.to_owned();
    Some(OnlineArtistArtworks { picture_small, picture_medium, picture_xl })
}

fn parse_similar_artists<R: NetworkRepository + ?Sized>(
    repository: &R,
    data: &LastFmArtistInfoApi,
    artists: &[SavableArtist],
) -> SimilarArtistInfo {
    let mut available_artists = Vec::new();
    let mut un_available_artists = Vec::new();

    let raw_similar = data
        .artist
        .as_ref()
        .and_then(|opt| opt.as_ref())
        .and_then(|artist| artist.similar.as_ref())
        .and_then(|opt| opt.as_ref())
        .and_then(|sim| sim.artist.as_ref())
        .and_then(|opt| opt.as_ref());

    if let Some(list) = raw_similar {
        for entry in list {
            if let Some(found) = artists.iter().find(|artist| artist.name == entry.name) {
                let artwork_paths = repository.get_artist_artwork_path(found.artwork_name.as_deref());
                available_artists.push(SimilarArtist {
                    name: found.name.clone(),
                    url: entry.url.clone(),
                    artist_data: Some(Artist { savable: found.clone(), artwork_paths }),
                });
            } else {
                un_available_artists.push(SimilarArtist {
                    name: entry.name.clone(),
                    url: entry.url.clone(),
                    artist_data: None,
                });
            }
        }
    }

    SimilarArtistInfo { available_artists, un_available_artists }
}

/// Fetches artist artworks from Deezer (unless already cached on the artist) and biography, tags
/// and similar artists from Last.fm (`getArtistInfoFromNet.ts`).
pub fn get_artist_info_from_net<T: HttpTransport, O: OnlineCheck, E: BuildEnv, R: NetworkRepository + ?Sized>(
    client: &NetClient<T, O, E>,
    repository: &mut R,
    artist_id: &str,
) -> Result<ArtistInfoFromNet, ArtistInfoError> {
    let mut artists = repository.get_artists();
    if artists.is_empty() {
        return Err(ArtistInfoError::NoArtistsFound);
    }
    let Some(index) = artists.iter().position(|artist| artist.artist_id == artist_id) else {
        return Err(ArtistInfoError::ArtistNotFound(artist_id.to_owned()));
    };

    let artist_name = artists[index].name.clone();
    let cached_artworks = artists[index].online_artwork_paths.clone();

    // Execute Deezer lookup first (when uncached and online) and Last.fm second, matching the
    // request order initiated by `Promise.all([getArtistArtworksFromNet, getArtistInfoFromLastFM])`.
    let artist_artworks = if let Some(existing) = cached_artworks.clone() {
        Some(existing)
    } else if client.is_online() {
        let req = build_deezer_artist_search_request(&artist_name);
        match client.send(&req) {
            Ok(res) => {
                let candidates = parse_deezer_artist_search_response(&res);
                select_artist_artworks(&artist_name, &candidates)
            }
            Err(_) => None,
        }
    } else {
        None
    };

    let artist_info = get_artist_info_from_last_fm(client, &artist_name)?;

    let Some(artworks) = artist_artworks else {
        return Err(ArtistInfoError::FetchFailed);
    };

    // Match 3.0.5's exact evaluation order: palette generation, similar-artist lookup, and
    // persisting `onlineArtworkPaths` + emitting `artists/artworks` all happen BEFORE reading
    // `artistInfo.artist.bio.summary` in the return literal.
    let artist_palette = repository.generate_palette(&artworks.picture_medium);
    let similar_artists = parse_similar_artists(repository, &artist_info, &artists);

    if cached_artworks.is_none() {
        artists[index].online_artwork_paths = Some(artworks.clone());
        repository.set_artists(artists);
        repository.emit_data_update("artists/artworks", None);
    }

    let Some(artist_data) = artist_info.artist.as_ref().and_then(|opt| opt.as_ref()) else {
        return Err(ArtistInfoError::MissingBio);
    };
    let Some(bio) = artist_data.bio.as_ref().and_then(|opt| opt.as_ref()) else {
        return Err(ArtistInfoError::MissingBio);
    };
    let artist_bio = bio.summary.clone();
    let tags = artist_data
        .tags
        .as_ref()
        .and_then(|opt| opt.as_ref())
        .and_then(|t| t.tag.as_ref())
        .and_then(|opt| opt.as_ref())
        .cloned()
        .unwrap_or_default();

    Ok(ArtistInfoFromNet {
        artist_artworks: Some(artworks),
        artist_palette,
        artist_bio: Some(artist_bio),
        similar_artists,
        tags,
    })
}
