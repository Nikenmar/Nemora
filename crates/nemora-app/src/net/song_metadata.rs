//! Tag-editor metadata search and track fetch across iTunes, Deezer and Last.fm
//! (`apps/desktop/src/platform/core/net/fetchSongMetadataFromInternet.ts`).
//!
//! Preserves the two module caches (`itunesHitsCache` and `lastFMHitCache`) inside an explicit
//! [`MetadataCache`] struct with the exact clear/retain semantics of 3.0.5.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use thiserror::Error;
use url::Url;

use super::build_env::{BuildEnv, MAIN_VITE_LAST_FM_API_KEY};
use super::client::{
    HttpRequest, HttpResponse, HttpTransport, NetClient, PrivacyEntry, TransportError, build_url_with_query,
};
use super::deserialize_nullable;
use super::is_online::OnlineCheck;
use super::song_info_lastfm::LAST_FM_BASE_URL;
use crate::json::number_to_string;

const ITUNES_API_URL: &str = "https://itunes.apple.com/";
const DEEZER_BASE_URL: &str = "https://api.deezer.com";

/// Metadata provider identifier (`SongMetadataSource`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum SongMetadataSource {
    #[serde(rename = "LAST_FM")]
    LastFm,
    #[serde(rename = "DEEZER")]
    Deezer,
    #[serde(rename = "ITUNES")]
    Itunes,
}

/// Normalized track metadata returned by internet search or fetch (`SongMetadataResultFromInternet`).
///
/// `released_year` uses `Option<Option<i32>>` so iTunes' `new Date(bad).getFullYear()` (`NaN` ->
/// JSON `null`, `Some(None)`) stays distinct from Deezer's `... || undefined` (omitted, `None`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SongMetadataResult {
    pub title: String,
    pub artists: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub album: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub genres: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub duration: Option<f64>,
    pub artwork_paths: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "deserialize_nullable")]
    pub released_year: Option<Option<i32>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub language: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lyrics: Option<String>,
    pub source: SongMetadataSource,
    pub source_id: String,
}

/// Raised by [`search_song_metadata_results_in_internet`] when every provider fails.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
#[error("All metadata providers failed.")]
pub struct MetadataProvidersUnavailableError;

