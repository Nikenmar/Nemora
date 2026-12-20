//! What the internet tells of an artist and of an album (`getArtistInfoFromNet.ts`,
//! `getAlbumInfoFromLastFM.ts`), asked when their page opens.
//!
//! An album's is Last.fm's, kept only while its page is open. An artist's is their page on Spotify,
//! read in Edge without a window since 3.1.0, as Last.fm's needs a paid key: it is kept in the
//! profile, with its header picture, so that their page shows it at once and without the internet,
//! and read again a week later ([`FRESH_FOR_MS`](nemora_app::net::spotify_page::FRESH_FOR_MS)).

use std::collections::HashSet;
use std::path::Path;
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use nemora_app::net::spotify_page::{self, SpotifyArtistPage};
use nemora_app::net::{
    LastFmTag, MAIN_VITE_LAST_FM_API_KEY, NamedArtistRef, NetClient, PrivacyEntry, RemoteAlbum, SavableAlbum,
    build_album_info_request, read_album_info_response,
};
use nemora_core::search::fold;
use nemora_shell::native::Native;
use nemora_shell::{Host, commands};
use serde_json::Value;

use crate::artist_pictures;
use crate::online::Online;
#[cfg(windows)]
use crate::system::edge;

/// An artist whose page could not be read is not tried again for this long.
const AFTER_FAILING: Duration = Duration::from_secs(60 * 60);
/// How long a page has to load, and its About dialog to open.
const PAGE_TIME: Duration = Duration::from_secs(15);
const ABOUT_TIME: Duration = Duration::from_secs(3);
/// Once the page is there, how long its later parts (the header, the similar artists) are waited for.
const LATER_PARTS: Duration = Duration::from_millis(2500);
/// Once the dialog is open, how long its links are waited for.
const LATER_LINKS: Duration = Duration::from_millis(1500);
const POLL: Duration = Duration::from_millis(100);

/// The artists whose page failed lately, and when.
static FAILED: Mutex<Vec<(String, Instant)>> = Mutex::new(Vec::new());

/// A text with what it is filed under.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct About {
    pub text: String,
    /// The page with the whole of it.
    pub more: Option<String>,
    pub tags: Vec<LastFmTag>,
}

impl About {
    fn new(summary: Option<&str>, tags: Vec<LastFmTag>) -> Option<Self> {
        let (text, more) = without_link(summary.unwrap_or_default());
        (!text.is_empty() || !tags.is_empty()).then_some(Self { text, more, tags })
    }
}

