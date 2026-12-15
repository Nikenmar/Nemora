//! Last.fm `artist.getinfo` lookup
//! (`apps/desktop/src/platform/core/net/lastFm/getArtistInfoFromLastFM.ts`).

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use thiserror::Error;

use crate::net::build_env::{BuildEnv, MAIN_VITE_LAST_FM_API_KEY};
use crate::net::client::{
    HttpRequest, HttpResponse, HttpTransport, NetClient, PrivacyEntry, TransportError, build_url_with_query, js_trim,
};
use crate::net::deserialize_nullable;
use crate::net::is_online::OnlineCheck;
use crate::net::song_info_lastfm::{LAST_FM_BASE_URL, LastFmImage, LastFmTag};

/// Listener and playcount strings in Last.fm `artist.getinfo`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LastFmArtistStats {
    pub listeners: String,
    pub playcount: String,
}

/// Similar-artist element in Last.fm `artist.getinfo`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LastFmSimilarArtistElement {
    pub name: String,
    pub url: String,
    #[serde(default)]
    pub image: Vec<LastFmImage>,
}

/// Similar-artists wrapper in Last.fm `artist.getinfo`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LastFmArtistSimilar {
    #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "deserialize_nullable")]
    pub artist: Option<Option<Vec<LastFmSimilarArtistElement>>>,
}

/// Tags wrapper in Last.fm `artist.getinfo`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LastFmArtistTags {
    #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "deserialize_nullable")]
    pub tag: Option<Option<Vec<LastFmTag>>>,
}

/// Artist biography block in Last.fm `artist.getinfo`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LastFmArtistBio {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub links: Option<Value>,
    pub published: String,
    pub summary: String,
    pub content: String,
}

/// Typed `artist` object returned by Last.fm `artist.getinfo`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LastFmArtistInfoData {
    pub name: String,
    pub mbid: String,
    pub url: String,
    #[serde(default)]
    pub image: Vec<LastFmImage>,
    pub streamable: String,
    pub ontour: String,
    pub stats: LastFmArtistStats,
    #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "deserialize_nullable")]
    pub similar: Option<Option<LastFmArtistSimilar>>,
    #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "deserialize_nullable")]
    pub tags: Option<Option<LastFmArtistTags>>,
    #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "deserialize_nullable")]
    pub bio: Option<Option<LastFmArtistBio>>,
    #[serde(flatten)]
    pub extra: BTreeMap<String, Value>,
}

/// Success payload returned by [`get_artist_info_from_last_fm`] (`LastFmArtistInfoAPI`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LastFmArtistInfoApi {
    #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "deserialize_nullable")]
    pub artist: Option<Option<LastFmArtistInfoData>>,
    #[serde(flatten)]
    pub extra: BTreeMap<String, Value>,
}

/// Failure from [`get_artist_info_from_last_fm`].
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum LastFmArtistInfoError {
    #[error("NO_NETWORK_CONNECTION")]
    NoNetworkConnection,
    #[error("network request blocked by privacy settings: {0}")]
    ForbiddenByPrivacy(PrivacyEntry),
    #[error("LAST_FM_API_KEY not found")]
    MissingApiKey,
    #[error("Artist info not found in the internet.")]
    ApiError { code: String, message: String },
    #[error("Failed to fetch artist data from LastFM")]
    HttpStatus { status: u16, status_text: String },
    #[error("An error occurred when parsing fetched data. error : {0}")]
    InvalidPayload(String),
    #[error("An error occurred when parsing fetched data. error : {0}")]
    Transport(String),
}

impl From<TransportError> for LastFmArtistInfoError {
    fn from(value: TransportError) -> Self {
        match value {
            TransportError::Offline => Self::NoNetworkConnection,
            TransportError::ForbiddenByPrivacy(entry) => Self::ForbiddenByPrivacy(entry),
            TransportError::Http(message) => Self::Transport(message),
        }
    }
}

/// Builds the Last.fm `artist.getinfo` GET request (pure; accounted under [`PrivacyEntry::Pages`]).
///
/// Mirrors the TypeScript quirk: an empty `api_key` (`""`) is accepted here because TS checks
/// `typeof LAST_FM_API_KEY !== 'string'` rather than `!LAST_FM_API_KEY`.
pub fn build_request(api_key: &str, artist_name: &str) -> HttpRequest {
    let url = build_url_with_query(
        LAST_FM_BASE_URL,
        None,
        &[
            ("method", "artist.getinfo"),
            ("format", "json"),
            ("autocorrect", "1"),
            ("artist", js_trim(artist_name)),
            ("api_key", api_key),
        ],
    );
    HttpRequest::get(url, PrivacyEntry::Pages)
}

/// Parses a Last.fm `artist.getinfo` HTTP response (pure).
pub fn parse_response(response: &HttpResponse) -> Result<LastFmArtistInfoApi, LastFmArtistInfoError> {
    if !response.is_ok() {
        return Err(LastFmArtistInfoError::HttpStatus {
            status: response.status,
            status_text: response.status_text.clone(),
        });
    }
    let payload: Value =
        serde_json::from_str(&response.body).map_err(|e| LastFmArtistInfoError::InvalidPayload(e.to_string()))?;
    let Some(obj) = payload.as_object() else {
        return Err(LastFmArtistInfoError::InvalidPayload(
            "Cannot use 'in' operator to search for 'error' in non-object".to_owned(),
        ));
    };
    if let Some(code_val) = obj.get("error") {
        let code = match code_val {
            Value::String(s) => s.clone(),
            other => other.to_string(),
        };
        let message = obj.get("message").and_then(Value::as_str).unwrap_or("").to_owned();
        return Err(LastFmArtistInfoError::ApiError { code, message });
    }
    serde_json::from_value(payload).map_err(|e| LastFmArtistInfoError::InvalidPayload(e.to_string()))
}

/// Fetches artist bio, tags and similar artists from Last.fm (`getArtistInfoFromLastFM.ts`).
pub fn get_artist_info_from_last_fm<T: HttpTransport, O: OnlineCheck, E: BuildEnv>(
    client: &NetClient<T, O, E>,
    artist_name: &str,
) -> Result<LastFmArtistInfoApi, LastFmArtistInfoError> {
    client.check_gate(PrivacyEntry::Pages)?;
    // TS checks `typeof LAST_FM_API_KEY !== 'string'`, so `Some("")` proceeds while `None` fails.
    let api_key = client.env(MAIN_VITE_LAST_FM_API_KEY).ok_or(LastFmArtistInfoError::MissingApiKey)?;
    let request = build_request(api_key, artist_name);
    let response = client.send(&request)?;
    parse_response(&response)
}
