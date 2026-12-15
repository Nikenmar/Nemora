//! Last.fm `album.getInfo` lookup
//! (`apps/desktop/src/platform/core/net/lastFm/getAlbumInfoFromLastFM.ts`).

use std::cmp::Ordering;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use thiserror::Error;

use crate::net::build_env::{BuildEnv, MAIN_VITE_LAST_FM_API_KEY};
use crate::net::client::{
    HttpRequest, HttpResponse, HttpTransport, NetClient, PrivacyEntry, TransportError, build_url_with_query,
};
use crate::net::is_online::OnlineCheck;
use crate::net::repository::{AudioInfo, NetworkRepository, SavableAlbum, audio_info_from_savable_song};
use crate::net::song_info_lastfm::{LAST_FM_BASE_URL, LastFmTag};

/// One track entry on a [`LastFmAlbumInfo`] response (`ParsedAlbumTrack`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ParsedAlbumTrack {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub song_data: Option<AudioInfo>,
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub artists: Option<Vec<String>>,
    pub url: String,
    pub rank: f64,
}

/// Parsed album tracks, tags and wiki returned by Last.fm (`LastFMAlbumInfo`).
///
/// `tags` holds `Option<LastFmTag>` to preserve the JavaScript quirk where `typeof null === 'object'`
/// causes `tags: { "tag": null }` to produce `[null]`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LastFmAlbumInfo {
    pub sorted_avail_album_tracks: Vec<ParsedAlbumTrack>,
    pub sorted_avail_non_album_tracks: Vec<ParsedAlbumTrack>,
    pub sorted_un_avail_album_tracks: Vec<ParsedAlbumTrack>,
    pub sorted_all_album_tracks: Vec<ParsedAlbumTrack>,
    pub sorted_all_tracks: Vec<ParsedAlbumTrack>,
    pub tags: Vec<Option<LastFmTag>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wiki: Option<String>,
}

/// Detailed failure from building or parsing a Last.fm `album.getInfo` call.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum LastFmAlbumError {
    #[error(transparent)]
    Transport(#[from] TransportError),
    #[error("LastFM api key not found.")]
    MissingApiKey,
    #[error("Album with {0} does not exist in the library.")]
    AlbumNotFound(String),
    #[error("Last.fm album error {code} - {message}")]
    ApiError { code: String, message: String },
    #[error("Invalid Last.fm album payload: {0}")]
    InvalidPayload(String),
}

fn sort_tracks(tracks: &mut [ParsedAlbumTrack]) {
    tracks.sort_by(|a, b| a.rank.partial_cmp(&b.rank).unwrap_or(Ordering::Equal));
}

fn parse_album_tags(tags_field: Option<&Value>) -> Result<Vec<Option<LastFmTag>>, LastFmAlbumError> {
    let Some(tag_val) = tags_field.and_then(|t| t.get("tag")) else {
        return Ok(Vec::new());
    };
    match tag_val {
        Value::Array(items) => items
            .iter()
            .map(|item| {
                if item.is_null() {
                    Ok(None)
                } else {
                    serde_json::from_value(item.clone())
                        .map(Some)
                        .map_err(|e| LastFmAlbumError::InvalidPayload(e.to_string()))
                }
            })
            .collect(),
        Value::Object(_) => {
            let parsed: LastFmTag =
                serde_json::from_value(tag_val.clone()).map_err(|e| LastFmAlbumError::InvalidPayload(e.to_string()))?;
            Ok(vec![Some(parsed)])
        }
        // JS quirk: `typeof null === 'object'` makes `getParsedAlbumTags(null)` return `[null]`.
        Value::Null => Ok(vec![None]),
        _ => Ok(Vec::new()),
    }
}

