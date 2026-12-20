//! The pictures of the library's artists. New in 3.1: Spotify's first, as artists dress their profiles
//! there, asked through art-getter, Nemora's proxy of the Spotify API; Deezer's when Spotify has none.
//! When art-getter answers that Spotify wants a rest (a 429), Spotify is not asked until it is over.
//!
//! Both services answer a name with artists and with songs. An artist counts when a song of theirs
//! there is one of the artist's songs in the library; the most such songs wins. When the name brings
//! none, the service is asked once more by the name and the title of one of the artist's songs, without
//! the words in brackets that a service's own title seldom has: Deezer finds "Charming the Serpent" by
//! Govinda, and nothing for "Charming the Serpent (Macroblank flip) Govinda" (2026-12-20). Only then
//! does the name alone do ("Utada Hikaru" is "Hikaru Utada"), and only when no one else has it. When
//! that second question is not answered, the service did not answer: it is asked again later.
//!
//! When Spotify has several of the name and none with a song of the library (the library's is a remix
//! that is nowhere else), the artist Deezer takes tells which: the one whose songs Deezer has too.
//! Spotify answers "HELLBLADE" with "HELLBLADE", "Hellblade" and more, and Deezer has one Hellblade,
//! with four of the first one's songs (2026-12-20).
//! Spotify answers "米津玄師" with "Kenshi Yonezu" first and an empty profile of that very name further
//! down, and "hiræth" with four artists of that name and songs called "Hiraeth" (2026-12-20).

use std::cmp::Reverse;
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use nemora_core::playlist_match::{Titles, same_name, title_without_version};
use serde_json::Value;

use super::artist_info::{DeezerArtistInfo, deezer_pictures};
use super::client::{HttpRequest, HttpTransport, NetClient, PrivacyEntry, TransportError, build_url_with_query};
use super::is_online::OnlineCheck;
use super::repository::OnlineArtistArtworks;

/// art-getter, and its search for an artist's pictures: Spotify's search for ten artists and ten
/// songs, with no market, cut down to what is read here, in Spotify's own shape.
const ART_GETTER: &str = "https://art-getter-reborncmr.vercel.app";
const ART_GETTER_SEARCH: &str = "/api/nemora/search";
/// A rest art-getter asks for without saying how long, and the longest one believed.
const SOME_REST: Duration = Duration::from_secs(60);
const LONGEST_REST: Duration = Duration::from_secs(24 * 60 * 60);

/// [`OnlineArtistArtworks::found_by`] of pictures from Spotify.
pub const SPOTIFY: &str = "spotify";
/// [`OnlineArtistArtworks::found_by`] of pictures from Deezer, once Spotify said it has none.
pub const DEEZER: &str = "deezer";

/// What looking for an artist's pictures came to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ArtistPictures {
    /// The pictures to keep, with [`OnlineArtistArtworks::found_by`] saying whose they are.
    Found(OnlineArtistArtworks),
    /// Neither service has the artist.
    Nothing,
    /// A service did not answer: the artist is asked of again later.
    Failed(String),
}

/// Until when Spotify is not asked, after art-getter answered that it wants a rest. One for every
/// search of the app, so that the background search and an artist's page both keep it.
#[derive(Debug, Default)]
pub struct SpotifyRest(Mutex<Option<Instant>>);

impl SpotifyRest {
    pub const fn new() -> Self {
        Self(Mutex::new(None))
    }

    fn is_resting(&self) -> bool {
        self.0.lock().unwrap_or_else(PoisonError::into_inner).is_some_and(|until| Instant::now() < until)
    }

    fn rest(&self, wait: Option<Duration>) {
        let wait = wait.unwrap_or(SOME_REST).clamp(Duration::from_secs(1), LONGEST_REST);
        *self.0.lock().unwrap_or_else(PoisonError::into_inner) = Some(Instant::now() + wait);
    }
}

/// An artist as a service has them.
struct Someone {
    id: String,
    name: String,
    popularity: u64,
    pictures: OnlineArtistArtworks,
}

/// A song a service found for the name, and the ids of its artists.
struct Song {
    title: String,
    by: Vec<String>,
}

