//! The pages of the artists, albums, genres and playlists over a real library.

mod stand;

use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::Duration;

use gpui_kit::base::TextSelection;
use gpui_kit::{Modifiers, TestAppContext};
use nemora_app::net::{SpotifyArtist, SpotifyArtistPage};
use nemora_app::songs::song_sort;
use nemora_core::library::{self, SongScope};
use nemora_desktop_native::navigation::Page;
use nemora_shell::app::App;
use nemora_shell::clock::local_day;
use nemora_shell::commands;
use stand::*;

#[gpui_kit::test]
fn artists_are_ordered_liked_and_played(cx: &mut TestAppContext) {
    let place = Place::new();
    let over = Arc::new(AtomicBool::new(false));
    let mut stand = open(&place, &over, cx);
    stand.open(Page::Artists);
    stand.wait_for("artist-1");
    assert!(!stand.has("artist-2"));

    // Ash has two songs of the three.
    stand.right_click("artist-0");
    stand.click("menu: Play all");
    stand.wait("an artist's songs play", |bar| title(bar) == "a" && bar.is_playing);
    stand.click("next");
    stand.wait("the artist's other song", |bar| title(bar) == "c" && bar.is_playing);

    stand.right_click("artist-1");
    stand.click("menu: Add artist to favorites");
    assert!(stand.has("artist-liked-1") && !stand.has("artist-liked-0"));
    stand.click("catalog-sort");
    stand.click("menu: Lowest amount of songs");
    stand.wait_for("artist-liked-0");
    stand.click("catalog-filter");
    stand.click("menu: Favorites");
    assert!(stand.has("artist-0") && !stand.has("artist-1"));

    stand.right_click("artist-0");
    assert!(stand.has("menu: Remove artist from favorites"));
    stand.click("menu: Info");
    assert_eq!(stand.page(), Page::Artist { id: "Birch".into() });
    stand.stop();
}

#[gpui_kit::test]
fn albums_and_genres_are_chosen_and_opened(cx: &mut TestAppContext) {
    let place = Place::new();
    let over = Arc::new(AtomicBool::new(false));
    let mut stand = open(&place, &over, cx);
    stand.open(Page::Albums);
    stand.wait_for("album-1");

    // The button on a cover plays it, and the page stays.
    let cover = stand.place("album-play-1", 0.5);
    stand.cx.simulate_mouse_move(cover, None, Modifiers::default());
    stand.click("album-play-1");
    stand.wait("the second album plays", |bar| title(bar) == "c" && bar.is_playing);
    assert_eq!(stand.page(), Page::Albums);

    // While some are chosen, a click chooses instead of opening.
    let first = stand.place("album-0", 0.5);
    stand.cx.simulate_click(first, Modifiers::control());
    assert!(stand.has("album-check-1"));
    stand.click("album-1");
    assert_eq!(stand.page(), Page::Albums);
    stand.right_click("album-0");
    assert!(stand.has("menu: Play all") && !stand.has("menu: Info"));
    stand.click("menu: Add to queue");
    assert!(stand.notices().iter().any(|said| said.contains('3')), "{:?}", stand.notices());
    stand.click("catalog-select");
    assert!(!stand.has("album-check-0"));

    stand.open(Page::Genres);
    stand.wait_for("genre-1");
    stand.click("genre-0");
    assert_eq!(stand.page(), Page::Genre { id: "Jazz".into() });
    stand.stop();
}

