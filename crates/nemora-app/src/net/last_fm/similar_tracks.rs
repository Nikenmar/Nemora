//! Last.fm `track.getSimilar` lookup
//! (`apps/desktop/src/platform/core/net/lastFm/getSimilarTracks.ts`).

use std::cmp::Ordering;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use thiserror::Error;

use crate::net::build_env::{BuildEnv, MAIN_VITE_LAST_FM_API_KEY};
use crate::net::client::{
    HttpRequest, HttpResponse, HttpTransport, NetClient, PrivacyEntry, TransportError, build_url_with_query,
};
use crate::net::is_online::OnlineCheck;
use crate::net::repository::{AudioInfo, NamedArtistRef, NetworkRepository, audio_info_from_savable_song};
use crate::net::song_info_lastfm::LAST_FM_BASE_URL;

/// One similar-track entry (`ParsedSimilarTrack`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ParsedSimilarTrack {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub song_data: Option<AudioInfo>,
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub artists: Option<Vec<String>>,
    #[serde(rename = "match")]
    pub match_score: f64,
    pub url: String,
}

/// Partitioned and score-sorted similar tracks (`NonNullable<SimilarTracksOutput>`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SimilarTracksOutput {
    pub sorted_avail_tracks: Vec<ParsedSimilarTrack>,
    pub sorted_un_avail_tracks: Vec<ParsedSimilarTrack>,
}

/// Detailed failure from building or parsing a Last.fm `track.getSimilar` call.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum LastFmSimilarError {
    #[error(transparent)]
    Transport(#[from] TransportError),
    #[error("LastFM api key not found.")]
    MissingApiKey,
    #[error("Song with {0} does not exist in the library.")]
    SongNotFound(String),
    #[error("Last.fm similar-tracks error {code} - {message}")]
    ApiError { code: String, message: String },
    #[error("Invalid Last.fm similar-tracks payload: {0}")]
    InvalidPayload(String),
}

fn sort_similar(tracks: &mut [ParsedSimilarTrack]) {
    tracks.sort_by(|a, b| b.match_score.partial_cmp(&a.match_score).unwrap_or(Ordering::Equal));
}

/// Builds the Last.fm `track.getSimilar` GET request (pure; accounted under [`PrivacyEntry::Pages`]).
pub fn build_request(
    api_key: &str,
    title: &str,
    artists: Option<&[NamedArtistRef]>,
) -> Result<HttpRequest, LastFmSimilarError> {
    if api_key.is_empty() {
        return Err(LastFmSimilarError::MissingApiKey);
    }
    let artists_str = artists
        .unwrap_or(&[])
        .iter()
        .map(|artist| artist.name.as_str())
        .collect::<Vec<_>>()
        .join(", ");
    let url = build_url_with_query(
        LAST_FM_BASE_URL,
        None,
        &[
            ("method", "track.getSimilar"),
            ("api_key", api_key),
            ("track", title),
            ("artist", &artists_str),
            ("limit", "10"),
            ("autocorrect", "1"),
            ("format", "json"),
        ],
    );
    Ok(HttpRequest::get(url, PrivacyEntry::Pages))
}

/// Parses a Last.fm `track.getSimilar` HTTP response against `repository` (pure).
pub fn parse_response<R: NetworkRepository + ?Sized>(
    response: &HttpResponse,
    repository: &R,
) -> Result<Option<SimilarTracksOutput>, LastFmSimilarError> {
    if !response.is_ok() {
        return Ok(None);
    }
    let payload: Value =
        serde_json::from_str(&response.body).map_err(|e| LastFmSimilarError::InvalidPayload(e.to_string()))?;
    let Some(root) = payload.as_object() else {
        return Err(LastFmSimilarError::InvalidPayload("response root is not an object".to_owned()));
    };
    if let Some(code_val) = root.get("error") {
        let code = match code_val {
            Value::String(s) => s.clone(),
            other => other.to_string(),
        };
        let message = root.get("message").and_then(Value::as_str).unwrap_or("").to_owned();
        return Err(LastFmSimilarError::ApiError { code, message });
    }
    let Some(tracks) = root.get("similartracks").and_then(|s| s.get("track")).and_then(Value::as_array) else {
        return Err(LastFmSimilarError::InvalidPayload("missing similartracks.track array".to_owned()));
    };

    let songs = repository.get_songs();
    let mut available = Vec::new();
    let mut unavailable = Vec::new();

    for track in tracks {
        let name = track
            .get("name")
            .and_then(Value::as_str)
            .ok_or_else(|| LastFmSimilarError::InvalidPayload("similar track missing name".to_owned()))?;
        let url = track
            .get("url")
            .and_then(Value::as_str)
            .ok_or_else(|| LastFmSimilarError::InvalidPayload("similar track missing url".to_owned()))?
            .to_owned();
        let match_score = track
            .get("match")
            .and_then(Value::as_f64)
            .ok_or_else(|| LastFmSimilarError::InvalidPayload("similar track missing numeric match".to_owned()))?;

        if let Some(song) = songs.iter().find(|s| s.title == name) {
            available.push(ParsedSimilarTrack {
                title: song.title.clone(),
                artists: song.artists.as_ref().map(|list| list.iter().map(|a| a.name.clone()).collect()),
                song_data: Some(audio_info_from_savable_song(repository, song)),
                match_score,
                url,
            });
        } else {
            let artist_name = track
                .get("artist")
                .and_then(|a| a.get("name"))
                .and_then(Value::as_str)
                .ok_or_else(|| LastFmSimilarError::InvalidPayload("similar track missing artist.name".to_owned()))?
                .to_owned();
            unavailable.push(ParsedSimilarTrack {
                title: name.to_owned(),
                artists: Some(vec![artist_name]),
                song_data: None,
                match_score,
                url,
            });
        }
    }

    sort_similar(&mut available);
    sort_similar(&mut unavailable);
    Ok(Some(SimilarTracksOutput { sorted_avail_tracks: available, sorted_un_avail_tracks: unavailable }))
}

/// Fetches and parses similar tracks for `song_id`, returning `None` on any failure
/// (matching `getSimilarTracks.ts`).
pub fn get_similar_tracks<T: HttpTransport, O: OnlineCheck, E: BuildEnv, R: NetworkRepository + ?Sized>(
    client: &NetClient<T, O, E>,
    repository: &R,
    song_id: &str,
) -> Option<SimilarTracksOutput> {
    let songs = repository.get_songs();
    let api_key = client.env(MAIN_VITE_LAST_FM_API_KEY)?;
    if api_key.is_empty() {
        return None;
    }
    client.check_gate(PrivacyEntry::Pages).ok()?;
    let selected_song = songs.into_iter().find(|song| song.song_id == song_id)?;
    let request = build_request(api_key, &selected_song.title, selected_song.artists.as_deref()).ok()?;
    let response = client.send(&request).ok()?;
    parse_response(&response, repository).ok().flatten()
}