/// Looks for the pictures of the artist `name`, whose songs in the library are `titles`. `known` are
/// the pictures kept for them before Spotify was asked: they stay when Spotify has none. While Spotify
/// `rest`s, it counts as not answering.
pub fn find_artist_pictures<T: HttpTransport, O: OnlineCheck, E>(
    client: &NetClient<T, O, E>,
    name: &str,
    titles: &[String],
    known: Option<&OnlineArtistArtworks>,
    rest: &SpotifyRest,
) -> ArtistPictures {
    let known_titles = Titles::new(titles.iter().map(String::as_str));
    let titles = (titles, &known_titles);
    let by = |pictures: &OnlineArtistArtworks, service: Option<&str>| {
        ArtistPictures::Found(OnlineArtistArtworks { found_by: service.map(str::to_owned), ..pictures.clone() })
    };
    let spotify = Service::Spotify.find(client, name, titles, rest);
    if let Ok(answer) = &spotify
        && let Some(someone) = answer.chosen()
    {
        return by(&someone.pictures, Some(SPOTIFY));
    }
    let has_namesakes = spotify.as_ref().is_ok_and(|answer| answer.namesakes(name) > 1);
    match (&spotify, known) {
        (Ok(_), Some(known)) if !has_namesakes => return by(known, Some(DEEZER)),
        (Err(error), Some(_)) => return ArtistPictures::Failed(error.to_string()),
        _ => {}
    }
    let deezer = Service::Deezer.find(client, name, titles, rest);
    if let (Ok(spotify), Ok(deezer)) = (&spotify, &deezer)
        && let Some(someone) = spotify.same_as(name, deezer)
    {
        return by(&someone.pictures, Some(SPOTIFY));
    }
    match (deezer, spotify, known) {
        // What was kept stays while Spotify has no one; Deezer was asked only to tell namesakes apart.
        (_, Ok(_), Some(known)) => by(known, Some(DEEZER)),
        (Ok(deezer), spotify, _) => match deezer.chosen() {
            // Spotify is asked again later when it did not answer.
            Some(someone) => by(&someone.pictures, spotify.is_ok().then_some(DEEZER)),
            None => match spotify {
                Ok(_) => ArtistPictures::Nothing,
                Err(error) => ArtistPictures::Failed(error.to_string()),
            },
        },
        (Err(error), _, _) => ArtistPictures::Failed(error.to_string()),
    }
}

/// What a service answered of an artist: the people and songs it named, and whom [`choose`] took.
struct Answer {
    people: Vec<Someone>,
    songs: Vec<Song>,
    chosen: Option<usize>,
}

impl Answer {
    fn chosen(&self) -> Option<&Someone> {
        self.chosen.map(|at| &self.people[at])
    }

    fn namesakes(&self, name: &str) -> usize {
        self.people.iter().filter(|someone| same_name(name, &someone.name)).count()
    }

    /// The titles of someone's songs in the answer.
    fn titles_of<'a>(&'a self, someone: &'a Someone) -> impl Iterator<Item = &'a str> {
        self.songs.iter().filter(|song| song.by.contains(&someone.id)).map(|song| song.title.as_str())
    }

    /// Of the people of the name here, the one with the most songs of the one `other` took, when no one
    /// else has as many.
    fn same_as(&self, name: &str, other: &Answer) -> Option<&Someone> {
        let theirs = Titles::new(other.titles_of(other.chosen()?));
        let mut shared: Vec<(usize, &Someone)> = self
            .people
            .iter()
            .filter(|someone| same_name(name, &someone.name))
            .map(|someone| {
                let mut titles: Vec<&str> = self.titles_of(someone).filter(|title| theirs.has(title)).collect();
                titles.sort_unstable();
                titles.dedup();
                (titles.len(), someone)
            })
            .filter(|(shared, _)| *shared > 0)
            .collect();
        shared.sort_by_key(|(shared, _)| Reverse(*shared));
        match shared.as_slice() {
            [(most, someone), rest @ ..] if rest.first().is_none_or(|(next, _)| next < most) => Some(*someone),
            _ => None,
        }
    }
}

#[derive(Clone, Copy)]
enum Service {
    Spotify,
    Deezer,
}

