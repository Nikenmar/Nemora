//! The taste map over a real library: songs found and picked on it, played, kept and gone between.

mod stand;

use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::Duration;

use gpui_kit::{
    Modifiers, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, Point, TestAppContext, point,
};
use nemora_app::songs::song_sort;
use nemora_core::library::{self, SongScope};
use nemora_core::playlists;
use nemora_core::tastemap::{self, TasteMap};
use nemora_desktop_native::css::css;
use nemora_desktop_native::navigation::Page;
use nemora_shell::app::App;
use nemora_shell::tastemap::saved;
use stand::*;

/// The least room round the map when all of it is shown, in CSS pixels.
const PAD: f32 = 28.0;
const NONE: Modifiers = Modifiers { control: false, alt: false, shift: false, platform: false, function: false };

/// A library with an island: five songs of Ash beside the one of Birch.
fn island() -> Place {
    let place = Place::new();
    for (name, half_period) in [("d", 230), ("e", 270), ("f", 310)] {
        place.add(name, half_period, "Ash");
    }
    place
}

fn map(place: &Place) -> TasteMap {
    saved(&place.profile()).expect("the map is kept")
}

fn id_of(place: &Place, title: &str) -> String {
    let app = App::open(&place.profile()).unwrap();
    let songs = library::songs(&app.read(), &SongScope::All, &song_sort(None, ""), 0, 10).unwrap().rows;
    songs.into_iter().find(|song| song.title == title).expect("the song is in the library").song_id
}

/// What the map keeps of a song. Its title is not.
fn song(place: &Place, title: &str) -> tastemap::Point {
    let id = id_of(place, title);
    map(place).points.into_iter().find(|song| song.song_id == id).expect("the song is on the map")
}

/// Opens the map and waits until its songs have come up.
fn begin(stand: &mut Stand) {
    stand.open(Page::TasteMap);
    stand.wait_for("taste-map-small");
    stand.move_on(Duration::from_secs(1));
}

/// Where a song is on the screen while the whole map is shown.
fn whereabouts(stand: &mut Stand, place: &Place, title: &str) -> Point<Pixels> {
    stand.cx.run_until_parked();
    let bounds = stand.cx.debug_bounds("taste-map").unwrap();
    let song = song(place, title);
    let side = bounds.size.width.min(bounds.size.height) - css(PAD) * 2.0;
    bounds.center() + point(side * (song.x - 0.5) as f32, side * (song.y - 0.5) as f32)
}

fn press(stand: &mut Stand, position: Point<Pixels>, button: MouseButton, modifiers: Modifiers) {
    stand.cx.simulate_event(MouseMoveEvent { position, pressed_button: None, modifiers });
    stand.cx.simulate_event(MouseDownEvent { position, button, modifiers, click_count: 1, first_mouse: false });
    stand.cx.simulate_event(MouseUpEvent { position, button, modifiers, click_count: 1 });
    stand.cx.run_until_parked();
}

fn click_song(stand: &mut Stand, place: &Place, title: &str, modifiers: Modifiers) {
    let at = whereabouts(stand, place, title);
    press(stand, at, MouseButton::Left, modifiers);
}

/// Opens the menu of a song and chooses from it.
fn choose(stand: &mut Stand, place: &Place, title: &str, item: &'static str) {
    let at = whereabouts(stand, place, title);
    press(stand, at, MouseButton::Right, NONE);
    stand.wait_for(item);
    stand.click(item);
}

/// Saves the songs picked and tells how the playlist is called and what is on it.
fn keep(stand: &mut Stand, place: &Place) -> (String, Vec<String>) {
    let lists = |place: &Place| {
        let app = App::open(&place.profile()).unwrap();
        playlists::list(&app.read()).unwrap()
    };
    let before: Vec<String> = lists(place).into_iter().map(|list| list.id).collect();
    stand.click("taste-map-save");
    stand.wait_until("the playlist is kept", |_| lists(place).len() > before.len());
    let list = lists(place).into_iter().find(|list| !before.contains(&list.id)).unwrap();
    let app = App::open(&place.profile()).unwrap();
    let mut songs: Vec<String> =
        playlists::items(&app.read(), &list.id, false).unwrap().into_iter().map(|song| song.title).collect();
    songs.sort();
    (list.name, songs)
}

#[gpui_kit::test]
fn an_island_is_picked_played_and_kept(cx: &mut TestAppContext) {
    let (place, over) = (island(), Arc::new(AtomicBool::new(false)));
    let mut stand = open(&place, &over, cx);
    begin(&mut stand);
    assert!(!stand.has("taste-map-sum"));

    click_song(&mut stand, &place, "d", NONE);
    assert!(stand.has("taste-map-sum"));
    let (name, songs) = keep(&mut stand, &place);
    assert_eq!((name.as_str(), songs.join(" ").as_str()), ("Ash", "a c d e f"));
    stand.wait_until("the playlist is told of", |stand| {
        stand.notices().iter().any(|said| said == "Saved as the playlist Ash")
    });

    stand.click("taste-map-play");
    stand.wait("Smart Shuffle plays the island", |bar| bar.is_smart && bar.is_playing);
    let bar = stand.bar();
    assert_eq!(bar.queue.songs.len(), 5);

    // Escape lets go of what is picked.
    let at = stand.place("taste-map", 0.02);
    press(&mut stand, at, MouseButton::Left, NONE);
    assert!(!stand.has("taste-map-sum"));
    click_song(&mut stand, &place, "e", NONE);
    assert!(stand.has("taste-map-sum"));
    stand.key("escape");
    assert!(!stand.has("taste-map-sum"));
    stand.stop();
}

