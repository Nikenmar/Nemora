//! The Songs page over a real library: its order, its filter, what is chosen on it and the menus.

mod stand;

use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::Duration;

use gpui_kit::{
    MiddleClickAutoscroll, Modifiers, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, TestAppContext, point,
    px,
};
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
    assert!(!stand.has("playlist-pinned-0"), "the sidebar is one thing, the page another");
    // One pinned on the page goes before the others; its place in the sidebar is not asked for.
    stand.right_click("playlist-3");
    stand.click("menu: Pin");
    stand.wait_for("playlist-pinned-0");
    assert!(!stand.has("playlist-pinned-3"));
    // Two pinned ones change places by the mouse.
    stand.right_click("playlist-1");
    stand.click("menu: Pin");
    stand.wait_for("playlist-pinned-1");
    let is_own = |stand: &mut Stand, card: &'static str| {
        stand.right_click(card);
        let is_own = stand.has("menu: Rename playlist");
        stand.cx.simulate_keystrokes("escape");
        is_own
    };
    assert!(is_own(&mut stand, "playlist-1"));
    stand.drag_onto("playlist-1", "playlist-0");
    stand.wait_until("it takes the other's place", |stand| is_own(stand, "playlist-0"));
    stand.drag_onto("playlist-0", "playlist-1");
    stand.wait_until("and goes back", |stand| is_own(stand, "playlist-1"));
    for _ in 0..2 {
        stand.right_click("playlist-0");
        stand.click("menu: Unpin");
        stand.cx.run_until_parked();
    }
    stand.wait_until("they go back among the others", |stand| !stand.has("playlist-pinned-0"));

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

#[gpui_kit::test]
fn what_in_a_row_takes_the_focus_keeps_it(cx: &mut TestAppContext) {
    let place = Place::new();
    let over = Arc::new(AtomicBool::new(false));
    let mut stand = open(&place, &over, cx);
    stand.wait_for("song-2");
    let has_focus = |stand: &mut Stand| stand.cx.update(|window, cx| window.focused(cx).is_some());
    stand.double_click("song-0");
    stand.wait("the first song plays", |bar| bar.is_playing);

    // Pressed to pause, it keeps the focus, as a button of 3.0.5 does, and the row shows it.
    stand.click("song-play-0");
    stand.wait("the song paused", |bar| !bar.is_playing);
    assert!(has_focus(&mut stand));

    // A press on the row itself, beside all that takes the focus, leaves Space to the player.
    let beside = stand.place("song-1", 0.97);
    stand.cx.simulate_click(beside, Modifiers::default());
    assert!(!has_focus(&mut stand));
    stand.key("space");
    stand.wait("Space plays it on", |bar| bar.is_playing);

    // The title takes it from the mouse too, and Enter opens the song's page.
    stand.click("song-name-1");
    stand.key("enter");
    assert!(matches!(stand.page(), Page::Song { .. }));
    stand.stop();
}

#[gpui_kit::test]
fn the_middle_button_scrolls_the_list_from_over_a_row(cx: &mut TestAppContext) {
    let place = Place::new();
    for at in 0..40 {
        place.add(&format!("tone {at:02}"), 40, "Ash");
    }
    let over = Arc::new(AtomicBool::new(false));
    let mut stand = open(&place, &over, cx);
    stand.cx.update(|window, cx| {
        MiddleClickAutoscroll::init(cx);
        window.refresh();
    });
    stand.wait_for("song-3");
    stand.move_on(Duration::from_millis(16));
    let top = |stand: &mut Stand| stand.cx.debug_bounds("song-3").unwrap().top();
    let before = top(&mut stand);
    let at = stand.place("song-3", 0.4);
    let (button, modifiers) = (MouseButton::Middle, Modifiers::default());
    stand.cx.simulate_event(MouseDownEvent { position: at, button, modifiers, click_count: 1, first_mouse: false });
    stand.cx.simulate_event(MouseUpEvent { position: at, button, modifiers, click_count: 1 });
    let down = at + point(px(0.0), px(100.0));
    stand.cx.simulate_event(MouseMoveEvent { position: down, pressed_button: None, modifiers });
    for _ in 0..30 {
        stand.move_on(Duration::from_millis(16));
    }
    // About 200 px a second 100 px below where it was pressed.
    let went = f32::from(before - top(&mut stand));
    assert!(went > 60.0, "{went}");
    stand.click("song-6");

    // Pressed in the page's header, which does not scroll, the list goes too.
    let before = top(&mut stand);
    let at = stand.place("songs-sort", 0.5);
    stand.cx.simulate_event(MouseDownEvent { position: at, button, modifiers, click_count: 1, first_mouse: false });
    stand.cx.simulate_event(MouseUpEvent { position: at, button, modifiers, click_count: 1 });
    let down = at + point(px(0.0), px(100.0));
    stand.cx.simulate_event(MouseMoveEvent { position: down, pressed_button: None, modifiers });
    for _ in 0..30 {
        stand.move_on(Duration::from_millis(16));
    }
    let went = f32::from(before - top(&mut stand));
    assert!(went > 60.0, "{went}");
    stand.stop();
}