impl Service {
    fn request(self, name: &str) -> HttpRequest {
        let name = name.trim();
        let url = match self {
            Self::Spotify => build_url_with_query(ART_GETTER, Some(ART_GETTER_SEARCH), &[("q", name)]),
            // The name as words: Deezer's `artist:` finds far less (2026-12-19).
            Self::Deezer => build_url_with_query("https://api.deezer.com", Some("/search"), &[("q", name)]),
        };
        HttpRequest::get(url, PrivacyEntry::ArtistPictures)
    }

    /// The artist: asked by the name, and when that brings no song of theirs, once more by the name
    /// with the title of their song the library has most of.
    fn find<T: HttpTransport, O: OnlineCheck, E>(
        self,
        client: &NetClient<T, O, E>,
        name: &str,
        (titles, known): (&[String], &Titles),
        rest: &SpotifyRest,
    ) -> Result<Answer, TransportError> {
        let (mut people, mut songs) = self.ask(client, name, rest)?;
        let mut chosen = choose(name, known, &people, &songs);
        if chosen.as_ref().is_none_or(|choice| choice.songs == 0)
            && let Some(title) = titles.first()
        {
            let (more_people, more_songs) = self.ask(client, &format!("{} {name}", plain(title)), rest)?;
            for someone in more_people {
                if !people.iter().any(|known| known.id == someone.id) {
                    people.push(someone);
                }
            }
            songs.extend(more_songs);
            chosen = choose(name, known, &people, &songs);
        }
        // Of several artists of the name, the one whose song the library has, or none.
        let chosen = chosen.filter(|choice| choice.songs > 0 || choice.namesakes == 1);
        if let Some(choice) = &chosen {
            log::debug!(
                "the pictures of {name}: {}'s, {} songs of theirs, {} of the same name",
                people[choice.at].name,
                choice.songs,
                choice.namesakes
            );
        }
        Ok(Answer { people, songs, chosen: chosen.map(|choice| choice.at) })
    }

    fn ask<T: HttpTransport, O: OnlineCheck, E>(
        self,
        client: &NetClient<T, O, E>,
        words: &str,
        rest: &SpotifyRest,
    ) -> Result<(Vec<Someone>, Vec<Song>), TransportError> {
        let is_spotify = matches!(self, Self::Spotify);
        if is_spotify && rest.is_resting() {
            return Err(TransportError::Http("Spotify rests, as art-getter asked".to_owned()));
        }
        let response = client.send(&self.request(words))?;
        let answer: Value = serde_json::from_str(&response.body).unwrap_or_default();
        // art-getter passes on Spotify's 429 with the seconds to wait.
        if is_spotify && response.status == 429 {
            rest.rest(answer["retryAfter"].as_u64().map(Duration::from_secs));
        }
        let read = match self {
            Self::Spotify => spotify,
            Self::Deezer => deezer,
        };
        // Deezer says that it was asked too often with a 200 and no list; art-getter with its status.
        read(&answer)
            .filter(|_| response.is_ok())
            .ok_or_else(|| TransportError::Http(format!("status {} and no list of artists", response.status)))
    }
}

/// A title as a service is asked for it: without its versions and credits, and without the words in
/// brackets after it; as it is when that leaves nothing.
fn plain(title: &str) -> String {
    let plain = title_without_version(title);
    let before = plain.split(['(', '[', '{', '（', '【']).next().unwrap_or_default().trim();
    if before.chars().count() > 1 { before.to_owned() } else { plain.trim().to_owned() }
}

fn spotify(answer: &Value) -> Option<(Vec<Someone>, Vec<Song>)> {
    let people = answer["artists"]["items"].as_array()?.iter().filter_map(|artist| {
        let id = artist["id"].as_str()?.to_owned();
        let pictures = spotify_pictures(artist["images"].as_array()?)?;
        Some(Someone {
            name: artist["name"].as_str()?.to_owned(),
            popularity: artist["popularity"].as_u64().unwrap_or_default(),
            pictures: OnlineArtistArtworks { spotify_id: Some(id.clone()), ..pictures },
            id,
        })
    });
    let songs = answer["tracks"]["items"].as_array()?.iter().filter_map(|track| {
        let by = track["artists"].as_array()?.iter().filter_map(|artist| artist["id"].as_str().map(str::to_owned));
        Some(Song { title: track["name"].as_str()?.to_owned(), by: by.collect() })
    });
    Some((people.collect(), songs.collect()))
}

