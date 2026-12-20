//! The pictures of the library's artists, looked for in the background. New in 3.1: 3.0 asked Deezer
//! only when an artist's page opened, so the lists showed a song's cover for everyone else.
//!
//! One artist at a time, those with the most songs first, Spotify first and Deezer after it
//! ([`find_artist_pictures`]). The medium picture is downloaded too, so the lists show it at once and
//! without the internet. An artist is not asked of again once Spotify has their pictures; one that only
//! Deezer has, or neither service, is asked of again a month later.

use std::time::{Duration, Instant};

use nemora_app::net::{
    ArtistPictures, DEEZER, NetClient, OnlineArtistArtworks, OnlineCheck, SPOTIFY, SpotifyRest, SystemOnlineCheck,
    find_artist_pictures,
};
use nemora_core::library::{self, NameSort};
use nemora_shell::native::Native;
use nemora_shell::{Host, commands};

use crate::online::Online;

/// The wait after the start: the library's own work goes first.
const START: Duration = Duration::from_secs(20);
/// Between two artists, each one or two questions to a service.
const PACE: Duration = Duration::from_secs(2);
/// Between two rounds, for the artists of songs added since.
const ROUND: Duration = Duration::from_secs(30 * 60);
/// The wait while there is no internet.
const OFFLINE: Duration = Duration::from_secs(60);
/// The lists are told of new pictures at most this often.
const TELL: Duration = Duration::from_secs(10);
/// An artist neither service had, or only Deezer, is asked of again after this.
const NOTHING_FOR_MS: i64 = 30 * 24 * 60 * 60 * 1000;
/// When their page opens, an artist only Deezer had is asked of Spotify again after this: one looked at
/// is found there sooner, once they have come there or can be told apart from their namesakes.
const ON_THEIR_PAGE_MS: i64 = 60 * 60 * 1000;
/// How many of an artist's titles their songs on a service are compared with.
const TITLES: usize = 30;
/// Failures in a row that end a round: a service is down.
const FAILURES: usize = 5;
/// The rest art-getter asks for, kept by the background search and the artists' pages alike.
static SPOTIFY_REST: SpotifyRest = SpotifyRest::new();

/// Looks for the pictures of the library's artists until Nemora quits.
pub fn start(host: Native) {
    let thread = std::thread::Builder::new().name("nemora-artist-pictures".into()).spawn(move || {
        std::thread::sleep(START);
        loop {
            round(&host);
            std::thread::sleep(ROUND);
        }
    });
    if let Err(error) = thread {
        log::warn!("the artists' pictures: {error}");
    }
}

fn round(host: &Native) {
    let wanted = match wanted(host) {
        Ok(wanted) => wanted,
        Err(error) => {
            log::warn!("the artists whose pictures are wanted: {error}");
            return;
        }
    };
    if wanted.is_empty() {
        return;
    }
    log::info!("the pictures of {} artists are looked for", wanted.len());
    let net = NetClient::new();
    let (mut failures, mut told, mut untold) = (0, Instant::now(), false);
    for name in wanted {
        while !SystemOnlineCheck.is_online() {
            std::thread::sleep(OFFLINE);
        }
        match look_for(host, &net, &name, false) {
            Ok(is_new) => {
                failures = 0;
                untold |= is_new;
            }
            Err(error) => {
                log::info!("the pictures of an artist: {error}");
                failures += 1;
                if failures == FAILURES {
                    break;
                }
            }
        }
        if untold && told.elapsed() >= TELL {
            tell(host);
            (told, untold) = (Instant::now(), false);
        }
        std::thread::sleep(PACE);
    }
    if untold {
        tell(host);
    }
}

/// Tells the lists and pages that show artists to read their pictures again.
pub fn tell(host: &Native) {
    commands::notify(host, &["artists/artworks"]);
}

/// The artists to look for, those with the most songs first.
fn wanted(host: &Native) -> Result<Vec<String>, String> {
    let (artists, known, without) = {
        let db = host.app().read();
        let artists = library::artists(&db, NameSort::SongsDesc).map_err(|error| error.to_string())?;
        let known = commands::online_artists(&db).map_err(|error| error.to_string())?;
        (artists, known, commands::artists_without_pictures(&db).map_err(|error| error.to_string())?)
    };
    let now = nemora_core::time::now_ms();
    let is_wanted = |name: &String| {
        !name.trim().is_empty()
            && known
                .get(name)
                .is_none_or(|pictures| pictures.found_by.is_none() || asks_spotify_again(pictures, now, NOTHING_FOR_MS))
            && without.get(name).is_none_or(|at| now - at >= NOTHING_FOR_MS)
    };
    Ok(artists.into_iter().map(|row| row.name).filter(is_wanted).collect())
}

