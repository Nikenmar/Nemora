//! LRCLIB lookup through `nemora_app::net::NetClient` (`PrivacyEntry::Lyrics`),
//! reusing `nemora_core::lyrics::lrclib` record parsing, selection, and LRC formatting.

use nemora_core::lyrics::lrclib as core_lrclib;
use thiserror::Error;

use crate::net::build_env::BuildEnv;
use crate::net::client::{
    HttpRequest, HttpResponse, HttpTransport, NetClient, PrivacyEntry, TransportError, build_url_with_query,
};
use crate::net::is_online::OnlineCheck;

use super::types::LyricsRequestTrackInfo;

const LRCLIB_BASE: &str = "https://lrclib.net/api";

/// Failure fetching lyrics from LRCLIB.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum LrclibError {
    #[error(transparent)]
    Transport(#[from] TransportError),
    #[error("LRCLIB responded {status} {status_text}")]
    HttpStatus { status: u16, status_text: String },
    #[error("LRCLIB returned invalid JSON: {0}")]
    InvalidJson(String),
}

/// Builds the exact-match `GET /api/get` LRCLIB request (`PrivacyEntry::Lyrics`).
pub fn build_get_request(title: &str, artist: &str, album: Option<&str>, duration_sec: f64) -> HttpRequest {
    let duration_str = (duration_sec.round() as i64).to_string();
    let mut params: Vec<(&str, &str)> =
        vec![("track_name", title), ("artist_name", artist), ("duration", &duration_str)];
    if let Some(album_name) = album {
        params.push(("album_name", album_name));
    }
    let url = build_url_with_query(&format!("{LRCLIB_BASE}/get"), None, &params);
    HttpRequest::get(url, PrivacyEntry::Lyrics)
}

/// Builds the fallback `GET /api/search` LRCLIB request (`PrivacyEntry::Lyrics`).
pub fn build_search_request(title: &str, artist: &str) -> HttpRequest {
    let url =
        build_url_with_query(&format!("{LRCLIB_BASE}/search"), None, &[("track_name", title), ("artist_name", artist)]);
    HttpRequest::get(url, PrivacyEntry::Lyrics)
}

/// Parses an LRCLIB `/api/get` response into LRC text (`Ok(None)` on 404 or empty record).
pub fn parse_get_response(response: &HttpResponse) -> Result<Option<String>, LrclibError> {
    if response.status == 404 {
        return Ok(None);
    }
    if !response.is_ok() {
        return Err(LrclibError::HttpStatus { status: response.status, status_text: response.status_text.clone() });
    }
    let record: core_lrclib::Record =
        serde_json::from_str(&response.body).map_err(|e| LrclibError::InvalidJson(e.to_string()))?;
    Ok(core_lrclib::to_lrc(&record))
}

/// Parses an LRCLIB `/api/search` response using `nemora_core::lyrics::lrclib::best_of`.
pub fn parse_search_response(response: &HttpResponse, duration_sec: f64) -> Result<Option<String>, LrclibError> {
    if !response.is_ok() {
        return Err(LrclibError::HttpStatus { status: response.status, status_text: response.status_text.clone() });
    }
    let records: Vec<core_lrclib::Record> =
        serde_json::from_str(&response.body).map_err(|e| LrclibError::InvalidJson(e.to_string()))?;
    Ok(core_lrclib::best_of(&records, duration_sec).and_then(core_lrclib::to_lrc))
}

/// Fetches lyrics for `track` from LRCLIB through `client`, enforcing [`PrivacyEntry::Lyrics`]
/// and [`OnlineCheck`]: tries `/api/get` first, then falls back to `/api/search`.
pub fn fetch_lrclib_lyrics<T: HttpTransport, O: OnlineCheck, E: BuildEnv>(
    client: &NetClient<T, O, E>,
    track: &LyricsRequestTrackInfo,
) -> Result<Option<String>, LrclibError> {
    let artist = track.song_artists.as_deref().and_then(|a| a.first()).map(String::as_str).unwrap_or("");
    let get_req = build_get_request(&track.song_title, artist, track.album.as_deref(), track.duration);
    let get_res = client.send(&get_req)?;
    if let Some(lrc) = parse_get_response(&get_res)? {
        return Ok(Some(lrc));
    }

    let search_req = build_search_request(&track.song_title, artist);
    let search_res = client.send(&search_req)?;
    parse_search_response(&search_res, track.duration)
}