/// Spotify's sizes of a picture (640, 320 and 160 pixels mostly) as the three Nemora shows.
fn spotify_pictures(images: &[Value]) -> Option<OnlineArtistArtworks> {
    let mut sizes: Vec<(u64, &str)> = images
        .iter()
        .filter_map(|image| {
            let url = image["url"].as_str().filter(|url| url.starts_with("https://"))?;
            Some((image["width"].as_u64().unwrap_or_default(), url))
        })
        .collect();
    sizes.sort_by_key(|(width, _)| *width);
    let largest = sizes.last()?.1;
    let at_least = |width: u64| sizes.iter().find(|(size, _)| *size >= width).map_or(largest, |(_, url)| *url);
    Some(OnlineArtistArtworks {
        picture_small: at_least(100).to_owned(),
        picture_medium: at_least(250).to_owned(),
        picture_xl: Some(largest.to_owned()),
        found_by: None,
        spotify_id: None,
        spotify_asked_at: None,
    })
}

/// Deezer's songs carry their artist and the artist's pictures.
fn deezer(answer: &Value) -> Option<(Vec<Someone>, Vec<Song>)> {
    let mut people: Vec<Someone> = Vec::new();
    let mut songs = Vec::new();
    for track in answer["data"].as_array()? {
        let artist = &track["artist"];
        let (Some(id), Some(title)) = (artist["id"].as_u64(), track["title"].as_str()) else { continue };
        let id = id.to_string();
        songs.push(Song { title: title.to_owned(), by: vec![id.clone()] });
        if people.iter().any(|someone| someone.id == id) {
            continue;
        }
        let Ok(info) = serde_json::from_value::<DeezerArtistInfo>(artist.clone()) else { continue };
        if let Some(pictures) = deezer_pictures(&info) {
            people.push(Someone { id, name: info.name, popularity: 0, pictures });
        }
    }
    Some((people, songs))
}

/// Who [`choose`] took.
struct Choice {
    /// Their place among the people.
    at: usize,
    /// Their songs that the library has.
    songs: usize,
    /// The people of the artist's name.
    namesakes: usize,
}

/// The artist with the most of `titles` among their songs, or of the same name, as said above.
fn choose(name: &str, titles: &Titles, people: &[Someone], songs: &[Song]) -> Option<Choice> {
    let named: Vec<bool> = people.iter().map(|someone| same_name(name, &someone.name)).collect();
    let namesakes = named.iter().filter(|is_named| **is_named).count();
    people
        .iter()
        .enumerate()
        .filter_map(|(at, someone)| {
            let mut theirs: Vec<&str> = songs
                .iter()
                .filter(|song| song.by.contains(&someone.id) && titles.has(&song.title))
                .map(|song| song.title.as_str())
                .collect();
            theirs.sort_unstable();
            theirs.dedup();
            let rank = (theirs.len(), named[at], someone.popularity, Reverse(at));
            (!theirs.is_empty() || named[at]).then_some((rank, Choice { at, songs: theirs.len(), namesakes }))
        })
        .max_by(|(a, _), (b, _)| a.cmp(b))
        .map(|(_, choice)| choice)
}

#[cfg(test)]
mod tests {
    use std::cell::{Cell, RefCell};

    use serde_json::json;

    use super::*;
    use crate::net::{FixedOnlineCheck, HttpResponse, MapBuildEnv, PrivacyPolicy};

    /// What Spotify (`None` for art-getter's failure, a `retryAfter` for its 429) and Deezer answer,
    /// and the addresses asked.
    /// The last: how many questions Spotify answers before it fails.
    struct Services(Option<Value>, Value, RefCell<Vec<String>>, Cell<usize>);