#[gpui_kit::test]
fn playlists_are_made_renamed_written_and_deleted(cx: &mut TestAppContext) {
    let place = Place::new();
    let over = Arc::new(AtomicBool::new(false));
    let mut stand = open(&place, &over, cx);
    stand.open(Page::Playlists);
    stand.wait_for("playlist-2");
    assert!(!stand.has("playlist-3"));
    assert!(!stand.has("cards-apart"), "nothing of the user's to be apart from");

    // The three the application keeps are not to be renamed or deleted.
    stand.right_click("playlist-0");
    assert!(stand.has("menu: Unpin from sidebar") && stand.has("menu: Export playlist"));
    assert!(!stand.has("menu: Rename playlist") && !stand.has("menu: Delete playlist"));
    assert!(!stand.has("menu: Create new playlist"), "the page's own menu is not over a card");
    stand.cx.simulate_keystrokes("escape");

    // A name is needed; with one the dialog closes and the playlist is there.
    stand.click("playlist-add");
    stand.wait_for("playlist-save");
    stand.click("playlist-save");
    assert!(stand.notices().iter().any(|said| said == "Playlist name is required"));
    stand.cx.simulate_input("  Aurora ");
    stand.cx.simulate_keystrokes("enter");
    stand.wait_for("playlist-3");
    assert!(!stand.has("playlist-save"));

    // The user's own come first, the application's below them under a title.
    stand.wait_for("cards-apart");
    assert!(stand.place("cards-apart", 0.5).y > stand.place("playlist-0", 0.5).y);
    assert!(stand.place("cards-apart", 0.5).y < stand.place("playlist-1", 0.5).y);
    stand.right_click("playlist-0");
    stand.click("menu: Rename playlist");
    stand.wait_for("playlist-save");
    stand.cx.simulate_input("Zenith");
    stand.click("playlist-save");
    stand.wait_until("under any name it stays before them", |stand| {
        stand.right_click("playlist-0");
        let is_there = stand.has("menu: Rename playlist");
        stand.cx.simulate_keystrokes("escape");
        is_there
    });

    // A file of songs becomes a playlist, and goes back to a file.
    let list = place.0.join("Brought.m3u8");
    let song = place.0.join("music").join("a.wav");
    std::fs::write(&list, format!("#EXTM3U\n{}\n", song.display())).unwrap();
    stand.click("playlist-import");
    stand.cx.simulate_path_prompt_response({
        let list = list.clone();
        move |options| {
            assert_eq!(options.filters[0].1.as_ref(), "*.m3u8;*.m3u");
            Some(vec![list])
        }
    });
    stand.wait_for("playlist-4");
    let written = place.0.join("out");
    stand.right_click("playlist-0");
    stand.click("menu: Export playlist");
    stand.cx.simulate_new_path_selection({
        let written = written.clone();
        move |_| Some(written)
    });
    let written = written.with_extension("m3u8");
    stand.wait_until("the list is written", |_| {
        std::fs::read_to_string(&written).is_ok_and(|text| text.contains("a.wav"))
    });

    stand.right_click("playlist-0");
    stand.click("menu: Delete playlist");
    stand.wait_for("delete-playlists");
    stand.click("delete-playlists");
    stand.wait_until("it is gone", |stand| !stand.has("playlist-4"));
    assert!(song.exists());
    stand.stop();
}

#[gpui_kit::test]
fn the_pages_of_an_album_and_of_playlists_hold_their_songs(cx: &mut TestAppContext) {
    let place = Place::new();
    let over = Arc::new(AtomicBool::new(false));
    let mut stand = open(&place, &over, cx);
    stand.open(Page::Album { id: "Dawn".into() });
    stand.wait_for("song-1");
    assert!(!stand.has("song-2") && !stand.has("songs-filter"));
    stand.click("songs-sort");
    stand.click("menu: Z to A");
    stand.wait_until("the order is turned", |stand| {
        stand.click("play-all");
        title(&stand.bar()) == "b"
    });
    stand.click("add-to-queue");
    assert!(stand.notices().iter().any(|said| said.contains('2')), "{:?}", stand.notices());

    // The songs liked are in Favorites, and leave it one by one.
    stand.open(Page::Songs);
    stand.wait_for("song-2");
    stand.click("song-heart-0");
    stand.click("song-heart-1");
    stand.open(Page::Playlist { id: "Favorites".into() });
    stand.wait_for("song-1");
    stand.right_click("song-1");
    stand.click("menu: Remove from this playlist");
    stand.wait_until("one is left", |stand| stand.has("song-0") && !stand.has("song-1"));
    assert!(stand.notices().iter().any(|said| said.contains("Favorites")), "{:?}", stand.notices());

    // A filter that leaves nothing is not an empty playlist: the filter stays at hand.
    stand.click("songs-filter");
    stand.click("menu: Blacklisted songs");
    stand.wait_until("none is blacklisted", |stand| !stand.has("song-0"));
    assert!(stand.has("songs-filter"));

    // What was heard is in the history until it is cleared; its songs do not leave one by one.
    stand.open(Page::Playlist { id: "History".into() });
    stand.wait_for("song-0");
    stand.right_click("song-0");
    assert!(stand.has("menu: Play next") && !stand.has("menu: Remove from this playlist"));
    stand.cx.simulate_keystrokes("escape");
    stand.click("clear-history");
    stand.wait_for("confirm");
    stand.click("confirm");
    stand.wait_until("nothing was heard", |stand| !stand.has("song-0"));

    stand.open(Page::Playlist { id: "Rediscover".into() });
    stand.wait_for("refresh");
    stand.click("refresh");
    stand.wait_for("rediscover-refresh");
    stand.click("rediscover-days");
    stand.click("menu: 90 days");
    stand.click("rediscover-refresh");
    stand.wait_until("it says what it found", |stand| {
        stand.notices().iter().any(|said| said.to_lowercase().contains("rediscover"))
    });
    stand.stop();
}

