//! Spotify cover art lookup via CMR's art-getter proxy
//! (`apps/desktop/src/platform/core/net/fetchSongArtworksFromSpotify.ts`).

use std::cmp::Ordering;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use thiserror::Error;

use super::build_env::BuildEnv;
use super::client::{HttpRequest, HttpResponse, HttpTransport, NetClient, PrivacyEntry, encode_uri_component};
use super::is_online::OnlineCheck;

const ART_GETTER_TRACK_URL: &str = "https://art-getter-reborncmr.vercel.app/api/apee?inputType=tracks&id=";
const MIN_USEFUL_WIDTH: f64 = 200.0;

/// Pair of high-res and pickable low-res artwork URLs chosen from Spotify's `album.images`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SpotifyArtworks {
    pub high_res_artwork_url: String,
    pub low_res_artwork_url: String,
}

/// Detailed failure from parsing an art-getter response.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum SpotifyArtworksError {
    #[error("Art-getter responded with {0}.")]
    HttpStatus(u16),
    #[error("Art-getter returned invalid JSON: {0}")]
    InvalidJson(String),
    #[error("No cover art in the track response.")]
    NoCoverArt,
}

/// Builds the art-getter GET request (pure; accounted under [`PrivacyEntry::TagSearch`]).
pub fn build_request(spotify_song_id: &str) -> HttpRequest {
    let url = format!("{ART_GETTER_TRACK_URL}{}", encode_uri_component(spotify_song_id));
    HttpRequest::get(url, PrivacyEntry::TagSearch)
}

/// Parses an art-getter HTTP response into high/low-res cover URLs (pure).
pub fn parse_response(response: &HttpResponse) -> Result<SpotifyArtworks, SpotifyArtworksError> {
    if !response.is_ok() {
        return Err(SpotifyArtworksError::HttpStatus(response.status));
    }
    let payload: Value =
        serde_json::from_str(&response.body).map_err(|e| SpotifyArtworksError::InvalidJson(e.to_string()))?;
    let Some(root) = payload.as_object() else {
        return Err(SpotifyArtworksError::NoCoverArt);
    };

    let raw_images = match root.get("album") {
        Some(Value::Object(album)) => match album.get("images") {
            Some(Value::Array(list)) => list.as_slice(),
            Some(Value::Null) | None => &[],
            Some(_) => return Err(SpotifyArtworksError::InvalidJson("album.images is not an array".to_owned())),
        },
        Some(Value::Null) | None => &[],
        Some(_) => &[],
    };

    struct ImageEntry {
        url: String,
        width: f64,
    }

    let mut images: Vec<ImageEntry> = raw_images
        .iter()
        .filter_map(|item| {
            let obj = item.as_object()?;
            let url = obj.get("url")?.as_str()?;
            if url.is_empty() {
                return None;
            }
            let width = obj.get("width").and_then(Value::as_f64).unwrap_or(0.0);
            Some(ImageEntry { url: url.to_owned(), width })
        })
        .collect();

    if images.is_empty() {
        return Err(SpotifyArtworksError::NoCoverArt);
    }

    // Rust's `sort_by` is stable, matching ES2019 `Array.prototype.sort` on ties.
    images.sort_by(|a, b| b.width.partial_cmp(&a.width).unwrap_or(Ordering::Equal));
    let high_res_artwork_url = images[0].url.clone();
    let low_res_artwork_url =
        images.iter().rev().find(|img| img.width >= MIN_USEFUL_WIDTH).unwrap_or(&images[0]).url.clone();

    Ok(SpotifyArtworks { high_res_artwork_url, low_res_artwork_url })
}

/// Fetches high-res and low-res cover URLs for `spotify_song_id`, returning `None` on any error
/// (matching `fetchSongArtworksFromSpotify.ts`).
pub fn fetch_song_artworks_from_spotify<T: HttpTransport, O: OnlineCheck, E: BuildEnv>(
    client: &NetClient<T, O, E>,
    spotify_song_id: &str,
) -> Option<SpotifyArtworks> {
    let request = build_request(spotify_song_id);
    let response = client.send(&request).ok()?;
    parse_response(&response).ok()
}