    impl HttpTransport for Services {
        fn send(&self, request: &HttpRequest) -> Result<HttpResponse, TransportError> {
            assert_eq!(request.privacy, PrivacyEntry::ArtistPictures);
            self.2.borrow_mut().push(request.url.clone());
            let is_spotify = request.url.starts_with(ART_GETTER);
            let answers = self.3.get();
            if is_spotify {
                self.3.set(answers.saturating_sub(1));
            }
            let (status, body) = match (is_spotify, self.0.as_ref().filter(|_| answers > 0)) {
                (true, Some(spotify)) if spotify.get("retryAfter").is_some() => (429, spotify.to_string()),
                (true, Some(spotify)) => (200, spotify.to_string()),
                (true, None) => (502, json!({ "error": "spotify_failed" }).to_string()),
                (false, _) => (200, self.1.to_string()),
            };
            Ok(HttpResponse { status, status_text: String::new(), body })
        }
    }

    fn images(id: &str) -> Value {
        json!([640, 320, 160].map(|width| json!({ "url": format!("https://i.scdn/{id}/{width}"), "width": width })))
    }

    fn spotify_artist(id: &str, name: &str, popularity: u64, has_images: bool) -> Value {
        let images = if has_images { images(id) } else { json!([]) };
        json!({ "id": id, "name": name, "popularity": popularity, "images": images })
    }

    fn spotify_answer(artists: Vec<Value>, songs: &[(&str, &[&str])]) -> Value {
        let songs: Vec<Value> = songs
            .iter()
            .map(|(title, by)| json!({ "name": title, "artists": by.iter().map(|id| json!({ "id": id })).collect::<Vec<_>>() }))
            .collect();
        json!({ "artists": { "items": artists }, "tracks": { "items": songs } })
    }

    fn deezer_song(title: &str, id: u64, name: &str, picture: &str) -> Value {
        let at = |size: &str| format!("https://dzcdn/images/artist/{picture}/{size}.jpg");
        json!({ "title": title, "artist": { "id": id, "name": name, "picture_small": at("56"),
                "picture_medium": at("250"), "picture_big": at("500"), "picture_xl": at("1000") } })
    }

    fn look(
        name: &str,
        titles: &[&str],
        known: Option<&OnlineArtistArtworks>,
        spotify: Option<Value>,
        deezer: Value,
    ) -> (ArtistPictures, Vec<String>) {
        look_resting(name, titles, known, (spotify, deezer), &SpotifyRest::new())
    }

    fn look_resting(
        name: &str,
        titles: &[&str],
        known: Option<&OnlineArtistArtworks>,
        (spotify, deezer): (Option<Value>, Value),
        rest: &SpotifyRest,
    ) -> (ArtistPictures, Vec<String>) {
        look_answering(name, titles, known, (spotify, deezer), rest, usize::MAX)
    }

    fn look_answering(
        name: &str,
        titles: &[&str],
        known: Option<&OnlineArtistArtworks>,
        (spotify, deezer): (Option<Value>, Value),
        rest: &SpotifyRest,
        spotify_answers: usize,
    ) -> (ArtistPictures, Vec<String>) {
        let services = Services(spotify, deezer, RefCell::new(Vec::new()), Cell::new(spotify_answers));
        let client =
            NetClient::with_parts(services, FixedOnlineCheck(true), MapBuildEnv::new(), PrivacyPolicy::allow_all());
        let titles: Vec<String> = titles.iter().map(|title| (*title).to_owned()).collect();
        let found = find_artist_pictures(&client, name, &titles, known, rest);
        (found, client.transport().2.take())
    }

    fn medium(found: &ArtistPictures) -> Option<(&str, Option<&str>)> {
        match found {
            ArtistPictures::Found(pictures) => Some((&pictures.picture_medium, pictures.found_by.as_deref())),
            _ => None,
        }
    }