#[gpui_kit::test]
fn homes_rediscover_is_the_playlist_and_follows_its_refresh(cx: &mut TestAppContext) {
    let place = Place::new();
    // The list of today is `a`, which was heard since. `b` is in a tierlist and was last heard in 1970.
    let app = App::open(&place.profile()).unwrap();
    let [a, b, _] = ids(&app);
    keep_rediscover(&app, &[&a], &local_day());
    drop(app);
    let over = Arc::new(AtomicBool::new(false));
    let mut stand = open(&place, &over, cx);

    stand.open(Page::Home);
    stand.wait_for("for-you-rediscover");
    assert!(stand.has("for-you-song-0") && !stand.has("for-you-song-1"));
    stand.double_click("for-you-song-0");
    stand.wait("Home's Rediscover is the playlist's", |bar| title(bar) == "a");

    // Its page has the same list, until the user asks for another. The Home left on the way back
    // follows that without being opened anew.
    stand.open(Page::Playlist { id: "Rediscover".into() });
    stand.wait_for("song-0");
    assert_eq!(rediscover(&mut stand), [a]);
    stand.click("refresh");
    stand.wait_for("rediscover-refresh");
    stand.click("rediscover-refresh");
    stand.wait_until("Rediscover is refreshed", |stand| rediscover(stand) == [b.clone()]);
    stand.key("alt-left");
    assert_eq!(stand.page(), Page::Home);
    stand.wait_for("for-you-song-0");
    stand.double_click("for-you-song-0");
    stand.wait("Home's Rediscover follows the refresh", |bar| title(bar) == "b");
    stand.stop();
}

#[gpui_kit::test]
fn a_card_of_home_shows_its_button_every_time_the_mouse_comes_to_it(cx: &mut TestAppContext) {
    let place = Place::new();
    let app = App::open(&place.profile()).unwrap();
    let [a, b, _] = ids(&app);
    keep_rediscover(&app, &[&a, &b], &local_day());
    drop(app);
    let over = Arc::new(AtomicBool::new(false));
    let mut stand = open(&place, &over, cx);
    stand.open(Page::Home);
    stand.wait_for("for-you-song-1");

    let cards = [("for-you-song-0", "for-you-song-with-play-0"), ("for-you-song-1", "for-you-song-with-play-1")];
    let away = stand.place("for-you-rediscover", 0.5);
    for round in 0..3 {
        for (card, with_play) in cards {
            let card = stand.place(card, 0.5);
            stand.cx.simulate_mouse_move(card, None, Modifiers::default());
            assert!(stand.has(with_play), "{with_play}, round {round}: the mouse is on the card");
            stand.cx.simulate_mouse_move(away, None, Modifiers::default());
            assert!(!stand.has(with_play), "{with_play}, round {round}: the mouse has left the card");
            // What moved comes to rest, and the window goes on being drawn for other parts of it: the
            // shelf is shown as it was drawn last.
            for _ in 0..4 {
                stand.move_on(Duration::from_millis(200));
                stand.shell.update(stand.cx, |_, cx| cx.notify());
            }
        }
    }
    stand.stop();
}