/// Failure from an individual metadata provider request or parser.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum SongMetadataError {
    #[error(transparent)]
    Transport(#[from] TransportError),
    #[error("LAST_FM_API_KEY not found")]
    MissingLastFmApiKey,
    #[error("{provider} metadata request failed with status {status}.")]
    HttpStatus { provider: &'static str, status: u16 },
    #[error("{0}")]
    ProviderError(String),
    #[error("Invalid metadata response JSON: {0}")]
    InvalidPayload(String),
}

/// Explicit cache holding the two caches from `fetchSongMetadataFromInternet.ts`:
/// `itunesHitsCache` and `lastFMHitCache`.
#[derive(Debug, Default, Clone, PartialEq)]
pub struct MetadataCache {
    itunes_hits: Vec<SongMetadataResult>,
    last_fm_hit: Option<(String, SongMetadataResult)>,
}

impl MetadataCache {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn itunes_hits(&self) -> &[SongMetadataResult] {
        &self.itunes_hits
    }

    pub fn last_fm_hit(&self) -> Option<(&str, &SongMetadataResult)> {
        self.last_fm_hit.as_ref().map(|(id, data)| (id.as_str(), data))
    }
}

/// Converts a JS `new Date(iso_string).getFullYear()` into a calendar year using `utc_offset_minutes`.
///
/// Supports the ISO 8601 date / date-time forms returned by iTunes (`1988-05-15T07:00:00Z`) and
/// Deezer (`1988-05-15`), returning `None` where JavaScript produces `NaN`.
pub fn parse_js_date_year(input: &str, utc_offset_minutes: i32) -> Option<i32> {
    let s = input.trim();
    if s.is_empty() {
        return None;
    }
    let (date_part, time_part) = match s.split_once(['T', 't']) {
        Some((d, t)) => (d, Some(t)),
        None => (s, None),
    };

    let mut date_segs = date_part.split('-');
    let year: i32 = date_segs.next()?.parse().ok()?;
    let month: u32 = match date_segs.next() {
        Some(m) => m.parse().ok()?,
        None => 1,
    };
    let day: u32 = match date_segs.next() {
        Some(d) => d.parse().ok()?,
        None => 1,
    };
    if date_segs.next().is_some() || !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return None;
    }

    let (hour, minute, second, explicit_tz_min) = match time_part {
        None => (0u32, 0u32, 0u32, Some(0i32)),
        Some(t) => {
            let (hms, tz_min) = if let Some(stripped) = t.strip_suffix(['Z', 'z']) {
                (stripped, Some(0i32))
            } else if let Some(pos) = t.rfind(['+', '-']) {
                let (head, offset_str) = t.split_at(pos);
                let sign = if offset_str.starts_with('-') { -1i32 } else { 1i32 };
                let rest = &offset_str[1..];
                let (oh, om) = rest.split_once(':')?;
                let oh: i32 = oh.parse().ok()?;
                let om: i32 = om.parse().ok()?;
                if !(0..=23).contains(&oh) || !(0..=59).contains(&om) {
                    return None;
                }
                (head, Some(sign * (oh * 60 + om)))
            } else {
                (t, None)
            };

            let (hms_no_frac, _) = match hms.split_once('.') {
                Some((a, b)) => (a, Some(b)),
                None => (hms, None),
            };
            let mut t_segs = hms_no_frac.split(':');
            let hour: u32 = t_segs.next()?.parse().ok()?;
            let minute: u32 = t_segs.next()?.parse().ok()?;
            let second: u32 = match t_segs.next() {
                Some(sec) => sec.parse().ok()?,
                None => 0,
            };
            if t_segs.next().is_some() || hour > 24 || minute > 59 || second > 59 {
                return None;
            }
            (hour, minute, second, tz_min)
        }
    };

    // Date-time without timezone is already local time in ECMAScript.
    let Some(tz_min) = explicit_tz_min else {
        return Some(year);
    };

    let days = days_from_civil(year, month, day);
    let utc_secs = days * 86_400 + i64::from(hour) * 3_600 + i64::from(minute) * 60 + i64::from(second)
        - i64::from(tz_min) * 60;
    let local_secs = utc_secs + i64::from(utc_offset_minutes) * 60;
    let local_days = local_secs.div_euclid(86_400);
    Some(civil_year_from_days(local_days))
}

/// Howard Hinnant's proleptic Gregorian days since 1970-01-01 (handles year 0 and negative years).
fn days_from_civil(year: i32, month: u32, day: u32) -> i64 {
    let y = i64::from(year) - i64::from(month <= 2);
    let era = y.div_euclid(400);
    let yoe = (y - era * 400) as u64;
    let m = u64::from(month);
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + u64::from(day) - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + (doe as i64) - 719_468
}

/// Inverse of [`days_from_civil`], returning the civil calendar year.
fn civil_year_from_days(days: i64) -> i32 {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = (yoe as i64) + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (y + i64::from(m <= 2)) as i32
}

/// Replaces the first match of JavaScript `/\d+x\d+\w*/` with `"1000x1000bb"`, returning the input
/// unchanged when no match is found (matching `String.prototype.replace`).
fn replace_itunes_artwork_dimensions(url: &str) -> String {
    let bytes = url.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i].is_ascii_digit() {
            let start = i;
            while i < bytes.len() && bytes[i].is_ascii_digit() {
                i += 1;
            }
            if i < bytes.len() && bytes[i] == b'x' {
                let after_x = i + 1;
                let mut j = after_x;
                while j < bytes.len() && bytes[j].is_ascii_digit() {
                    j += 1;
                }
                if j > after_x {
                    while j < bytes.len() && (bytes[j].is_ascii_alphanumeric() || bytes[j] == b'_') {
                        j += 1;
                    }
                    let mut out = String::with_capacity(url.len() + 11);
                    out.push_str(&url[..start]);
                    out.push_str("1000x1000bb");
                    out.push_str(&url[j..]);
                    return out;
                }
            }
        } else {
            i += 1;
        }
    }
    url.to_owned()
}

