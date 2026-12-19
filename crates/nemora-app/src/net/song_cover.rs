//! The cover of a song on the internet, by its names. New in 3.1, for the Discord status: Discord shows
//! only pictures it can load itself, never one of a file.
//!
//! Deezer is asked first and iTunes after it, as both count their limits for every user apart. A hit
//! has to be the song ([`Matcher`]): its own recording first, and the original for a slowed or
//! nightcore upload, which the services rarely have. The cover of another song is worse than none.

use nemora_core::playlist_match::{Candidate, Matcher, Wanted, title_without_version};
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
    let titles = titles(&song.title);
    let artist = song.artists.first().map_or("", String::as_str);
    let mut failed = None;
    for service in [Service::Deezer, Service::Itunes] {
        for title in &titles {
            match service.ask(client, title, artist) {
                Ok(hits) => {
                    if let Some(cover) = choose(song, &titles, &hits) {
                        return Ok(Some(cover));
                    }
                }
                // The service, not the title, failed.
                Err(error) => {
                    failed.get_or_insert(error);
                    break;
                }
            }
        }
    }
    failed.map_or(Ok(None), Err)
}

/// The titles a song is looked for by, the whole one first. The services know "旅人の唄 (Tabibito no
/// Uta) OP1" only as "旅人の唄", and an upload's "(Nightcore)" by the song it was made of.
fn titles(title: &str) -> Vec<String> {
    const OPEN: [char; 5] = ['(', '[', '{', '（', '【'];
    const CLOSE: [char; 5] = [')', ']', '}', '）', '】'];
    let plain = title_without_version(title);
    let before = plain.split(OPEN).next().unwrap_or_default();
    let inside = plain.split(OPEN).skip(1).filter_map(|part| part.split(CLOSE).next());
    let mut titles: Vec<String> = Vec::new();
    for title in [title, &plain, before].into_iter().chain(inside) {
        let title = title.trim();
        let known = titles.iter().any(|known| known.to_lowercase() == title.to_lowercase());
        if title.chars().count() > 1 && !known {
            titles.push(title.to_owned());
        }
    }
    titles
}

#[derive(Clone, Copy)]
enum Service {
    Deezer,
    Itunes,
}