#[gpui_kit::test]
fn the_page_of_an_artist_plays_and_likes_them(cx: &mut TestAppContext) {
    let place = Place::new();
    let over = Arc::new(AtomicBool::new(false));
    let mut stand = open(&place, &over, cx);
    stand.open(Page::Artist { id: "Ash".into() });
    stand.wait_for("song-1");
    assert!(!stand.has("song-2"));
    // An album is an artist's by its own artist, and these files name none.
    assert!(!stand.has("album-0"));
    // There is nothing more to show.
    assert!(!stand.has("all-albums") && !stand.has("all-songs"));

    stand.click("like-artist");
    stand.click("songs-more");
    stand.click("menu: Select");
    stand.cx.simulate_keystrokes("ctrl-a");
    assert!(stand.has("song-check-1"));
    stand.cx.simulate_keystrokes("escape");

    stand.click("songs-sort");
    stand.click("menu: Z to A");
    stand.wait_until("the order is turned", |stand| {
        stand.click("songs-more");
        stand.click("menu: Play all");
        title(&stand.bar()) == "c"
    });
    stand.open(Page::Artists);
    stand.wait_for("artist-liked-0");
    stand.stop();
}

/// What was read of Ash's page on Spotify, as the profile keeps it.
fn keep_the_page_of_ash(place: &Place) {
    let someone = |id: &str, name: &str| SpotifyArtist { id: id.repeat(22), name: name.into() };
    let page = SpotifyArtistPage {
        id: "a".repeat(22),
        read_at: 0,
        listeners: Some(15_522),
        about: Some("They sing of the sea. ".repeat(60)),
        is_their_own: true,
        links: vec!["https://www.instagram.com/ash".into(), "https://ash.example".into()],
        header: None,
        similar: vec![someone("b", "BIRCH"), someone("c", "Cedar")],
    };
    commands::keep_spotify_artist_page(&App::open(&place.profile()).unwrap(), "Ash", &page).unwrap();
}

#[gpui_kit::test]
fn what_is_kept_of_an_artists_page_shows_without_the_internet(cx: &mut TestAppContext) {
    let place = Place::new();
    keep_the_page_of_ash(&place);
    let over = Arc::new(AtomicBool::new(false));
    let mut stand = open(&place, &over, cx);
    stand.open(Page::Artist { id: "Ash".into() });
    stand.wait_for("artist-link-1");
    assert!(!stand.has("artist-link-2"));
    // Birch is in the library, Cedar is not.
    stand.wait_for("artist-0");
    stand.wait_until("only the others lead to Spotify", |stand| {
        stand.has("similar-artist-0") && !stand.has("similar-artist-1")
    });
    // The end of the page is under the player bar.
    stand.wheel("like-artist", 3000.0);
    // Its words can be chosen, as on the web.
    stand.double_click("about-text");
    let chosen = stand.cx.update(TextSelection::selected_text);
    assert!(["They", "sing", "of", "the", "sea"].contains(&chosen.as_str()), "{chosen:?}");
    // The test platform's clipboard, not the system's.
    stand.key("ctrl-c");
    assert_eq!(stand.cx.read_from_clipboard().and_then(|item| item.text()), Some(chosen));
    // A long text shows its beginning, and all of it when it is asked for.
    let links_at = |stand: &mut Stand| stand.cx.debug_bounds("artist-link-0").unwrap().top();
    let more_at = |stand: &mut Stand| stand.cx.debug_bounds("about-more").unwrap().top();
    let height = |stand: &mut Stand| more_at(stand) - stand.cx.debug_bounds("similar-artist-0").unwrap().top();
    let short = height(&mut stand);
    assert!(links_at(&mut stand) > more_at(&mut stand));
    stand.click("about-more");
    stand.has("about-more");
    assert!(height(&mut stand) > short);
    stand.wheel("like-artist", 3000.0);
    stand.has("about-more");
    stand.click("about-more");
    stand.has("about-more");
    assert_eq!(height(&mut stand), short);
    stand.wheel("like-artist", 3000.0);
    stand.click("similar-artist-0");
    stand.wait_for("link-open");
    stand.click("link-cancel");
    stand.click("artist-link-1");
    stand.wait_for("link-open");
    stand.click("link-cancel");
    stand.click("artist-0");
    assert_eq!(stand.page(), Page::Artist { id: "Birch".into() });
    stand.wait_for("song-0");
    assert!(!stand.has("artist-link-0") && !stand.has("similar-artist-0"));
    stand.stop();
}