/// Looks for the pictures of one artist, unless Spotify has answered for them or nothing was found a
/// short while ago. With `wants_id` (their page opens and Spotify's pages are read), also when Spotify
/// answered before 3.1.0 kept the artist's id there, which their page on Spotify is read by, and an hour
/// after Spotify had no one for an artist only Deezer had. Whether there are new pictures to show; the
/// caller tells the views.
pub fn look_for(host: &Native, net: &NetClient, name: &str, wants_id: bool) -> Result<bool, String> {
    let (titles, mut known, without) = {
        let db = host.app().read();
        let titles = library::titles_by_artist(&db, name, TITLES).map_err(|error| error.to_string())?;
        let known = commands::online_artists(&db).map_err(|error| error.to_string())?;
        (titles, known, commands::artists_without_pictures(&db).map_err(|error| error.to_string())?)
    };
    let known = known.remove(name);
    let now = nemora_core::time::now_ms();
    let is_recent = |at: &i64| now - at < NOTHING_FOR_MS;
    let again = if wants_id { ON_THEIR_PAGE_MS } else { NOTHING_FOR_MS };
    let lacks_id = |pictures: &OnlineArtistArtworks| {
        wants_id && pictures.found_by.as_deref() == Some(SPOTIFY) && pictures.spotify_id.is_none()
    };
    if known.as_ref().is_some_and(|pictures| {
        pictures.found_by.is_some() && !lacks_id(pictures) && !asks_spotify_again(pictures, now, again)
    }) || known.is_none() && without.get(name).is_some_and(is_recent)
    {
        return Ok(false);
    }
    match find_artist_pictures(net, name, &titles, known.as_ref(), &SPOTIFY_REST) {
        ArtistPictures::Found(mut pictures) => {
            if pictures.found_by.as_deref() == Some(DEEZER) {
                pictures.spotify_asked_at = Some(now);
            }
            let is_new = known.is_none_or(|known| known.picture_medium != pictures.picture_medium);
            let medium = pictures.picture_medium.clone();
            let pictures = serde_json::to_value(pictures).map_err(|error| error.to_string())?;
            commands::keep_online_artworks(host.app(), name, pictures).map_err(|error| error.to_string())?;
            if is_new && let Err(error) = Online::new(&host.app().profile, &medium).fetched() {
                log::info!("the picture of an artist: {error}");
            }
            Ok(is_new)
        }
        ArtistPictures::Nothing => {
            commands::keep_artist_without_pictures(host.app(), name, now).map_err(|error| error.to_string())?;
            Ok(false)
        }
        ArtistPictures::Failed(error) => Err(error),
    }
}

/// Whether Spotify is asked again for an artist whose pictures Deezer found: `after` it had no one, or
/// at once when that time was not kept.
fn asks_spotify_again(pictures: &OnlineArtistArtworks, now: i64, after: i64) -> bool {
    pictures.found_by.as_deref() == Some(DEEZER) && pictures.spotify_asked_at.is_none_or(|at| now - at >= after)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spotify_is_asked_again_a_month_after_only_deezer_had_the_artist() {
        let deezer = |at: Option<i64>| OnlineArtistArtworks {
            picture_small: "s".into(),
            picture_medium: "m".into(),
            picture_xl: None,
            found_by: Some(DEEZER.into()),
            spotify_id: None,
            spotify_asked_at: at,
        };
        let now = 100 * NOTHING_FOR_MS;
        assert!(asks_spotify_again(&deezer(None), now, NOTHING_FOR_MS), "kept before the time was");
        assert!(!asks_spotify_again(&deezer(Some(now - 1000)), now, NOTHING_FOR_MS));
        assert!(asks_spotify_again(&deezer(Some(now - NOTHING_FOR_MS)), now, NOTHING_FOR_MS));
        // Their page asks sooner.
        let two_hours = deezer(Some(now - 2 * ON_THEIR_PAGE_MS));
        assert!(!asks_spotify_again(&two_hours, now, NOTHING_FOR_MS));
        assert!(asks_spotify_again(&two_hours, now, ON_THEIR_PAGE_MS));
        let spotify = OnlineArtistArtworks { found_by: Some(SPOTIFY.into()), ..deezer(None) };
        assert!(!asks_spotify_again(&spotify, now, ON_THEIR_PAGE_MS));
    }
}
