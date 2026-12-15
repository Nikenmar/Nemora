//! The pages of the artists, albums, genres and playlists over a real library.

mod stand;

use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use gpui_kit::{Modifiers, TestAppContext};
use nemora_desktop_native::navigation::Page;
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
