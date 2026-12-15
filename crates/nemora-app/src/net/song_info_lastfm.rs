//! Last.fm `track.getInfo` lookup (`apps/desktop/src/platform/core/net/fetchSongInfoFromLastFM.ts`).

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use thiserror::Error;

use super::build_env::{BuildEnv, MAIN_VITE_LAST_FM_API_KEY};
use super::client::{
    HttpRequest, HttpResponse, HttpTransport, NetClient, PrivacyEntry, TransportError, build_url_with_query, js_trim,
};
use super::deserialize_nullable;
use super::is_online::OnlineCheck;

pub(crate) const LAST_FM_BASE_URL: &str = "http://ws.audioscrobbler.com/2.0/";

/// Streamable flag object returned by Last.fm.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LastFmStreamable {
    #[serde(rename = "#text")]
    pub text: String,
    pub fulltrack: String,
}

/// Image entry returned by Last.fm (`{ "#text": url, "size": size }`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LastFmImage {
    #[serde(rename = "#text")]
    pub text: String,
    pub size: String,
}

/// Tag entry returned by Last.fm (`{ "name": ..., "url": ... }`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LastFmTag {
    pub name: String,
    pub url: String,
}

/// Track artist object in Last.fm `track.getInfo`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LastFmTrackArtist {
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mbid: Option<String>,
    pub url: String,
}

/// Track album object in Last.fm `track.getInfo`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LastFmTrackAlbum {
    pub artist: String,
    pub title: String,
    pub url: String,
    #[serde(default)]
    pub image: Vec<LastFmImage>,
}

/// Track top-tags container in Last.fm `track.getInfo`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LastFmTopTags {
    #[serde(default)]
    pub tag: Vec<LastFmTag>,
}

/// Track wiki entry in Last.fm `track.getInfo`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LastFmWiki {
    pub published: String,
    pub summary: String,
    pub content: String,
}

/// Typed `track` object returned by Last.fm `track.getInfo`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LastFmTrackData {
    pub name: String,
    pub url: String,
    pub duration: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub streamable: Option<LastFmStreamable>,
    pub listeners: String,
    pub playcount: String,
    pub artist: LastFmTrackArtist,
    #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "deserialize_nullable")]
    pub album: Option<Option<LastFmTrackAlbum>>,
    #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "deserialize_nullable")]
    pub toptags: Option<Option<LastFmTopTags>>,
    #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "deserialize_nullable")]
    pub wiki: Option<Option<LastFmWiki>>,
    #[serde(flatten)]
    pub extra: BTreeMap<String, Value>,
}

/// Success payload returned by [`fetch_song_info_from_last_fm`] (`LastFMTrackInfoApi`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LastFmTrackInfoApi {
    #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "deserialize_nullable")]
    pub track: Option<Option<LastFmTrackData>>,
    #[serde(flatten)]
    pub extra: BTreeMap<String, Value>,
}

/// Failure from [`fetch_song_info_from_last_fm`].
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum LastFmSongInfoError {
    #[error("NO_NETWORK_CONNECTION")]
    NoNetworkConnection,
    #[error("network request blocked by privacy settings: {0}")]
    ForbiddenByPrivacy(PrivacyEntry),
    #[error("LastFM api key not found.")]
    MissingApiKey,
    #[error("At least one artist name is required.")]
    MissingArtist,
    #[error("Failed to fetch song info from LastFM")]
    HttpStatus { status: u16, status_text: String },
    #[error("An error occurred when fetching data. Error code : {code}; Reason: {reason}")]
    ApiError { code: String, reason: String },
    #[error("An error occurred when parsing fetched data. error : {0}")]
    InvalidPayload(String),
    #[error("An error occurred when parsing fetched data. error : {0}")]
    Transport(String),
}

impl From<TransportError> for LastFmSongInfoError {
    fn from(value: TransportError) -> Self {
        match value {
            TransportError::Offline => Self::NoNetworkConnection,
            TransportError::ForbiddenByPrivacy(entry) => Self::ForbiddenByPrivacy(entry),
            TransportError::Http(message) => Self::Transport(message),
        }
    }
}

/// Builds the Last.fm `track.getInfo` request (pure; accounted under [`PrivacyEntry::Pages`]).
pub fn build_request(
    api_key: &str,
    song_title: &str,
    artist_names: &[String],
) -> Result<HttpRequest, LastFmSongInfoError> {
    if api_key.is_empty() {
        return Err(LastFmSongInfoError::MissingApiKey);
    }
    let first_artist = artist_names.first().ok_or(LastFmSongInfoError::MissingArtist)?;
    let url = build_url_with_query(
        LAST_FM_BASE_URL,
        None,
        &[
            ("method", "track.getInfo"),
            ("format", "json"),
            ("autocorrect", "1"),
            ("api_key", api_key),
            ("track", js_trim(song_title)),
            ("artist", js_trim(first_artist)),
        ],
    );
    Ok(HttpRequest::get(url, PrivacyEntry::Pages))
}

/// Parses a Last.fm `track.getInfo` HTTP response (pure).
pub fn parse_response(response: &HttpResponse) -> Result<LastFmTrackInfoApi, LastFmSongInfoError> {
    if !response.is_ok() {
        return Err(LastFmSongInfoError::HttpStatus {
            status: response.status,
            status_text: response.status_text.clone(),
        });
    }
    let payload: Value =
        serde_json::from_str(&response.body).map_err(|e| LastFmSongInfoError::InvalidPayload(e.to_string()))?;
    // In JS, `'error' in data` throws TypeError on null/primitives and checks own property on objects.
    let obj = match &payload {
        Value::Object(map) => map,
        Value::Array(_) => {
            return Err(LastFmSongInfoError::InvalidPayload("unexpected JSON array".to_owned()));
        }
        _ => {
            return Err(LastFmSongInfoError::InvalidPayload(
                "Cannot use 'in' operator to search for 'error' in non-object".to_owned(),
            ));
        }
    };
    if let Some(code_val) = obj.get("error") {
        let code = match code_val {
            Value::String(s) => s.clone(),
            other => other.to_string(),
        };
        let reason = obj
            .get("message")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .unwrap_or("Unknown reason")
            .to_owned();
        return Err(LastFmSongInfoError::ApiError { code, reason });
    }
    serde_json::from_value(payload).map_err(|e| LastFmSongInfoError::InvalidPayload(e.to_string()))
}

/// Fetches track metadata from Last.fm (`fetchSongInfoFromLastFM.ts`).
pub fn fetch_song_info_from_last_fm<T: HttpTransport, O: OnlineCheck, E: BuildEnv>(
    client: &NetClient<T, O, E>,
    song_title: &str,
    artist_names: &[String],
) -> Result<LastFmTrackInfoApi, LastFmSongInfoError> {
    client.check_gate(PrivacyEntry::Pages)?;
    let api_key = client.env(MAIN_VITE_LAST_FM_API_KEY).unwrap_or("");
    let request = build_request(api_key, song_title, artist_names)?;
    let response = client.send(&request)?;
    parse_response(&response)
}