fn value_id_to_string(v: &Value) -> Result<String, SongMetadataError> {
    match v {
        Value::Number(n) => Ok(n.as_f64().map(number_to_string).unwrap_or_else(|| n.to_string())),
        Value::String(s) => Ok(s.clone()),
        _ => Err(SongMetadataError::InvalidPayload("missing track id".to_owned())),
    }
}

fn push_truthy_str(out: &mut Vec<String>, obj: Option<&serde_json::Map<String, Value>>, keys: &[&str]) {
    let Some(map) = obj else { return };
    for &key in keys {
        if let Some(s) = map.get(key).and_then(Value::as_str)
            && !s.is_empty()
        {
            out.push(s.to_owned());
        }
    }
}

// ---------------------------------------------------------------------------
// 1. iTunes search
// ---------------------------------------------------------------------------

/// Builds the iTunes `/search` GET request (pure; accounted under [`PrivacyEntry::TagSearch`]).
///
/// Preserves the 3.0.5 quirk: `` `${songTitle} ${songArtist}` `` produces `"{songTitle} undefined"`
/// when `song_artist` is `None`.
pub fn build_itunes_search_request(song_title: &str, song_artist: Option<&str>) -> HttpRequest {
    let term = match song_artist {
        Some(artist) => format!("{song_title} {artist}"),
        None => format!("{song_title} undefined"),
    };
    let url = build_url_with_query(ITUNES_API_URL, Some("/search"), &[("media", "music"), ("term", &term)]);
    HttpRequest::get(url, PrivacyEntry::TagSearch)
}

/// Parses an iTunes `/search` HTTP response using UTC (`utc_offset_minutes = 0`).
pub fn parse_itunes_search_response(response: &HttpResponse) -> Result<Vec<SongMetadataResult>, SongMetadataError> {
    parse_itunes_search_response_with_tz(response, 0)
}

/// Parses an iTunes `/search` HTTP response using an explicit local timezone offset for
/// `Date.prototype.getFullYear()`.
pub fn parse_itunes_search_response_with_tz(
    response: &HttpResponse,
    utc_offset_minutes: i32,
) -> Result<Vec<SongMetadataResult>, SongMetadataError> {
    if !response.is_ok() {
        return Err(SongMetadataError::HttpStatus { provider: "iTunes", status: response.status });
    }
    let payload: Value =
        serde_json::from_str(&response.body).map_err(|e| SongMetadataError::InvalidPayload(e.to_string()))?;
    let error_msg = payload.get("errorMessage").and_then(Value::as_str).filter(|s| !s.is_empty());
    let result_count = payload.get("resultCount").and_then(Value::as_f64).unwrap_or(0.0);
    let results = payload.get("results").and_then(Value::as_array);

    if error_msg.is_none()
        && result_count > 0.0
        && let Some(items) = results
    {
        let mut out = Vec::with_capacity(items.len());
        for result in items {
            let title = result
                .get("trackName")
                .and_then(Value::as_str)
                .ok_or_else(|| SongMetadataError::InvalidPayload("iTunes result missing trackName".to_owned()))?
                .to_owned();
            let artist_name = result
                .get("artistName")
                .and_then(Value::as_str)
                .ok_or_else(|| SongMetadataError::InvalidPayload("iTunes result missing artistName".to_owned()))?
                .to_owned();
            let artwork_url_100 = result
                .get("artworkUrl100")
                .and_then(Value::as_str)
                .ok_or_else(|| SongMetadataError::InvalidPayload("iTunes result missing artworkUrl100".to_owned()))?
                .to_owned();
            let primary_genre = result
                .get("primaryGenreName")
                .and_then(Value::as_str)
                .ok_or_else(|| SongMetadataError::InvalidPayload("iTunes result missing primaryGenreName".to_owned()))?
                .to_owned();
            let track_time_ms = result
                .get("trackTimeMillis")
                .and_then(Value::as_f64)
                .ok_or_else(|| SongMetadataError::InvalidPayload("iTunes result missing trackTimeMillis".to_owned()))?;
            let release_date = result.get("releaseDate").and_then(Value::as_str).unwrap_or("");
            let source_id = value_id_to_string(
                result
                    .get("trackId")
                    .ok_or_else(|| SongMetadataError::InvalidPayload("iTunes result missing trackId".to_owned()))?,
            )?;

            let mut artwork_paths = vec![artwork_url_100.clone()];
            if !artwork_url_100.is_empty() {
                let high_res = replace_itunes_artwork_dimensions(&artwork_url_100);
                if !high_res.is_empty() {
                    artwork_paths.push(high_res);
                }
            }

            let released_year = Some(parse_js_date_year(release_date, utc_offset_minutes));
            out.push(SongMetadataResult {
                title,
                artists: vec![artist_name],
                album: None,
                genres: Some(vec![primary_genre]),
                duration: Some(track_time_ms / 1000.0),
                artwork_paths,
                released_year,
                language: None,
                lyrics: None,
                source: SongMetadataSource::Itunes,
                source_id,
            });
        }
        return Ok(out);
    }

    if let Some(msg) = error_msg {
        return Err(SongMetadataError::ProviderError(msg.to_owned()));
    }
    Ok(Vec::new())
}

