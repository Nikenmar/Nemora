//! The cover of a song on the internet, by its names. New in 3.1, for the Discord status: Discord shows
//! only pictures it can load itself, never one of a file.
//!
//! Deezer is asked first and iTunes after it, as both count their limits for every user apart. A hit
//! has to be the same recording ([`Matcher`]): a wrong cover is worse than none.

use nemora_core::playlist_match::{Candidate, Matcher, Wanted};
use nemora_core::search::fold::fold;
use serde_json::Value;

use super::client::{HttpRequest, HttpTransport, NetClient, PrivacyEntry, TransportError, build_url_with_query};
use super::is_online::OnlineCheck;
use super::song_metadata::build_itunes_search_request;

/// What a song is looked for by.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct SongNames {
    pub title: String,
    pub artists: Vec<String>,
    pub album: Option<String>,
    pub duration_ms: Option<u64>,
}

struct Hit {
    title: String,
    artist: String,
    album: String,
    duration_ms: u64,
    cover: String,
}

/// The address of the cover, `None` if neither service has the song. An error says that one of them
/// could not be asked, so the song may be asked of again.
pub fn find_song_cover<T: HttpTransport, O: OnlineCheck, E>(
    client: &NetClient<T, O, E>,
    song: &SongNames,
) -> Result<Option<String>, TransportError> {
    let deezer = ask(client, deezer_request(song), "data", deezer_hit).map(|hits| choose(song, &hits));
    if let Ok(Some(cover)) = deezer {
        return Ok(Some(cover));
    }
    let itunes = ask(client, itunes_request(song), "results", itunes_hit).map(|hits| choose(song, &hits))?;
    if itunes.is_some() { Ok(itunes) } else { deezer }
}

fn deezer_request(song: &SongNames) -> HttpRequest {
    // With `track:` and `artist:` Deezer finds one song in ten (2026-12-19).
    let query = format!("{} {}", song.title, song.artists.first().map_or("", String::as_str));
    let url = build_url_with_query("https://api.deezer.com", Some("/search"), &[("q", query.trim())]);
    HttpRequest::get(url, PrivacyEntry::Discord)
}

fn itunes_request(song: &SongNames) -> HttpRequest {
    let request = build_itunes_search_request(&song.title, song.artists.first().map(String::as_str));
    HttpRequest { privacy: PrivacyEntry::Discord, ..request }
}

fn ask<T: HttpTransport, O: OnlineCheck, E>(
    client: &NetClient<T, O, E>,
    request: HttpRequest,
    list: &str,
    read: fn(&Value) -> Option<Hit>,
) -> Result<Vec<Hit>, TransportError> {
    let response = client.send(&request)?;
    let answer: Value = serde_json::from_str(&response.body).unwrap_or_default();
    // Deezer says that it was asked too often with a 200 and no list.
    match answer.get(list).and_then(Value::as_array) {
        Some(hits) if response.is_ok() => Ok(hits.iter().filter_map(read).collect()),
        _ => Err(TransportError::Http(format!("status {} and no list of songs", response.status))),
    }
}

fn deezer_hit(hit: &Value) -> Option<Hit> {
    let cover = hit["album"]["cover_big"].as_str()?;
    // An album with no picture has an address with nothing between the slashes.
    (!cover.contains("/cover//")).then_some(Hit {
        title: hit["title"].as_str()?.to_owned(),
        artist: hit["artist"]["name"].as_str()?.to_owned(),
        album: hit["album"]["title"].as_str().unwrap_or_default().to_owned(),
        duration_ms: hit["duration"].as_u64()? * 1000,
        cover: cover.to_owned(),
    })
}

fn itunes_hit(hit: &Value) -> Option<Hit> {
    Some(Hit {
        title: hit["trackName"].as_str()?.to_owned(),
        artist: hit["artistName"].as_str()?.to_owned(),
        album: hit["collectionName"].as_str().unwrap_or_default().to_owned(),
        duration_ms: hit["trackTimeMillis"].as_u64()?,
        cover: hit["artworkUrl100"].as_str()?.replace("100x100bb", "500x500bb"),
    })
}