    #[test]
    fn spotify_knows_the_artist_by_a_song_of_theirs_under_another_name() {
        let answer = spotify_answer(
            vec![
                spotify_artist("kenshi", "Kenshi Yonezu", 78, true),
                spotify_artist("ado", "Ado", 80, true),
                spotify_artist("empty", "米津玄師", 0, false),
            ],
            &[("IRIS OUT", &["kenshi"]), ("Lemon", &["kenshi"]), ("唱", &["ado"])],
        );
        let (found, asked) = look("米津玄師", &["Lemon (Slowed)", "Flamingo"], None, Some(answer), json!({}));
        let ArtistPictures::Found(pictures) = found else { panic!("{found:?}") };
        assert_eq!(
            pictures,
            OnlineArtistArtworks {
                picture_small: "https://i.scdn/kenshi/160".into(),
                picture_medium: "https://i.scdn/kenshi/320".into(),
                picture_xl: Some("https://i.scdn/kenshi/640".into()),
                found_by: Some(SPOTIFY.into()),
                spotify_id: Some("kenshi".into()),
                spotify_asked_at: None,
            }
        );
        // One question, of Spotify, through art-getter's search.
        let search = "https://art-getter-reborncmr.vercel.app/api/nemora/search?q=%E7%B1%B3%E6%B4%A5%E7%8E%84%E5%B8%AB";
        assert_eq!(asked, [search]);
    }

    #[test]
    fn the_same_name_is_enough_and_a_song_counts_for_more() {
        let artists =
            || vec![spotify_artist("other", "Genesis Owusu", 56, true), spotify_artist("band", "Genesis", 72, true)];
        let answer = spotify_answer(artists(), &[("Genesis", &["grimes"])]);
        let (found, asked) = look("Genesis", &["Land of Confusion"], None, Some(answer), json!({}));
        assert_eq!(medium(&found), Some(("https://i.scdn/band/320", Some(SPOTIFY))));
        // The name brought no song of theirs: asked once more with one.
        assert_eq!(asked.len(), 2);
        assert!(asked[1].ends_with("?q=Land+of+Confusion+Genesis"), "{}", asked[1]);
        // Their song in the library outweighs the name.
        let answer = spotify_answer(artists(), &[("Gold", &["other"])]);
        let (found, asked) = look("Genesis", &["Gold"], None, Some(answer), json!({}));
        assert_eq!(medium(&found), Some(("https://i.scdn/other/320", Some(SPOTIFY))));
        assert_eq!(asked.len(), 1);
    }

    #[test]
    fn a_title_is_asked_for_without_the_words_in_brackets_after_it() {
        let namesakes = vec![spotify_artist("band", "Govinda", 40, true), spotify_artist("solo", "Govinda", 30, true)];
        let answer = spotify_answer(namesakes, &[("Charming the Serpent", &["solo"])]);
        let deezer = json!({});
        let titles = ["Charming the Serpent (Macroblank flip)"];
        let (found, asked) = look("Govinda", &titles, None, Some(answer), deezer);
        assert_eq!(medium(&found), Some(("https://i.scdn/solo/320", Some(SPOTIFY))));
        assert_eq!(asked.len(), 1, "the name brought their song: {asked:?}");
        let namesakes = vec![spotify_artist("band", "Govinda", 40, true), spotify_artist("solo", "Govinda", 30, true)];
        let (_, asked) = look("Govinda", &titles, None, Some(spotify_answer(namesakes, &[])), json!({}));
        assert!(asked[1].ends_with("?q=Charming+the+Serpent+Govinda"), "{}", asked[1]);
        assert_eq!(plain("Lemon (Slowed) [feat. A]"), "Lemon");
        assert_eq!(plain("無職転生 (Jobless Reincarnation)"), "無職転生");
        assert_eq!(plain("(Intro)"), "(Intro)");
    }

    #[test]
    fn a_second_question_left_unanswered_is_no_answer() {
        let namesakes = || vec![spotify_artist("one", "Kornel", 3, true), spotify_artist("two", "KORNEL", 0, true)];
        let deezer = json!({ "data": [deezer_song("rebound", 7, "KÓRNEL", "kornel")] });
        let spotify = || Some(spotify_answer(namesakes(), &[]));
        // Spotify answered the name and not the name with a song: Deezer's pictures for now, and
        // Spotify is asked again later, as when it does not answer at all.
        let (found, asked) =
            look_answering("KÓRNEL", &["rebound"], None, (spotify(), deezer.clone()), &SpotifyRest::new(), 1);
        assert_eq!(medium(&found), Some(("https://dzcdn/images/artist/kornel/250.jpg", None)));
        assert_eq!(asked.len(), 3, "{asked:?}");
        let known = OnlineArtistArtworks {
            picture_small: "s".into(),
            picture_medium: "m".into(),
            picture_xl: None,
            found_by: Some(DEEZER.into()),
            spotify_id: None,
            spotify_asked_at: Some(1),
        };
        let (found, _) =
            look_answering("KÓRNEL", &["rebound"], Some(&known), (spotify(), deezer), &SpotifyRest::new(), 1);
        assert!(matches!(found, ArtistPictures::Failed(_)), "{found:?}");
    }