// ---------------------------------------------------------------------------
// 2. Last.fm track search
// ---------------------------------------------------------------------------

/// Builds the Last.fm `track.getInfo` tag-search GET request (pure; accounted under
/// [`PrivacyEntry::TagSearch`]).
///
/// Mirrors TS: `artist` is omitted when `None` or empty `""`, and an empty `api_key` (`""`) is
/// allowed because TS checks `typeof LAST_FM_API_KEY !== 'string'`.
pub fn build_lastfm_search_request(api_key: &str, song_title: &str, song_artist: Option<&str>) -> HttpRequest {
    let mut params = vec![
        ("method", "track.getInfo"),
        ("format", "json"),
        ("api_key", api_key),
        ("track", song_title),
    ];
    if let Some(artist) = song_artist.filter(|a| !a.is_empty()) {
        params.push(("artist", artist));
    }
    let url = build_url_with_query(LAST_FM_BASE_URL, None, &params);
    HttpRequest::get(url, PrivacyEntry::TagSearch)
}

/// Parses a Last.fm `track.getInfo` tag-search HTTP response (pure).
pub fn parse_lastfm_search_response(response: &HttpResponse) -> Result<Vec<SongMetadataResult>, SongMetadataError> {
    if !response.is_ok() {
        return Err(SongMetadataError::HttpStatus { provider: "LastFM", status: response.status });
    }
    let payload: Value =
        serde_json::from_str(&response.body).map_err(|e| SongMetadataError::InvalidPayload(e.to_string()))?;
    let Some(root) = payload.as_object() else {
        return Err(SongMetadataError::InvalidPayload("Last.fm root is not an object".to_owned()));
    };
    let Some(track) = root.get("track").and_then(Value::as_object) else {
        // Quirk preserved: a 2xx Last.fm error body without `track` resolves to an empty list.
        return Ok(Vec::new());
    };

    let name = track
        .get("name")
        .and_then(Value::as_str)
        .ok_or_else(|| SongMetadataError::InvalidPayload("Last.fm track missing name".to_owned()))?
        .to_owned();
    let artist_name = track
        .get("artist")
        .and_then(|a| a.get("name"))
        .and_then(Value::as_str)
        .ok_or_else(|| SongMetadataError::InvalidPayload("Last.fm track missing artist.name".to_owned()))?
        .to_owned();

    let album_obj = track.get("album").and_then(Value::as_object);
    let artwork_paths = match album_obj {
        Some(album) => {
            let images = album
                .get("image")
                .and_then(Value::as_array)
                .ok_or_else(|| SongMetadataError::InvalidPayload("Last.fm album missing image array".to_owned()))?;
            images.iter().map(|img| img.get("#text").and_then(Value::as_str).unwrap_or("").to_owned()).collect()
        }
        None => Vec::new(),
    };
    let album_title = album_obj
        .and_then(|a| a.get("title"))
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .unwrap_or("Unknown Album Title")
        .to_owned();
    let genres = track
        .get("toptags")
        .and_then(|t| t.get("tag"))
        .and_then(Value::as_array)
        .map(|tags| tags.iter().map(|t| t.get("name").and_then(Value::as_str).unwrap_or("").to_owned()).collect())
        .unwrap_or_default();

    Ok(vec![SongMetadataResult {
        title: name.clone(),
        artists: vec![artist_name],
        album: Some(album_title),
        genres: Some(genres),
        duration: None,
        artwork_paths,
        released_year: None,
        language: None,
        lyrics: None,
        source: SongMetadataSource::LastFm,
        source_id: name,
    }])
}

