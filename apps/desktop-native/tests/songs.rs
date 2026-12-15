//! The Songs page over a real library: its order, its filter, what is chosen on it and the menus.

mod stand;

use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use gpui_kit::{Modifiers, TestAppContext};
use nemora_desktop_native::navigation::Page;
use stand::*;

#[gpui_kit::test]
fn the_list_is_ordered_filtered_and_played(cx: &mut TestAppContext) {
    let place = Place::new();
    let over = Arc::new(AtomicBool::new(false));
    let mut stand = open(&place, &over, cx);
    stand.wait_for("song-2");

    stand.click("songs-sort");
    stand.click("menu: Z to A");
    stand.double_click("song-0");
    let bar = stand.wait("the last letter plays first", |bar| title(bar) == "c" && bar.is_playing);
    assert_eq!(bar.next.map(|next| next.is_empty()), Some(false));

    // The menu of the last row puts it right after the one that plays.
    stand.right_click("song-2");
    stand.click("menu: Play next");
    stand.click("next");
    stand.wait("the song put next", |bar| title(bar) == "a" && bar.is_playing);
    assert!(stand.notices().iter().any(|said| said.contains('a')));

    // A blocked song leaves the list of those that are not.
    stand.prefer("doNotShowBlacklistSongConfirm");
    stand.wait("the setting", |bar| bar.preferences.blocks_at_once);
    stand.right_click("song-1");
    stand.click("menu: Blacklist song");
    stand.click("songs-filter");
    stand.click("menu: Whitelisted songs");
    assert!(stand.has("song-1") && !stand.has("song-2"));
    stand.click("songs-filter");
    stand.click("menu: Blacklisted songs");
    assert!(stand.has("song-0") && !stand.has("song-1"));
    stand.stop();

    // The next window opens in the same order.
    let mut stand = open(&place, &over, cx);
    stand.wait_for("song-0");
    stand.double_click("song-0");
    stand.wait("the order is kept", |bar| title(bar) == "c" && bar.is_playing);
    stand.stop();
}

#[gpui_kit::test]
fn songs_are_chosen_and_acted_on_together(cx: &mut TestAppContext) {
    let place = Place::new();
    let over = Arc::new(AtomicBool::new(false));
    let mut stand = open(&place, &over, cx);
    stand.wait_for("song-2");

    let first = stand.place("song-0", 0.5);
    stand.cx.simulate_click(first, Modifiers::control());
    assert!(stand.has("song-check-0"));
    let last = stand.place("song-2", 0.5);
    stand.cx.simulate_click(last, Modifiers::shift());
    stand.right_click("song-1");
    assert!(stand.has("menu: Add all to play next"));
    stand.click("menu: Add/remove songs from favorites");
    stand.cx.simulate_keystrokes("escape");
    assert!(!stand.has("song-check-0"));
    stand.right_click("song-1");
    assert!(stand.has("menu: Remove from favorites"));
    stand.cx.simulate_keystrokes("escape");

    stand.cx.simulate_keystrokes("ctrl-a");
    assert!(stand.has("song-check-2"));
    stand.click("songs-select");
    assert!(!stand.has("song-check-2"));

    // The heart of a row turns it over.
    stand.click("song-heart-1");
    stand.right_click("song-1");
    assert!(stand.has("menu: Add to favorites"));
    stand.stop();
}

#[gpui_kit::test]
fn home_shows_the_newest_songs_and_the_way_to_them_all(cx: &mut TestAppContext) {
    let place = Place::new();
    let over = Arc::new(AtomicBool::new(false));
    let mut stand = open(&place, &over, cx);
    stand.wait_for("song-2");
    stand.open(Page::Home);
    stand.wait_for("newest-all");

    // A card plays alone, and the queue stays as it was.
    stand.double_click("song-1");
    let bar = stand.wait("the card plays", |bar| bar.is_playing);
    let playing = title(&bar).to_owned();
    stand.right_click("song-1");
    assert!(stand.has("menu: Play next"));
    stand.cx.simulate_keystrokes("escape");

    stand.cx.simulate_keystrokes("ctrl-a");
    assert!(stand.has("song-check-2"));
    stand.cx.simulate_keystrokes("escape");

    stand.click("newest-all");
    assert_eq!(stand.page(), Page::Songs);
    stand.wait_for("song-2");
    stand.double_click("song-1");
    stand.wait("the same song is there, and pauses", |bar| title(bar) == playing && !bar.is_playing);
    stand.stop();
}

#[gpui_kit::test]
fn songs_go_to_playlists_by_the_dialog_and_by_the_mouse(cx: &mut TestAppContext) {
    let place = Place::new();
    let over = Arc::new(AtomicBool::new(false));
    let mut stand = open(&place, &over, cx);
    stand.open(Page::Playlists);
    stand.wait_for("playlist-add");
    stand.click("playlist-add");
    stand.wait_for("playlist-save");
    stand.cx.simulate_input("Aurora");
    stand.cx.simulate_keystrokes("enter");
    stand.wait_for("playlist-3");
    stand.right_click("playlist-0");
    stand.click("menu: Pin to sidebar");
    stand.wait_for("pinned-playlist");

    // The dialog offers the user's own playlists only, and the one chosen gets the song.
    stand.open(Page::Songs);
    stand.wait_for("song-2");
    stand.right_click("song-0");
    stand.click("menu: Add to playlist(s)");
    stand.wait_for("to-playlist-0");
    assert!(!stand.has("to-playlist-1"));
    stand.click("to-playlist-0");
    stand.click("to-playlists-add");
    stand.wait_until("the song is added", |stand| {
        stand.notices().iter().any(|said| said == "Added 1 song to 1 playlist") && !stand.has("to-playlists-add")
    });

    // All the chosen songs go with the one that is dragged.
    let second = stand.place("song-1", 0.5);
    stand.cx.simulate_click(second, Modifiers::control());
    let third = stand.place("song-2", 0.5);
    stand.cx.simulate_click(third, Modifiers::control());
    stand.drag_onto("song-2", "pinned-playlist");
    stand
        .wait_until("both are added", |stand| stand.notices().iter().any(|said| said == "Added 2 songs to 1 playlist"));
    stand.click("pinned-playlist");
    stand.wait_for("song-2");

    // The handle of the menu does nothing when it is only pressed.
    stand.right_click("song-0");
    stand.click("menu: Drag the file out");
    assert!(!stand.has("menu"));
    stand.stop();
}

#[gpui_kit::test]
fn the_page_of_a_song_puts_the_artists_of_its_title_right(cx: &mut TestAppContext) {
    let place = Place::new();
    place.add("d (feat. Cedar)", 60, "Ash");
    let over = Arc::new(AtomicBool::new(false));
    let mut stand = open(&place, &over, cx);
    stand.wait_for("song-3");
    stand.right_click("song-3");
    stand.click("menu: Info");
    assert!(matches!(stand.page(), Page::Song { .. }));

    stand.wait_for("feat-add");

    // The name leaves the title and stands among the artists, so there is nothing more to suggest.
    stand.click("feat-add");
    stand.wait_for("song-artist-1");
    assert!(!stand.has("feat-add") && !stand.has("song-detail-0"));
    stand.click("song-details-head");
    assert!(stand.has("song-detail-0"));
    stand.click("song-artist-1");
    assert_eq!(stand.page(), Page::Artist { id: "Cedar".to_owned() });
    stand.stop();
}