#[gpui_kit::test]
fn the_similar_artists_take_one_line_until_all_are_asked_for(cx: &mut TestAppContext) {
    let place = Place::new();
    let trees = ["Alder", "Beech", "Cherry", "Elm", "Hazel", "Larch", "Maple", "Pine", "Rowan", "Yew"];
    for (at, tree) in trees.iter().enumerate() {
        place.add(&format!("leaf {at}"), 200 + 10 * at as u32, tree);
    }
    let similar =
        trees.iter().zip('d'..).map(|(tree, id)| SpotifyArtist { id: id.to_string().repeat(22), name: (*tree).into() });
    let page = SpotifyArtistPage {
        id: "a".repeat(22),
        read_at: 0,
        listeners: None,
        about: None,
        is_their_own: false,
        links: Vec::new(),
        header: None,
        similar: similar.collect(),
    };
    commands::keep_spotify_artist_page(&App::open(&place.profile()).unwrap(), "Ash", &page).unwrap();
    let over = Arc::new(AtomicBool::new(false));
    let mut stand = open(&place, &over, cx);
    stand.open(Page::Artist { id: "Ash".into() });
    stand.wait_for("all-similar");
    let cards = [
        "artist-0", "artist-1", "artist-2", "artist-3", "artist-4", "artist-5", "artist-6", "artist-7", "artist-8",
        "artist-9",
    ];
    let shown: Vec<&'static str> = cards.into_iter().filter(|card| stand.has(card)).collect();
    assert!(!shown.is_empty() && shown.len() < trees.len(), "{shown:?}");
    let top = |stand: &mut Stand, card: &'static str| stand.cx.debug_bounds(card).unwrap().top();
    let line = top(&mut stand, cards[0]);
    assert!(shown.iter().all(|card| top(&mut stand, card) == line));
    // The end of the page is under the player bar.
    stand.wheel("like-artist", 3000.0);
    stand.click("all-similar");
    assert!(cards.iter().all(|card| stand.has(card)));
    assert!(!stand.has("all-similar"));
    stand.stop();
}