/// Builds the Last.fm `album.getInfo` GET request (pure; accounted under [`PrivacyEntry::Pages`]).
pub fn build_request(api_key: &str, album: &SavableAlbum) -> Result<HttpRequest, LastFmAlbumError> {
    if api_key.is_empty() {
        return Err(LastFmAlbumError::MissingApiKey);
    }
    let artists_str = album
        .artists
        .as_deref()
        .unwrap_or(&[])
        .iter()
        .map(|artist| artist.name.as_str())
        .collect::<Vec<_>>()
        .join(", ");
    let url = build_url_with_query(
        LAST_FM_BASE_URL,
        None,
        &[
            ("method", "album.getInfo"),
            ("api_key", api_key),
            ("album", &album.title),
            ("artist", &artists_str),
            ("limit", "10"),
            ("autocorrect", "1"),
            ("format", "json"),
        ],
    );
    Ok(HttpRequest::get(url, PrivacyEntry::Pages))
}

/// What Last.fm tells of an album, before anything is looked for in the library.
#[derive(Debug, Clone, PartialEq)]
pub struct RemoteAlbum {
    /// `None` when the answer has no list of them.
    pub tracks: Option<Vec<RemoteTrack>>,
    pub tags: Vec<Option<LastFmTag>>,
    pub wiki: Option<String>,
}

/// A track of a [`RemoteAlbum`].
#[derive(Debug, Clone, PartialEq)]
pub struct RemoteTrack {
    pub title: String,
    pub artist: Option<String>,
    pub url: String,
    pub rank: f64,
}

fn read_track(track: &Value) -> Result<RemoteTrack, LastFmAlbumError> {
    let missing = |what: &str| LastFmAlbumError::InvalidPayload(format!("track missing {what}"));
    let title = track.get("name").and_then(Value::as_str).ok_or_else(|| missing("name"))?.to_owned();
    let url = track.get("url").and_then(Value::as_str).ok_or_else(|| missing("url"))?.to_owned();
    let rank = match track.get("@attr").and_then(|a| a.get("rank")).ok_or_else(|| missing("@attr.rank"))? {
        Value::Number(n) => n.as_f64().unwrap_or(0.0),
        Value::String(s) => s.parse::<f64>().unwrap_or(0.0),
        _ => return Err(LastFmAlbumError::InvalidPayload("invalid track rank".to_owned())),
    };
    let artist = track.get("artist").and_then(|a| a.get("name")).and_then(Value::as_str).map(str::to_owned);
    Ok(RemoteTrack { title, artist, url, rank })
}

/// Reads a Last.fm `album.getInfo` HTTP response (pure); `None` when it is not a success.
pub fn read_response(response: &HttpResponse) -> Result<Option<RemoteAlbum>, LastFmAlbumError> {
    if !response.is_ok() {
        return Ok(None);
    }
    let payload: Value =
        serde_json::from_str(&response.body).map_err(|e| LastFmAlbumError::InvalidPayload(e.to_string()))?;
    let Some(root) = payload.as_object() else {
        return Err(LastFmAlbumError::InvalidPayload("response root is not an object".to_owned()));
    };
    if let Some(code_val) = root.get("error") {
        let code = match code_val {
            Value::String(s) => s.clone(),
            other => other.to_string(),
        };
        let message = root.get("message").and_then(Value::as_str).unwrap_or("").to_owned();
        return Err(LastFmAlbumError::ApiError { code, message });
    }
    let Some(album_obj) = root.get("album").and_then(Value::as_object) else {
        return Err(LastFmAlbumError::InvalidPayload("missing album object".to_owned()));
    };

    let tags = parse_album_tags(album_obj.get("tags"))?;
    let tracks = album_obj
        .get("tracks")
        .and_then(|t| t.get("track"))
        .and_then(Value::as_array)
        .map(|tracks| tracks.iter().map(read_track).collect::<Result<Vec<_>, _>>())
        .transpose()?;
    let wiki = album_obj.get("wiki").and_then(|w| w.get("summary")).and_then(Value::as_str).map(str::to_owned);
    Ok(Some(RemoteAlbum { tracks, tags, wiki }))
}