// ---------------------------------------------------------------------------
// 3. Deezer search
// ---------------------------------------------------------------------------

/// Builds the Deezer `/search` GET request (pure; accounted under [`PrivacyEntry::TagSearch`]).
pub fn build_deezer_search_request(song_title: &str, song_artists: Option<&str>) -> HttpRequest {
    let query = match song_artists.filter(|a| !a.is_empty()) {
        Some(artists) => format!("track:\"{song_title}\" artist:\"{artists}\""),
        None => format!("track:\"{song_title}\""),
    };
    let url = build_url_with_query(DEEZER_BASE_URL, Some("/search"), &[("q", &query)]);
    HttpRequest::get(url, PrivacyEntry::TagSearch)
}

/// Parses a Deezer `/search` HTTP response (pure).
pub fn parse_deezer_search_response(response: &HttpResponse) -> Result<Vec<SongMetadataResult>, SongMetadataError> {
    if !response.is_ok() {
        return Err(SongMetadataError::HttpStatus { provider: "Deezer", status: response.status });
    }
    let payload: Value =
        serde_json::from_str(&response.body).map_err(|e| SongMetadataError::InvalidPayload(e.to_string()))?;
    let Some(hits) = payload.get("data").and_then(Value::as_array) else {
        return Err(SongMetadataError::InvalidPayload("Deezer response missing data array".to_owned()));
    };
    if hits.is_empty() {
        return Ok(Vec::new());
    }

    let mut results = Vec::new();
    for hit in hits {
        if hit.get("type").and_then(Value::as_str) != Some("track") {
            continue;
        }
        let title = hit
            .get("title")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .unwrap_or("Unknown Title")
            .to_owned();
        let artist_obj = hit.get("artist").and_then(Value::as_object);
        let artists = artist_obj
            .and_then(|a| a.get("name"))
            .and_then(Value::as_str)
            .map(|n| vec![n.to_owned()])
            .unwrap_or_default();
        let album_obj = hit.get("album").and_then(Value::as_object);
        let mut artwork_paths = Vec::new();
        push_truthy_str(
            &mut artwork_paths,
            album_obj,
            &["cover", "cover_big", "cover_medium", "cover_small", "cover_xl"],
        );
        push_truthy_str(
            &mut artwork_paths,
            artist_obj,
            &["picture", "picture_big", "picture_medium", "picture_small", "picture_xl"],
        );
        let duration = hit.get("duration").and_then(Value::as_f64);
        let source_id = value_id_to_string(
            hit.get("id")
                .ok_or_else(|| SongMetadataError::InvalidPayload("Deezer hit missing id".to_owned()))?,
        )?;
        results.push(SongMetadataResult {
            title,
            artists,
            album: None,
            genres: None,
            duration,
            artwork_paths,
            released_year: None,
            language: None,
            lyrics: None,
            source: SongMetadataSource::Deezer,
            source_id,
        });
    }
    Ok(results)
}

// ---------------------------------------------------------------------------
// 4. Deezer track detail fetch
// ---------------------------------------------------------------------------

/// Builds the Deezer `/track/{id}` GET request (pure; accounted under [`PrivacyEntry::TagSearch`]).
pub fn build_deezer_track_request(deezer_song_id: &str) -> HttpRequest {
    let base = Url::parse(DEEZER_BASE_URL).expect("hard-coded Deezer base URL is valid");
    let url = base
        .join(&format!("/track/{deezer_song_id}"))
        .map(String::from)
        .unwrap_or_else(|_| format!("{DEEZER_BASE_URL}/track/{deezer_song_id}"));
    HttpRequest::get(url, PrivacyEntry::TagSearch)
}