impl Service {
    fn ask<T: HttpTransport, O: OnlineCheck, E>(
        self,
        client: &NetClient<T, O, E>,
        title: &str,
        artist: &str,
    ) -> Result<Vec<Hit>, TransportError> {
        match self {
            Self::Deezer => {
                // With `track:` and `artist:` Deezer finds one song in ten (2026-12-19).
                let query = format!("{title} {artist}");
                let url = build_url_with_query("https://api.deezer.com", Some("/search"), &[("q", query.trim())]);
                ask(client, HttpRequest::get(url, PrivacyEntry::Discord), "data", deezer_hit)
            }
            Self::Itunes => {
                let request = build_itunes_search_request(title, Some(artist));
                ask(client, HttpRequest { privacy: PrivacyEntry::Discord, ..request }, "results", itunes_hit)
            }
        }
    }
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

/// The cover of the hit that is the song, of its own album first: of the same version, at the same
/// length first, and else of the song in any version, as an upload's "(Nightcore)" has the cover of
/// the song it was made of.
fn choose(song: &SongNames, titles: &[String], hits: &[Hit]) -> Option<String> {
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
        let wanted =
            |title: &String, duration_ms| Wanted { title: title.clone(), artists: song.artists.clone(), duration_ms };
        let whole = titles.first()?;
        let found = matcher
            .find(&wanted(whole, song.duration_ms))
            .or_else(|| matcher.find(&wanted(whole, None)))
            .or_else(|| titles.iter().find_map(|title| matcher.find_any_version(&wanted(title, None))))?;
        Some(hits[found.song_id.parse::<usize>().ok()?].cover.clone())
    })
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use super::*;
    use crate::net::{FixedOnlineCheck, HttpResponse, MapBuildEnv, PrivacyPolicy};
    use serde_json::json;

    /// What Deezer and iTunes answer to an address, and the addresses asked.
    struct Services(Box<dyn Fn(&str) -> Value>, RefCell<Vec<String>>);

    impl HttpTransport for Services {
        fn send(&self, request: &HttpRequest) -> Result<HttpResponse, TransportError> {
            assert_eq!(request.privacy, PrivacyEntry::Discord);
            self.1.borrow_mut().push(request.url.clone());
            let body = (self.0)(&request.url).to_string();
            Ok(HttpResponse { status: 200, status_text: String::new(), body })
        }
    }

    fn is_deezer(url: &str) -> bool {
        url.starts_with("https://api.deezer.com/search?q=")
    }

    fn deezer(title: &str, album: &str, seconds: u64, cover: &str) -> Value {
        json!({ "title": title, "duration": seconds, "artist": { "name": "Band" },
                "album": { "title": album, "cover_big": format!("https://deezer/cover/{cover}/500.jpg") } })
    }

    fn song(title: &str) -> SongNames {
        SongNames {
            title: title.to_owned(),
            artists: vec!["Band".to_owned(), "Guest".to_owned()],
            album: Some("Night".to_owned()),
            duration_ms: Some(200_400),
        }
    }

    fn look(
        title: &str,
        answer: impl Fn(&str) -> Value + 'static,
    ) -> (Result<Option<String>, TransportError>, Vec<String>) {
        let services = Services(Box::new(answer), RefCell::new(Vec::new()));
        let client =
            NetClient::with_parts(services, FixedOnlineCheck(true), MapBuildEnv::new(), PrivacyPolicy::allow_all());
        let found = find_song_cover(&client, &song(title));
        (found, client.transport().1.take())
    }

    /// Deezer's and iTunes' answers to every question.
    fn find(deezer: Value, itunes: Value) -> Result<Option<String>, TransportError> {
        look("Song (Slowed)", move |url| if is_deezer(url) { deezer.clone() } else { itunes.clone() }).0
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
    fn an_upload_takes_the_cover_of_the_song_it_was_made_of() {
        let hits = json!({ "data": [deezer("Intro", "Night", 60, "intro"), deezer("Song", "Hits", 240, "original")] });
        let (found, asked) = look("Song (Nightcore + Bass Boosted)", move |_| hits.clone());
        assert_eq!(found.unwrap().as_deref(), Some("https://deezer/cover/original/500.jpg"));
        assert_eq!(asked.len(), 1, "the first answer has it");
    }

    #[test]
    fn a_title_is_also_looked_for_without_its_brackets() {
        let (found, asked) = look("Song (Tabibito no Uta) OP1", |url| {
            let hits = if url.ends_with("q=Song+Band") { vec![deezer("Song", "Ost", 264, "ost")] } else { vec![] };
            json!({ "data": hits })
        });
        assert_eq!(found.unwrap().as_deref(), Some("https://deezer/cover/ost/500.jpg"));
        assert_eq!(asked.len(), 2);
        assert!(asked[0].ends_with("q=Song+%28Tabibito+no+Uta%29+OP1+Band"), "{}", asked[0]);
        assert_eq!(titles("Song (Tabibito no Uta) OP1"), ["Song (Tabibito no Uta) OP1", "Song", "Tabibito no Uta"]);
        assert_eq!(
            titles("NIGHT DANCER (Nightcore + Bass Boosted)"),
            ["NIGHT DANCER (Nightcore + Bass Boosted)", "NIGHT DANCER"]
        );
        assert_eq!(titles("Song"), ["Song"]);
    }

    #[test]
    fn itunes_is_asked_after_deezer_and_an_error_is_not_an_absence() {
        let other = || {
            json!({ "data": [{ "title": "Song", "duration": 200, "artist": { "name": "Someone" },
                                          "album": { "title": "Night", "cover_big": "https://deezer/cover/x/500.jpg" } }] })
        };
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