#[gpui_kit::test]
fn songs_are_drawn_round_and_added(cx: &mut TestAppContext) {
    let (place, over) = (island(), Arc::new(AtomicBool::new(false)));
    let mut stand = open(&place, &over, cx);
    begin(&mut stand);

    // Round all of them with the lasso.
    stand.click("chip: Lasso");
    let bounds = stand.cx.debug_bounds("taste-map").unwrap();
    let inset = bounds.dilate(css(-4.0));
    let round = [inset.origin, inset.top_right(), inset.bottom_right(), inset.bottom_left()];
    let (button, modifiers) = (MouseButton::Left, NONE);
    let held = MouseDownEvent { position: round[0], button, modifiers, click_count: 1, first_mouse: false };
    stand.cx.simulate_event(held);
    for position in round {
        stand.cx.simulate_event(MouseMoveEvent { position, pressed_button: Some(button), modifiers });
    }
    stand.cx.simulate_event(MouseUpEvent { position: round[3], button, modifiers, click_count: 1 });
    let (name, songs) = keep(&mut stand, &place);
    assert_eq!((name.as_str(), songs.join(" ").as_str()), ("From the taste map", "a b c d e f"));
    stand.click("taste-map-clear");
    assert!(!stand.has("taste-map-sum"));

    // Shift adds an island to what is picked.
    stand.click("chip: Island");
    click_song(&mut stand, &place, "b", NONE);
    click_song(&mut stand, &place, "a", Modifiers { shift: true, ..NONE });
    stand.click("taste-map-play");
    stand.wait("all of them play", |bar| bar.is_playing && bar.queue.songs.len() == 6);
    stand.stop();
}

#[gpui_kit::test]
fn a_song_is_found_and_the_map_takes_the_window(cx: &mut TestAppContext) {
    let (place, over) = (island(), Arc::new(AtomicBool::new(false)));
    let mut stand = open(&place, &over, cx);
    begin(&mut stand);

    stand.click("taste-map-search");
    stand.cx.simulate_input("bir");
    assert!(stand.has("found: b"));
    stand.key("escape");
    assert!(!stand.has("found: b"));
    stand.cx.simulate_input("bir");
    stand.key("enter");
    assert!(!stand.has("found: b"));
    stand.move_on(Duration::from_secs(1));
    // The camera stands over it: its card is under the middle of the map.
    let (card, map) = (stand.place("taste-map-song", 0.5), stand.place("taste-map", 0.5));
    assert!((card.x - map.x).abs() < css(1.0), "{card:?} {map:?}");

    stand.click("taste-map-full-screen");
    assert!(stand.has("taste-map") && !stand.has("play-pause"));
    stand.key("escape");
    assert!(stand.has("taste-map") && stand.has("play-pause"));
    assert_eq!(stand.page(), Page::TasteMap);
    stand.stop();
}

#[gpui_kit::test]
fn a_journey_goes_from_song_to_song(cx: &mut TestAppContext) {
    let (place, over) = (island(), Arc::new(AtomicBool::new(false)));
    let mut stand = open(&place, &over, cx);
    begin(&mut stand);

    choose(&mut stand, &place, "c", "menu: Play now");
    stand.wait("the song plays", |bar| title(bar) == "c" && bar.is_playing);

    choose(&mut stand, &place, "a", "menu: Start a journey here");
    assert!(stand.has("taste-map-journey") && !stand.has("taste-map-journey-play"));
    choose(&mut stand, &place, "f", "menu: End the journey here");
    stand.wait_for("taste-map-journey-play");
    stand.click("taste-map-journey-play");
    let bar = stand.wait("the journey plays", |bar| title(bar) == "a" && bar.is_playing);
    let songs: Vec<&str> = bar.queue.songs.iter().map(|song| song.split(':').next().unwrap()).collect();
    assert_eq!(songs.first(), Some(&id_of(&place, "a").as_str()));
    assert_eq!(songs.last(), Some(&id_of(&place, "f").as_str()));
    stand.click("taste-map-journey-clear");
    assert!(!stand.has("taste-map-journey"));

    choose(&mut stand, &place, "e", "menu: Radio from here");
    let bar = stand.wait("the radio plays", |bar| title(bar) == "e" && bar.is_playing);
    assert_eq!(bar.queue.songs.len(), 6);
    stand.stop();
}

#[gpui_kit::test]
fn an_island_is_given_a_name(cx: &mut TestAppContext) {
    let (place, over) = (island(), Arc::new(AtomicBool::new(false)));
    let mut stand = open(&place, &over, cx);
    begin(&mut stand);

    // Smart Shuffle is told what it leans to by the name of the island.
    let leans_to = |stand: &mut Stand| {
        stand.click("taste-map-lean");
        stand.bar().steering.lens_name
    };
    click_song(&mut stand, &place, "d", NONE);
    stand.click("taste-map-rename");
    stand.cx.simulate_input("Rain - 0");
    stand.key("enter");
    assert!(stand.has("taste-map-rename"));
    stand.wait_until("the island has the name", |stand| leans_to(stand).as_deref() == Some("Rain - 0"));

    // An empty one gives its own back.
    stand.click("taste-map-rename");
    stand.key("ctrl-a");
    stand.key("backspace");
    stand.key("enter");
    stand.wait_until("the island has its own name", |stand| leans_to(stand).as_deref() == Some("Ash"));
    stand.stop();
}
