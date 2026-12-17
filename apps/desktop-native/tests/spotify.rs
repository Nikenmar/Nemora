//! A Spotify playlist brought into a real library, with the page of Spotify made up.

mod stand;

use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use gpui_kit::TestAppContext;
use nemora_core::playlist_match::Wanted;
use nemora_core::playlists;
use nemora_core::spotify::Playlist;
use nemora_desktop_native::layers::Prompts;
use nemora_desktop_native::navigation::Page;
use nemora_desktop_native::prompts::spotify_import::{self, Fetch};
use nemora_shell::app::App;
use stand::*;

/// Behind one link: `a` as the library has it, `b` a little longer, `a` once more and a song that is
/// not there.
fn spotify(link: &str) -> Result<Playlist, String> {
    if link != "spring" {
        return Err("Spotify has no public playlist with this link".into());
    }
    let track = |title: &str, artist: &str, seconds: u64| Wanted {
        title: title.into(),
        artists: vec![artist.into()],
        duration_ms: Some(seconds * 1000),
    };
    Ok(Playlist {
        id: "spring".into(),
        name: "Spring".into(),
        owner: Some("Cole".into()),
        cover_url: None,
        tracks: vec![track("a", "Ash", 20), track("b", "Birch", 26), track("a", "Ash", 20), track("Rain", "Dew", 180)],
        may_be_cut: false,
    })
}

fn show(stand: &mut Stand) {
    let parts = stand.shell.read_with(stand.cx, |shell, _| shell.parts().clone());
    let fetch: Fetch = Arc::new(spotify);
    stand.cx.update(|window, cx| {
        let prompt = spotify_import::from(fetch, &parts, window, cx);
        Prompts::show(prompt, window, cx);
    });
    stand.cx.run_until_parked();
}

/// The playlists by their names, with the titles of their songs.
fn kept(place: &Place, name: &str) -> Option<Vec<String>> {
    let app = App::open(&place.profile()).unwrap();
    let db = app.read();
    let list = playlists::list(&db).unwrap().into_iter().find(|list| list.name == name)?;
    Some(playlists::items(&db, &list.id, false).unwrap().into_iter().map(|song| song.title).collect())
}

#[gpui_kit::test]
fn a_playlist_is_made_of_what_is_found(cx: &mut TestAppContext) {
    let (place, over) = (Place::new(), Arc::new(AtomicBool::new(false)));
    let mut stand = open(&place, &over, cx);
    stand.open(Page::Playlists);
    stand.wait_for("playlist-spotify");
    show(&mut stand);

    // The field for the link has the keyboard.
    stand.cx.simulate_input("winter");
    stand.key("enter");
    stand.wait_for("spotify-error");
    assert!(!stand.has("spotify-create"));

    stand.key("ctrl-a");
    stand.cx.simulate_input("spring");
    stand.key("enter");
    stand.wait_for("spotify-create");
    assert!(stand.has("spotify-found") && stand.has("spotify-copy-missing"));

    stand.click("spotify-copy-missing");
    let copied = stand.cx.read_from_clipboard().and_then(|item| item.text());
    assert_eq!(copied.as_deref(), Some("Rain — Dew"));

    stand.click("spotify-name");
    stand.key("end");
    stand.cx.simulate_input(" 2026");
    stand.click("spotify-create");
    stand.wait_until("the playlist is kept", |_| kept(&place, "Spring 2026").is_some());
    assert_eq!(kept(&place, "Spring 2026").unwrap(), ["a", "b"]);
    stand.wait_until("its page is open", |stand| matches!(stand.page(), Page::Playlist { .. }));
    assert!(!stand.has("prompt-menu"));
    assert!(stand.notices().iter().any(|said| said == "'Spring 2026' created with 2 songs."));
    stand.stop();
}

#[gpui_kit::test]
fn a_doubtful_song_can_be_turned_down(cx: &mut TestAppContext) {
    let (place, over) = (Place::new(), Arc::new(AtomicBool::new(false)));
    let mut stand = open(&place, &over, cx);
    show(&mut stand);
    stand.cx.simulate_input("spring");
    stand.click("spotify-find");
    stand.wait_for("spotify-create");
    stand.click("spotify-likely-1");
    stand.click("spotify-create");
    stand.wait_until("the playlist is kept", |_| kept(&place, "Spring").is_some());
    assert_eq!(kept(&place, "Spring").unwrap(), ["a"]);

    // Another of the same name is not made, and the dialog says why.
    stand.wait_until("its page is open", |stand| matches!(stand.page(), Page::Playlist { .. }));
    show(&mut stand);
    stand.cx.simulate_input("spring");
    stand.key("enter");
    stand.wait_for("spotify-create");
    stand.click("spotify-create");
    stand.wait_for("spotify-error");
    assert!(stand.has("prompt-menu"));
    stand.stop();
}