    #[test]
    fn of_several_on_spotify_the_one_with_the_songs_of_deezers_artist_is_taken() {
        let namesakes = || {
            vec![
                spotify_artist("one", "ASHBLADE", 40, true),
                spotify_artist("two", "Ashblade", 10, true),
                spotify_artist("band", "Ash Band", 5, true),
            ]
        };
        let songs: &[(&str, &[&str])] =
            &[("Ember", &["one"]), ("Kiln - Slowed", &["one"]), ("Glass", &["orig"]), ("Ashblade", &["band"])];
        let spotify = || Some(spotify_answer(namesakes(), songs));
        let deezer = json!({ "data": [
            deezer_song("Ember (Slowed)", 7, "Ashblade", "ash"),
            deezer_song("Kiln", 7, "Ashblade", "ash"),
            deezer_song("Other", 8, "Someone", "someone"),
        ] });
        // The library's song is a remix nowhere else: Spotify's namesakes have none of it.
        let titles = ["Glass (Ashblade Remix)"];
        let (found, asked) = look("Ashblade", &titles, None, spotify(), deezer.clone());
        let ArtistPictures::Found(pictures) = found else { panic!("{found:?}") };
        assert_eq!((pictures.found_by.as_deref(), pictures.spotify_id.as_deref()), (Some(SPOTIFY), Some("one")));
        assert_eq!(asked.len(), 4, "Spotify twice, Deezer twice: {asked:?}");
        // So too for pictures Deezer found before.
        let known = OnlineArtistArtworks {
            picture_small: "s".into(),
            picture_medium: "m".into(),
            picture_xl: None,
            found_by: Some(DEEZER.into()),
            spotify_id: None,
            spotify_asked_at: Some(1),
        };
        let (found, _) = look("Ashblade", &titles, Some(&known), spotify(), deezer);
        assert_eq!(medium(&found), Some(("https://i.scdn/one/320", Some(SPOTIFY))));
        // When two of the name have as many of those songs, neither is taken.
        let even = json!({ "data": [deezer_song("Ember", 7, "Ashblade", "ash")] });
        let songs: &[(&str, &[&str])] = &[("Ember", &["one"]), ("Ember", &["two"])];
        let (found, _) = look("Ashblade", &titles, Some(&known), Some(spotify_answer(namesakes(), songs)), even);
        assert_eq!(medium(&found), Some(("m", Some(DEEZER))));
    }

    #[test]
    fn of_several_artists_of_the_name_none_is_taken_without_a_song() {
        let namesakes = vec![spotify_artist("one", "Kornel", 3, true), spotify_artist("two", "KORNEL", 0, true)];
        let deezer = json!({ "data": [deezer_song("rebound", 7, "KÓRNEL", "kornel")] });
        let (found, asked) = look("KÓRNEL", &["rebound"], None, Some(spotify_answer(namesakes, &[])), deezer);
        assert_eq!(medium(&found), Some(("https://dzcdn/images/artist/kornel/250.jpg", Some(DEEZER))));
        assert_eq!(asked.len(), 3, "Spotify twice, Deezer once: {asked:?}");
    }