/// The cover of the hit that is the song: of the song's own album if it is there, and of another
/// length only if none is of the same, as a cover does not change with it.
fn choose(song: &SongNames, hits: &[Hit]) -> Option<String> {
    let album = song.album.as_deref().map(fold).filter(|album| !album.is_empty());
    let of_album = hits.iter().filter(|hit| album.as_ref().is_some_and(|album| fold(&hit.album) == *album)).collect();
    [of_album, hits.iter().collect::<Vec<_>>()].into_iter().find_map(|hits| {
        let candidates = hits.iter().enumerate().map(|(at, hit)| Candidate {
            song_id: at.to_string(),
            title: hit.title.clone(),
            artists: vec![hit.artist.clone()],
            duration_ms: hit.duration_ms,
        });
        let matcher = Matcher::new(candidates.collect());
        let wanted = |duration_ms| Wanted { title: song.title.clone(), artists: song.artists.clone(), duration_ms };
        let found = matcher.find(&wanted(song.duration_ms)).or_else(|| matcher.find(&wanted(None)))?;
        Some(hits[found.song_id.parse::<usize>().ok()?].cover.clone())
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::net::{FixedOnlineCheck, HttpResponse, MapBuildEnv, PrivacyPolicy};
    use serde_json::json;

    /// What Deezer and iTunes answer.
    struct Services(Value, Value);

    impl HttpTransport for Services {
        fn send(&self, request: &HttpRequest) -> Result<HttpResponse, TransportError> {
            assert_eq!(request.privacy, PrivacyEntry::Discord);
            let body = if request.url.starts_with("https://api.deezer.com/search?q=") { &self.0 } else { &self.1 };
            Ok(HttpResponse { status: 200, status_text: String::new(), body: body.to_string() })
        }
    }

    fn deezer(title: &str, album: &str, seconds: u64, cover: &str) -> Value {
        json!({ "title": title, "duration": seconds, "artist": { "name": "Band" },
                "album": { "title": album, "cover_big": format!("https://deezer/cover/{cover}/500.jpg") } })
    }

    fn find(deezer: Value, itunes: Value) -> Result<Option<String>, TransportError> {
        let env = MapBuildEnv::new();
        let client =
            NetClient::with_parts(Services(deezer, itunes), FixedOnlineCheck(true), env, PrivacyPolicy::allow_all());
        let song = SongNames {
            title: "Song (Slowed)".to_owned(),
            artists: vec!["Band".to_owned(), "Guest".to_owned()],
            album: Some("Night".to_owned()),
            duration_ms: Some(200_400),
        };
        find_song_cover(&client, &song)
    }

    #[test]
    fn the_cover_is_of_the_same_recording_and_of_its_own_album_first() {
        let hits = json!({ "data": [
            deezer("Song", "Night", 200, "original"),
            deezer("Song - Slowed", "Hits", 200, "collection"),
            deezer("Song - Slowed", "Night", 201, ""),
            deezer("Song - Slowed", "NIGHT", 215, "night"),
        ] });
        assert_eq!(find(hits, json!({})).unwrap().as_deref(), Some("https://deezer/cover/night/500.jpg"));
        let hits = json!({ "data": [deezer("Song (Slowed)", "Hits", 200, "collection")] });
        assert_eq!(find(hits, json!({})).unwrap().as_deref(), Some("https://deezer/cover/collection/500.jpg"));
    }

    #[test]
    fn itunes_is_asked_after_deezer_and_an_error_is_not_an_absence() {
        let other = || json!({ "data": [deezer("Song", "Night", 200, "original")] });
        let itunes = json!({ "results": [
            { "collectionName": "A music video's hit has no name of a track" },
            { "trackName": "Song (Slowed)", "artistName": "Band", "trackTimeMillis": 200_000,
              "artworkUrl100": "https://itunes/100x100bb.jpg" },
        ] });
        let quota = json!({ "error": { "code": 4, "message": "Quota limit exceeded" } });
        let found = Some("https://itunes/500x500bb.jpg");
        assert_eq!(find(other(), itunes.clone()).unwrap().as_deref(), found);
        assert_eq!(find(quota.clone(), itunes).unwrap().as_deref(), found);
        assert_eq!(find(other(), json!({ "results": [] })).unwrap(), None);
        assert!(find(quota, json!({ "results": [] })).is_err());
        assert!(find(other(), json!({})).is_err());
    }
}