#[gpui_kit::test]
fn an_artists_page_shows_nothing_of_spotifys_when_the_user_wants_none(cx: &mut TestAppContext) {
    let place = Place::new();
    keep_the_page_of_ash(&place);
    let over = Arc::new(AtomicBool::new(false));
    let mut stand = open(&place, &over, cx);
    stand.prefer("isSpotifyArtistPageDisabled");
    stand.wait("the setting is heard", |bar| !bar.preferences.reads_spotify_pages);
    stand.open(Page::Artist { id: "Ash".into() });
    stand.wait_for("song-1");
    // What is kept would have come by now, as it does in the test above.
    for _ in 0..20 {
        stand.bar();
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    assert!(!stand.has("artist-link-0") && !stand.has("similar-artist-0"));
    stand.stop();
}

#[gpui_kit::test]
fn the_artists_of_a_tag_are_put_right(cx: &mut TestAppContext) {
    let place = Place::new();
    place.add("d", 230, "Ash & Birch");
    place.add("e", 270, "Cedar & Fir");
    place.add("f", 310, "ASH");
    place.add("g", 350, "BIRCH");
    let over = Arc::new(AtomicBool::new(false));
    let mut stand = open(&place, &over, cx);

    // One name is of two artists, and that is how the user wants it.
    stand.open(Page::Artist { id: "Ash & Birch".into() });
    stand.wait_for("suggestion-ignore-0");
    stand.click("suggestion-fold-0");
    assert!(!stand.has("suggestion-ignore-0"));
    stand.click("suggestion-fold-0");
    stand.click("suggestion-ignore-0");
    assert_eq!(stand.notices(), ["Suggestion ignored."]);
    assert_eq!(stand.page(), Page::Artist { id: "Ash & Birch".into() });
    stand.open(Page::Artist { id: "Cedar & Fir".into() });
    stand.wait_for("suggestion-separate-0");
    stand.wait_until("the suggestion stays ignored", |stand| {
        stand.open(Page::Artist { id: "Ash & Birch".into() });
        stand.wait_for("song-0");
        !stand.has("suggestion-ignore-0")
    });

    stand.open(Page::Artist { id: "Cedar & Fir".into() });
    stand.wait_for("suggestion-separate-0");
    stand.click("suggestion-separate-0");
    // The page is of the first of them now.
    stand.wait_until("the artists are separated", |stand| stand.page() == Page::Artist { id: "Cedar".into() });
    stand.wait_for("song-0");
    stand.open(Page::Artist { id: "Fir".into() });
    stand.wait_for("song-0");

    // Two names of one artist.
    stand.open(Page::Artist { id: "Ash".into() });
    stand.wait_for("suggestion-link-1");
    stand.click("suggestion-link-1");
    stand.wait_until("the songs are under one name", |stand| stand.has("song-2"));
    assert_eq!(stand.page(), Page::Artist { id: "Ash".into() });
    assert!(!stand.has("suggestion-link-1"));

    // From the page of the name that goes to the one that stays.
    stand.open(Page::Artist { id: "BIRCH".into() });
    stand.wait_for("suggestion-link-1");
    stand.click("suggestion-link-1");
    stand.wait_until("the name that stays is shown", |stand| stand.page() == Page::Artist { id: "Birch".into() });
    stand.wait_for("song-1");
    stand.stop();
    let app = App::open(&place.profile()).unwrap();
    let state = nemora_app::store::read(&app.read()).unwrap().state;
    assert_eq!(state.slice("ignoredSeparateArtists").unwrap().stringify(), r#"["Ash & Birch"]"#);
}

#[gpui_kit::test]
fn folders_are_opened_blocked_and_removed(cx: &mut TestAppContext) {
    let place = Place::new();
    let (music, more) = (place.0.join("music"), place.0.join("more"));
    std::fs::create_dir_all(music.join("Live")).unwrap();
    std::fs::create_dir_all(&more).unwrap();
    place.add("Live/d", 150, "Ash");
    write_wav(&more.join("e.wav"), 5, 90, &[(b"INAM", "e")]);
    let over = Arc::new(AtomicBool::new(false));
    let mut stand = open(&place, &over, cx);
    stand.open(Page::Folders);
    stand.wait_for("folder-0");
    assert!(!stand.has("folder-1"));
    stand.click("folder-fold-0");
    stand.wait_for("folder-1");

    // A music folder is removed, one below it goes to the blacklist.
    stand.right_click("folder-0");
    assert!(stand.has("menu: Remove folder") && !stand.has("menu: Blacklist folder"));
    stand.click("menu: Info");
    stand.wait_for("song-3");
    stand.click("play-all");
    stand.wait("the folder plays", |bar| bar.is_playing);
    stand.open(Page::Folders);
    stand.wait_for("folder-0");
    stand.click("folder-fold-0");
    stand.right_click("folder-1");
    assert!(!stand.has("menu: Remove folder"));
    stand.click("menu: Blacklist folder");
    stand.click("block-folders");
    stand.wait_for("folder-blocked-1");
    assert!(!stand.has("folder-blocked-0"));

    // The order of the blacklist finds it without opening anything.
    stand.click("folders-sort");
    stand.click("menu: Blacklisted folders");
    stand.wait_for("folder-blocked-0");
    stand.right_click("folder-0");
    stand.click("menu: Restore from blacklist");
    stand.wait_until("the blacklist is empty", |stand| !stand.has("folder-0"));
    stand.click("folders-sort");
    stand.click("menu: A to Z");
    stand.wait_for("folder-0");

    // The scheduler of the tests does not take an answer from another thread.
    let deck = stand.shell.read_with(stand.cx, |shell, _| shell.deck().clone());
    let path = more.to_string_lossy().into_owned();
    let added = deck.read_with(stand.cx, |deck, _| deck.live().unwrap().add_folders(vec![path]));
    added.recv_blocking().unwrap().unwrap();
    // It stands before the other, whose own folder is shown under it.
    stand.wait_for("folder-2");
    stand.right_click("folder-0");
    stand.click("menu: Remove folder");
    stand.click("confirm");
    stand.wait_until("it is out of the library", |stand| !stand.has("folder-2"));
    assert!(more.join("e.wav").exists());
    stand.stop();
}

#[gpui_kit::test]
fn a_search_finds_every_kind_and_lines_of_lyrics(cx: &mut TestAppContext) {
    let place = Place::new();
    for at in 0..6 {
        place.add(["dune", "dusty", "duel", "dust", "duke", "duet"][at], 80 + at as u32, "Ash");
    }
    let over = Arc::new(AtomicBool::new(false));
    let mut stand = open(&place, &over, cx);
    // The lyrics beside a file are the library's once they were shown.
    let deck = stand.shell.read_with(stand.cx, |shell, _| shell.deck().clone());
    deck.read_with(stand.cx, |deck, _| {
        let host = deck.live().unwrap().host().clone();
        nemora_shell::Host::app(&host)
            .write(|db| {
                let songs = library::songs(db, &SongScope::All, &song_sort(None, ""), 0, 20)?;
                let song = songs.rows.into_iter().find(|song| song.title == "b").unwrap().song_id;
                nemora_core::lyrics::save(db, &song, "[00:02.00]a quiet word\n[00:09.00]over the harbour\n", "user")
            })
            .unwrap();
    });

    // The results are of the words, whichever way they come.
    stand.open(Page::Search { keyword: "ash".into() });
    stand.wait_for("relevant-0");
    let pages = stand.shell.read_with(stand.cx, |shell, _| shell.navigation().clone());
    let type_in = |stand: &mut Stand, words: &str| {
        pages.update(stand.cx, |pages, cx| pages.replace(Page::Search { keyword: words.into() }, cx));
    };
    type_in(&mut stand, "du");
    stand.wait_until("more songs than are shown", |stand| {
        stand.cx.executor().advance_clock(Duration::from_millis(200));
        stand.has("all-Songs") && stand.has("song-4")
    });
    assert!(!stand.has("song-5"));
    assert!(stand.has("album-0"), "the album Dusk");

    // One of them plays, and all that were found are the queue.
    stand.double_click("song-0");
    let playing = stand.wait("a song of the results", |bar| bar.is_playing && title(bar).starts_with("du"));
    let first = title(&playing);
    stand.click("all-Songs");
    assert_eq!(stand.page(), Page::AllSearchResults { keyword: "du".into(), filter: "Songs".into() });
    stand.wait_for("song-5");
    stand.click("next");
    stand.wait("another of them", |bar| title(bar).starts_with("du") && title(bar) != first);
    stand.cx.simulate_keystrokes("alt-left");

    // A kind alone.
    stand.wait_for("search-Albums");
    stand.click("search-Albums");
    stand.wait_until("no songs among the albums", |stand| !stand.has("song-0") && stand.has("album-0"));
    stand.click("search-All");

    // A line of the lyrics, from its place.
    type_in(&mut stand, "harbour");
    stand.wait_until("the line is found", |stand| {
        stand.cx.executor().advance_clock(Duration::from_millis(200));
        if !stand.has("play-line-0") {
            // The index of the lyrics is made after the first search that finds it old.
            let shelf = stand.shell.read_with(stand.cx, |shell, _| shell.parts().shelf.clone());
            shelf.update(stand.cx, |shelf, cx| shelf.changed(vec!["songs".into()], cx));
        }
        stand.has("play-line-0")
    });
    stand.click("play-line-0");
    stand.wait("the song from the line", |bar| {
        title(bar) == "b" && bar.song.as_ref().is_some_and(|song| song.position_ms >= 9_000)
    });

    // Nothing found, and what was searched for long enough is offered again until it is forgotten.
    type_in(&mut stand, "xyzzy");
    stand.wait_until("nothing is found", |stand| {
        stand.cx.executor().advance_clock(Duration::from_millis(200));
        !stand.has("play-line-0")
    });
    stand.cx.executor().advance_clock(Duration::from_secs(3));
    stand.wait_until("the search is kept", |stand| {
        type_in(stand, " ");
        type_in(stand, "");
        stand.cx.run_until_parked();
        stand.has("past-search-0")
    });
    stand.click("forget-searches");
    stand.wait_until("none is left", |stand| !stand.has("past-search-0"));
    stand.stop();
}