    #[test]
    fn deezer_is_asked_when_spotify_has_no_one_and_checked_the_same_way() {
        let nobody = spotify_answer(vec![spotify_artist("z", "Z3ak", 41, true)], &[]);
        let deezer = json!({ "data": [
            deezer_song("Genesis", 6404, "Justice", "justice"),
            deezer_song("Invisible Touch (2007 Remaster)", 3037, "Genesis", "band"),
            deezer_song("Land of Confusion", 99, "Cover Band", ""),
        ] });
        let (found, asked) = look("Genesis", &["Invisible Touch"], None, Some(nobody.clone()), deezer);
        assert_eq!(medium(&found), Some(("https://dzcdn/images/artist/band/250.jpg", Some(DEEZER))));
        assert_eq!(asked.len(), 3);
        assert_eq!(asked[2], "https://api.deezer.com/search?q=Genesis");
        // Nobody of the name, nor with a song of the library.
        let deezer = json!({ "data": [deezer_song("Genesis", 6404, "Justice", "justice")] });
        assert_eq!(look("Genesis", &["Invisible Touch"], None, Some(nobody), deezer).0, ArtistPictures::Nothing);
    }

    #[test]
    fn a_service_that_does_not_answer_is_asked_again_later() {
        let deezer = json!({ "data": [deezer_song("Song", 1, "Band", "band")] });
        // Spotify failed: Deezer's pictures, and Spotify is asked again later.
        let (found, _) = look("Band", &[], None, None, deezer.clone());
        assert_eq!(medium(&found), Some(("https://dzcdn/images/artist/band/250.jpg", None)));
        let quota = json!({ "error": { "code": 4, "message": "Quota limit exceeded" } });
        assert!(matches!(look("Band", &[], None, None, quota.clone()).0, ArtistPictures::Failed(_)));
        let nobody = spotify_answer(Vec::new(), &[]);
        assert!(matches!(look("Band", &[], None, Some(nobody.clone()), quota).0, ArtistPictures::Failed(_)));

        // Pictures kept before: Spotify's replace them, else they stay, and Deezer is not asked.
        let known = OnlineArtistArtworks {
            picture_small: "s".into(),
            picture_medium: "m".into(),
            picture_xl: None,
            found_by: None,
            spotify_id: None,
            spotify_asked_at: None,
        };
        let (found, asked) = look("Band", &[], Some(&known), Some(nobody), deezer.clone());
        assert_eq!(medium(&found), Some(("m", Some(DEEZER))));
        assert_eq!(asked.len(), 1);
        let (found, asked) = look("Band", &[], Some(&known), None, deezer.clone());
        assert!(matches!(found, ArtistPictures::Failed(_)));
        assert_eq!(asked.len(), 1);
        let answer = spotify_answer(vec![spotify_artist("band", "Band", 10, true)], &[]);
        let (found, _) = look("Band", &[], Some(&known), Some(answer), deezer);
        assert_eq!(medium(&found), Some(("https://i.scdn/band/320", Some(SPOTIFY))));
    }

    #[test]
    fn spotify_is_not_asked_while_art_getter_asks_for_a_rest() {
        let deezer = json!({ "data": [deezer_song("Song", 1, "Band", "band")] });
        let busy = || Some(json!({ "error": "rate_limited", "retryAfter": 600 }));
        let rest = SpotifyRest::new();
        // Asked for a rest: Deezer's pictures for now, and Spotify asked again later.
        let (found, asked) = look_resting("Band", &["Song"], None, (busy(), deezer.clone()), &rest);
        assert_eq!(medium(&found), Some(("https://dzcdn/images/artist/band/250.jpg", None)));
        assert_eq!(asked.len(), 2, "Spotify once, Deezer once: {asked:?}");
        // While it rests, Spotify is not asked at all.
        let (found, asked) = look_resting("Other", &["Song"], None, (busy(), deezer.clone()), &rest);
        assert_eq!(medium(&found), Some(("https://dzcdn/images/artist/band/250.jpg", None)));
        assert!(asked.iter().all(|url| url.starts_with("https://api.deezer.com")), "{asked:?}");
        let known = OnlineArtistArtworks {
            picture_small: "s".into(),
            picture_medium: "m".into(),
            picture_xl: None,
            found_by: None,
            spotify_id: None,
            spotify_asked_at: None,
        };
        let (found, asked) = look_resting("Band", &[], Some(&known), (busy(), deezer.clone()), &rest);
        assert!(matches!(found, ArtistPictures::Failed(_)));
        assert!(asked.is_empty(), "{asked:?}");
        // A rest is the app's: another one asks.
        assert_eq!(look("Band", &[], Some(&known), busy(), deezer).1.len(), 1);
    }
}
