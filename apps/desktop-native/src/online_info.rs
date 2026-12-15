//! What the internet tells of an artist and of an album (`getArtistInfoFromNet.ts`,
//! `getAlbumInfoFromLastFM.ts`). It is asked when their page opens and kept only while it is open;
//! the artist's pictures stay in the profile.

use std::collections::HashSet;

use nemora_app::net::{
    LastFmTag, MAIN_VITE_LAST_FM_API_KEY, NamedArtistRef, NetClient, RemoteAlbum, SavableAlbum,
    build_album_info_request, build_deezer_artist_search_request, get_artist_info_from_last_fm,
    parse_deezer_artist_search_response, read_album_info_response, select_artist_artworks,
};
use nemora_core::search::fold;
use nemora_shell::native::Native;
use nemora_shell::{Host, commands};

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

/// Something with a page of its own on Last.fm.
#[derive(Debug, Clone, PartialEq)]
pub struct Entry {
    pub name: String,
    pub url: String,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct ArtistInfo {
    pub about: Option<About>,
    pub similar: Vec<Entry>,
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

/// Asks of an artist, and keeps their pictures when there are none yet.
pub fn artist(host: &Native, name: &str) -> Result<ArtistInfo, String> {
    let net = NetClient::new();
    // One of the two may answer without the other.
    if let Err(error) = keep_pictures(host, &net, name) {
        log::info!("the pictures of an artist: {error}");
    }
    let answer = get_artist_info_from_last_fm(&net, name).map_err(|error| error.to_string())?;
    let Some(found) = answer.artist.flatten() else { return Ok(ArtistInfo::default()) };
    let tags = found.tags.flatten().and_then(|tags| tags.tag.flatten()).unwrap_or_default();
    let bio = found.bio.flatten();
    let similar = found.similar.flatten().and_then(|similar| similar.artist.flatten()).unwrap_or_default();
    Ok(ArtistInfo {
        about: About::new(bio.as_ref().map(|bio| bio.summary.as_str()), tags),
        similar: similar.into_iter().map(|one| Entry { name: one.name, url: one.url }).collect(),
    })
}

fn keep_pictures(host: &Native, net: &NetClient, name: &str) -> Result<(), String> {
    let known = commands::online_artists(&host.app().read()).map_err(|error| error.to_string())?;
    if known.contains_key(name) {
        return Ok(());
    }
    let answer = net.send(&build_deezer_artist_search_request(name)).map_err(|error| error.to_string())?;
    let Some(pictures) = select_artist_artworks(name, &parse_deezer_artist_search_response(&answer)) else {
        return Ok(());
    };
    let pictures = serde_json::to_value(pictures).map_err(|error| error.to_string())?;
    commands::artist_set_online_artworks(host.clone(), host.app(), name.to_owned(), pictures)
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
}