/// Parses a Last.fm `album.getInfo` HTTP response against `album` and `repository` (pure).
pub fn parse_response<R: NetworkRepository + ?Sized>(
    response: &HttpResponse,
    album: &SavableAlbum,
    repository: &R,
) -> Result<Option<LastFmAlbumInfo>, LastFmAlbumError> {
    let Some(RemoteAlbum { tracks, tags, wiki }) = read_response(response)? else { return Ok(None) };

    // JS quirk: when `tracks?.track` is missing or a single object instead of an array, TS returns
    // all five track lists empty and omits `wiki` even if `wiki.summary` was present.
    let Some(tracks) = tracks else {
        return Ok(Some(LastFmAlbumInfo {
            sorted_all_tracks: Vec::new(),
            sorted_all_album_tracks: Vec::new(),
            sorted_avail_album_tracks: Vec::new(),
            sorted_avail_non_album_tracks: Vec::new(),
            sorted_un_avail_album_tracks: Vec::new(),
            tags,
            wiki: None,
        }));
    };

    let songs = repository.get_songs();
    let album_song_ids: Vec<&str> = album.songs.iter().map(|s| s.song_id.as_str()).collect();

    let mut available_linked = Vec::new();
    let mut available_unlinked = Vec::new();
    let mut unavailable = Vec::new();

    for RemoteTrack { title, artist, url, rank } in tracks {
        if let Some(song) = songs.iter().find(|s| s.title == title) {
            let entry = ParsedAlbumTrack {
                title: song.title.clone(),
                artists: song.artists.as_ref().map(|list| list.iter().map(|a| a.name.clone()).collect()),
                song_data: Some(audio_info_from_savable_song(repository, song)),
                url,
                rank,
            };
            if album_song_ids.contains(&song.song_id.as_str()) {
                available_linked.push(entry);
            } else {
                available_unlinked.push(entry);
            }
        } else {
            let artist_name =
                artist.ok_or_else(|| LastFmAlbumError::InvalidPayload("track missing artist.name".to_owned()))?;
            unavailable.push(ParsedAlbumTrack { title, artists: Some(vec![artist_name]), song_data: None, url, rank });
        }
    }

    sort_tracks(&mut available_linked);
    sort_tracks(&mut available_unlinked);
    sort_tracks(&mut unavailable);

    let mut sorted_all_album_tracks = Vec::with_capacity(available_linked.len() + unavailable.len());
    sorted_all_album_tracks.extend(available_linked.iter().cloned());
    sorted_all_album_tracks.extend(unavailable.iter().cloned());
    sort_tracks(&mut sorted_all_album_tracks);

    let mut sorted_all_tracks =
        Vec::with_capacity(available_linked.len() + available_unlinked.len() + unavailable.len());
    sorted_all_tracks.extend(available_linked.iter().cloned());
    sorted_all_tracks.extend(available_unlinked.iter().cloned());
    sorted_all_tracks.extend(unavailable.iter().cloned());
    sort_tracks(&mut sorted_all_tracks);

    Ok(Some(LastFmAlbumInfo {
        sorted_all_tracks,
        sorted_all_album_tracks,
        sorted_avail_album_tracks: available_linked,
        sorted_avail_non_album_tracks: available_unlinked,
        sorted_un_avail_album_tracks: unavailable,
        tags,
        wiki,
    }))
}

/// Fetches and parses Last.fm album info for `album_id`, returning `None` on any failure
/// (matching `getAlbumInfoFromLastFM.ts`).
pub fn get_album_info_from_last_fm<T: HttpTransport, O: OnlineCheck, E: BuildEnv, R: NetworkRepository + ?Sized>(
    client: &NetClient<T, O, E>,
    repository: &R,
    album_id: &str,
) -> Option<LastFmAlbumInfo> {
    let albums = repository.get_albums();
    let api_key = client.env(MAIN_VITE_LAST_FM_API_KEY)?;
    if api_key.is_empty() {
        return None;
    }
    client.check_gate(PrivacyEntry::Pages).ok()?;
    let selected_album = albums.into_iter().find(|album| album.album_id == album_id)?;
    let request = build_request(api_key, &selected_album).ok()?;
    let response = client.send(&request).ok()?;
    parse_response(&response, &selected_album, repository).ok().flatten()
}