/// Something with a page of its own elsewhere: on Last.fm, or an artist's on Spotify.
#[derive(Debug, Clone, PartialEq)]
pub struct Entry {
    pub name: String,
    pub url: String,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct AlbumInfo {
    pub about: Option<About>,
    pub tracks: Vec<Track>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Track {
    pub number: u32,
    pub title: String,
    pub artist: Option<String>,
    pub url: String,
}

/// Last.fm ends a summary with a link to the rest: the text without it, and where it leads.
fn without_link(summary: &str) -> (String, Option<String>) {
    let Some((before, link)) = summary.split_once("<a ") else { return (summary.trim().to_owned(), None) };
    let address = link.split_once("href=\"").and_then(|(_, rest)| rest.split_once('"')).map(|(url, _)| url.to_owned());
    let after = link.rsplit_once("</a>").map_or("", |(_, after)| after).trim_start_matches(['.', ' ']);
    (format!("{} {after}", before.trim()).trim().to_owned(), address.filter(|url| !url.is_empty()))
}

/// Looks for the artist's pictures when Spotify has not been asked yet: the artist whose page opens
/// goes before the others ([`artist_pictures`]). Then, when `reads_spotify` and what is kept of their
/// page on Spotify is a week old, or there is none, reads it again. Whether it was: the profile keeps
/// it ([`commands::spotify_artist_page`]).
pub fn artist(host: &Native, name: &str, reads_spotify: bool) -> Result<bool, String> {
    let net = NetClient::new();
    match artist_pictures::look_for(host, &net, name, reads_spotify) {
        Ok(true) => artist_pictures::tell(host),
        Ok(false) => {}
        Err(error) => log::info!("the pictures of an artist: {error}"),
    }
    if !reads_spotify {
        return Ok(false);
    }
    let kept = commands::spotify_artist_page(&host.app().read(), name).map_err(|error| error.to_string())?;
    let now = nemora_core::time::now_ms();
    if kept.as_ref().is_some_and(|kept| kept.is_fresh(now)) || has_failed(name) {
        return Ok(false);
    }
    let known = commands::online_artists(&host.app().read()).map_err(|error| error.to_string())?.remove(name);
    let id = known.and_then(|pictures| pictures.spotify_id).or_else(|| kept.map(|kept| kept.id));
    let Some(id) = id else { return Ok(false) };
    net.check_gate(PrivacyEntry::Pages).map_err(|error| error.to_string())?;
    let profile = &host.app().profile;
    match read_page(profile, &id) {
        Ok(page) => {
            if let Some(header) = &page.header
                && let Err(error) = Online::new(profile, header).under(PrivacyEntry::Pages).fetched()
            {
                log::info!("the header of an artist's page: {error}");
            }
            commands::keep_spotify_artist_page(host.app(), name, &page).map_err(|error| error.to_string())?;
            Ok(true)
        }
        Err(error) => {
            log::info!("the page of an artist on Spotify: {error}");
            FAILED.lock().unwrap_or_else(PoisonError::into_inner).push((name.to_owned(), Instant::now()));
            Ok(false)
        }
    }
}

/// Whether the artist's page failed lately.
fn has_failed(name: &str) -> bool {
    let mut failed = FAILED.lock().unwrap_or_else(PoisonError::into_inner);
    failed.retain(|(_, at)| at.elapsed() < AFTER_FAILING);
    failed.iter().any(|(who, _)| who == name)
}

/// Reads the artist's page on Spotify in Edge: the page once its About card is there and its later
/// parts have come or had their time, then the About dialog the card opens.
#[cfg(windows)]
fn read_page(profile: &Path, id: &str) -> Result<SpotifyArtistPage, String> {
    let read = spotify_page::read_script(id).ok_or("not an id of Spotify")?;
    let (open, about) = (spotify_page::open_about_script(id), spotify_page::about_script(id));
    let (open, about) = open.zip(about).ok_or("not an id of Spotify")?;
    edge::with(profile, |edge| {
        edge.go(&spotify_page::page_url(id))?;
        let asked = Instant::now();
        let (mut page, mut came) = (None::<Value>, None::<Instant>);
        while asked.elapsed() < PAGE_TIME {
            std::thread::sleep(POLL);
            let Some(found) = parsed(&edge.evaluate(&read)?)? else { continue };
            let came = *came.get_or_insert_with(Instant::now);
            let is_whole = found["hasCard"] == true
                && found["header"].is_string()
                && found["similar"].as_array().is_some_and(|similar| !similar.is_empty());
            page = Some(found);
            if is_whole || came.elapsed() > LATER_PARTS {
                break;
            }
        }
        let page = page.ok_or("the page did not load")?;
        let mut dialog = None;
        if edge.evaluate(&open)? == true {
            let opened = Instant::now();
            while opened.elapsed() < ABOUT_TIME {
                std::thread::sleep(POLL);
                let Some(found) = parsed(&edge.evaluate(&about)?)? else { continue };
                let has_links = found["links"].as_array().is_some_and(|links| !links.is_empty());
                dialog = Some(found);
                if has_links || opened.elapsed() > LATER_LINKS {
                    break;
                }
            }
        }
        Ok(SpotifyArtistPage::read(id, &page, dialog.as_ref(), nemora_core::time::now_ms()))
    })
}

#[cfg(not(windows))]
fn read_page(_: &Path, _: &str) -> Result<SpotifyArtistPage, String> {
    Err("Spotify's pages are read in Edge, on Windows".to_owned())
}

/// The JSON a script gave as its text, or none while it gave null.
#[cfg(windows)]
fn parsed(given: &Value) -> Result<Option<Value>, String> {
    given.as_str().map(|text| serde_json::from_str(text).map_err(|error| error.to_string())).transpose()
}

/// Asks of an album.
pub fn album(title: &str, artists: &[String]) -> Result<AlbumInfo, String> {
    let net = NetClient::new();
    let key = net.env(MAIN_VITE_LAST_FM_API_KEY).ok_or("no key of Last.fm in this build")?;
    let artists = artists.iter().map(|name| NamedArtistRef { artist_id: name.clone(), name: name.clone() }).collect();
    let album = SavableAlbum {
        album_id: String::new(),
        title: title.to_owned(),
        artists: Some(artists),
        songs: Vec::new(),
        year: None,
        artwork_name: None,
    };
    let request = build_album_info_request(key, &album).map_err(|error| error.to_string())?;
    let answer = net.send(&request).map_err(|error| error.to_string())?;
    let found = read_album_info_response(&answer).map_err(|error| error.to_string())?;
    Ok(found.map(album_info).unwrap_or_default())
}

fn album_info(found: RemoteAlbum) -> AlbumInfo {
    let mut tracks: Vec<Track> = found
        .tracks
        .unwrap_or_default()
        .into_iter()
        .map(|track| Track { number: track.rank as u32, title: track.title, artist: track.artist, url: track.url })
        .collect();
    tracks.sort_by_key(|track| track.number);
    let tags = found.tags.into_iter().flatten().collect();
    AlbumInfo { about: About::new(found.wiki.as_deref(), tags), tracks }
}

/// The tracks with no song of their title. 3.0.5 compared the titles letter for letter.
pub fn missing<'a>(tracks: &'a [Track], titles: impl Iterator<Item = &'a str>) -> Vec<&'a Track> {
    let have: HashSet<String> = titles.map(fold::normalize).collect();
    tracks.iter().filter(|track| !have.contains(&fold::normalize(&track.title))).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_summary_gives_its_link_away() {
        let (text, more) = without_link("They sing. <a href=\"https://last.example/ash\">Read more on Last.fm</a>");
        assert_eq!((text.as_str(), more.as_deref()), ("They sing.", Some("https://last.example/ash")));
        let (text, _) = without_link("They sing. <a href=\"x\">Read more</a>. Free to use.");
        assert_eq!(text, "They sing. Free to use.");
        assert_eq!(without_link("They sing."), ("They sing.".to_owned(), None));
        // Only the link is left of an artist nobody has written of.
        assert_eq!(About::new(Some(" <a href=\"x\">Read more</a>"), Vec::new()), None);
    }

    #[test]
    fn a_song_of_the_library_is_not_missing_for_its_case() {
        let track = |title: &str| Track { number: 1, title: title.into(), artist: None, url: String::new() };
        let tracks = [track("First Light"), track("Second")];
        let names: Vec<&str> = missing(&tracks, ["first light"].into_iter()).iter().map(|t| &*t.title).collect();
        assert_eq!(names, ["Second"]);
    }

    #[test]
    fn a_failed_page_is_left_alone_for_a_while() {
        assert!(!has_failed("Nobody Ever"));
        FAILED.lock().unwrap().push(("Nobody Ever".to_owned(), Instant::now()));
        assert!(has_failed("Nobody Ever"));
        // A computer started less than an hour ago has no such moment.
        if let Some(long_ago) = Instant::now().checked_sub(AFTER_FAILING) {
            FAILED.lock().unwrap().push(("Long Ago".to_owned(), long_ago));
            assert!(!has_failed("Long Ago"));
        }
    }
}