/// Parses a Deezer `/track/{id}` HTTP response using UTC (`utc_offset_minutes = 0`).
pub fn parse_deezer_track_response(
    response: &HttpResponse,
) -> Result<Option<SongMetadataResult>, SongMetadataError> {
    parse_deezer_track_response_with_tz(response, 0)
}

/// Parses a Deezer `/track/{id}` HTTP response with an explicit local timezone offset.
pub fn parse_deezer_track_response_with_tz(
    response: &HttpResponse,
    utc_offset_minutes: i32,
) -> Result<Option<SongMetadataResult>, SongMetadataError> {
    if !response.is_ok() {
        return Ok(None);
    }
    let payload: Value =
        serde_json::from_str(&response.body).map_err(|e| SongMetadataError::InvalidPayload(e.to_string()))?;
    let Some(data) = payload.as_object() else {
        return Err(SongMetadataError::ProviderError("Failed to fetch track meta data from Deezer.".to_owned()));
    };
    let contributors = data
        .get("contributors")
        .and_then(Value::as_array)
        .ok_or_else(|| SongMetadataError::InvalidPayload("Deezer track missing contributors".to_owned()))?;
    let title = data
        .get("title")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .unwrap_or("Unknown Title")
        .to_owned();
    let artists: Vec<String> = contributors
        .iter()
        .filter_map(|c| c.get("name").and_then(Value::as_str))
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .collect();

    let album_obj = data.get("album").and_then(Value::as_object);
    let mut artwork_paths = Vec::new();
    push_truthy_str(
        &mut artwork_paths,
        album_obj,
        &["cover", "cover_big", "cover_medium", "cover_small", "cover_xl"],
    );
    for contributor in contributors {
        push_truthy_str(
            &mut artwork_paths,
            contributor.as_object(),
            &["picture", "picture_big", "picture_medium", "picture_small", "picture_xl"],
        );
    }

    let album = album_obj
        .and_then(|a| a.get("title"))
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .unwrap_or("Unknown Album Title")
        .to_owned();
    let release_date = data.get("release_date").and_then(Value::as_str).unwrap_or("");
    // JS `new Date(release_date).getFullYear() || undefined`: year 0 and NaN both become omitted.
    let released_year = parse_js_date_year(release_date, utc_offset_minutes)
        .filter(|&y| y != 0)
        .map(Some);
    let source_id = value_id_to_string(
        data.get("id")
            .ok_or_else(|| SongMetadataError::InvalidPayload("Deezer track missing id".to_owned()))?,
    )?;

    Ok(Some(SongMetadataResult {
        title,
        artists,
        album: Some(album),
        genres: None,
        duration: None,
        artwork_paths,
        released_year,
        language: None,
        lyrics: None,
        source: SongMetadataSource::Deezer,
        source_id,
    }))
}

// ---------------------------------------------------------------------------
// 5. Orchestrators (`searchSongMetadataResultsInInternet` & `fetchSongMetadataFromInternet`)
// ---------------------------------------------------------------------------

/// Searches iTunes, Deezer and Last.fm in order, updating `cache` with the exact clear/retain
/// timing of 3.0.5 (`searchSongMetadataResultsInInternet`).
///
/// Fails with [`MetadataProvidersUnavailableError`] only when all three providers fail.
pub fn search_song_metadata_results_in_internet<T: HttpTransport, O: OnlineCheck, E: BuildEnv>(
    client: &NetClient<T, O, E>,
    cache: &mut MetadataCache,
    song_title: &str,
    song_artists: Option<&[String]>,
) -> Result<Vec<SongMetadataResult>, MetadataProvidersUnavailableError> {
    search_song_metadata_results_in_internet_with_tz(client, cache, song_title, song_artists, 0)
}

/// Timezone-parameterized version of [`search_song_metadata_results_in_internet`].
pub fn search_song_metadata_results_in_internet_with_tz<T: HttpTransport, O: OnlineCheck, E: BuildEnv>(
    client: &NetClient<T, O, E>,
    cache: &mut MetadataCache,
    song_title: &str,
    song_artists: Option<&[String]>,
    utc_offset_minutes: i32,
) -> Result<Vec<SongMetadataResult>, MetadataProvidersUnavailableError> {
    let joined_artists = song_artists.map(|list| list.join(" "));
    let artist_arg = joined_artists.as_deref();

    // 1. iTunes
    let itunes_res: Result<Vec<SongMetadataResult>, SongMetadataError> = (|| {
        let req = build_itunes_search_request(song_title, artist_arg);
        let res = client.send(&req)?;
        if res.is_ok() {
            // Quirk preserved: TS clears `itunesHitsCache` as soon as `res.ok`, before JSON parse.
            cache.itunes_hits.clear();
        }
        let parsed = parse_itunes_search_response_with_tz(&res, utc_offset_minutes)?;
        if !parsed.is_empty() {
            cache.itunes_hits = parsed.clone();
        }
        Ok(parsed)
    })();

    // 2. Deezer
    let deezer_res: Result<Vec<SongMetadataResult>, SongMetadataError> = (|| {
        let req = build_deezer_search_request(song_title, artist_arg);
        let res = client.send(&req)?;
        parse_deezer_search_response(&res)
    })();

    // 3. Last.fm
    let lastfm_res: Result<Vec<SongMetadataResult>, SongMetadataError> = (|| {
        // Quirk preserved: `typeof LAST_FM_API_KEY !== 'string'` accepts `Some("")`, rejects `None`.
        let api_key = client.env(MAIN_VITE_LAST_FM_API_KEY).ok_or(SongMetadataError::MissingLastFmApiKey)?;
        let req = build_lastfm_search_request(api_key, song_title, artist_arg);
        let res = client.send(&req)?;
        let parsed = parse_lastfm_search_response(&res)?;
        if let Some(first) = parsed.first() {
            cache.last_fm_hit = Some((first.source_id.clone(), first.clone()));
        }
        Ok(parsed)
    })();

    let mut failures = 0usize;
    let mut combined = Vec::new();
    for outcome in [itunes_res, deezer_res, lastfm_res] {
        match outcome {
            Ok(items) => combined.extend(items),
            Err(_) => failures += 1,
        }
    }

    if failures == 3 {
        return Err(MetadataProvidersUnavailableError);
    }
    Ok(combined)
}

/// Fetches a single metadata result by provider and `source_id` (`fetchSongMetadataFromInternet`).
///
/// Serves `ITUNES` and `LAST_FM` from `cache` with no network call; fetches `DEEZER` over HTTP
/// and returns `None` on any error.
pub fn fetch_song_metadata_from_internet<T: HttpTransport, O: OnlineCheck, E: BuildEnv>(
    client: &NetClient<T, O, E>,
    cache: &MetadataCache,
    source: SongMetadataSource,
    source_id: &str,
) -> Option<SongMetadataResult> {
    fetch_song_metadata_from_internet_with_tz(client, cache, source, source_id, 0)
}

/// Timezone-parameterized version of [`fetch_song_metadata_from_internet`].
pub fn fetch_song_metadata_from_internet_with_tz<T: HttpTransport, O: OnlineCheck, E: BuildEnv>(
    client: &NetClient<T, O, E>,
    cache: &MetadataCache,
    source: SongMetadataSource,
    source_id: &str,
    utc_offset_minutes: i32,
) -> Option<SongMetadataResult> {
    match source {
        SongMetadataSource::LastFm => cache
            .last_fm_hit
            .as_ref()
            .filter(|(id, _)| id == source_id)
            .map(|(_, data)| data.clone()),
        SongMetadataSource::Itunes => cache.itunes_hits.iter().find(|hit| hit.source_id == source_id).cloned(),
        SongMetadataSource::Deezer => {
            let req = build_deezer_track_request(source_id);
            let res = client.send(&req).ok()?;
            parse_deezer_track_response_with_tz(&res, utc_offset_minutes).ok().flatten()
        }
    }
}
