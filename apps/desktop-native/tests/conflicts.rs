//! The conflicts of the artists' names over a real library: one after another, by the mouse and the
//! keys, and what becomes of the tags.

mod stand;

use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::Duration;

use gpui_kit::{Modifiers, TestAppContext};
use nemora_core::library::{self, NameSort};
use nemora_core::tags::read_tags;
use nemora_desktop_native::navigation::Page;
use nemora_shell::app::App;
use nemora_shell::commands;
use stand::*;

/// The names of the conflict that waits for an answer.
fn asked(stand: &mut Stand) -> Option<Vec<String>> {
    let games = stand.games();
    games.read_with(stand.cx, |games, cx| Some(games.conflicts()?.read(cx).asked()?.names.clone()))
}

#[track_caller]
fn wait_for(stand: &mut Stand, names: &[&str]) {
    stand.wait_until(&format!("{names:?} are asked of"), |stand| {
        // What was picked is shown for a while.
        stand.pass(Duration::from_millis(100));
        asked(stand).is_some_and(|asked| asked == names)
    });
}

fn is_done(stand: &mut Stand) -> bool {
    stand.pass(Duration::from_millis(100));
    stand.has("conflicts-done")
}

fn artists(place: &Place) -> Vec<String> {
    let app = App::open(&place.profile()).unwrap();
    let artists = library::artists(&app.read(), NameSort::NameAsc).unwrap();
    artists.into_iter().map(|artist| artist.name).collect()
}

fn artists_of(place: &Place, song: &str) -> Vec<String> {
    read_tags(&place.0.join("music").join(format!("{song}.wav"))).unwrap().artists
}

#[gpui_kit::test]
fn the_conflicts_of_the_artists_come_one_after_another(cx: &mut TestAppContext) {
    let place = Place::new();
    place.add("d", 230, "ASH");
    place.add("e", 270, "Birch!");
    place.add("f", 310, "Cedar & Fir");
    place.add("g", 350, "Elm & Oak");
    let over = Arc::new(AtomicBool::new(false));
    let mut stand = open(&place, &over, cx);
    // The page of a name that goes is on the way back.
    stand.open(Page::Artist { id: "ASH".into() });
    stand.open(Page::Artists);
    stand.wait_for("resolve-conflicts");
    stand.click("resolve-conflicts");

    // The spelling of the most songs is the first.
    wait_for(&mut stand, &["ASH", "Ash"]);
    assert!(stand.has("conflict-0") && stand.has("conflict-1") && !stand.has("conflict-2"));
    stand.key("left");
    wait_for(&mut stand, &["Birch", "Birch!"]);
    stand.key("down");

    // One is of two artists, the other's name is as it should be.
    wait_for(&mut stand, &["Cedar", "Fir"]);
    stand.click("conflict-1");
    wait_for(&mut stand, &["Elm", "Oak"]);
    stand.click("conflict-0");
    stand.wait_until("there are no more", is_done);
    stand.click("conflicts-close");
    assert!(!stand.has("game"));
    assert_eq!(stand.page(), Page::Artists);
    let navigation = stand.shell.read_with(stand.cx, |shell, _| shell.navigation().clone());
    navigation.update(stand.cx, |navigation, cx| navigation.back(cx));
    assert_eq!(stand.page(), Page::Artist { id: "Ash".into() });

    // What was ignored does not come up again.
    stand.open(Page::Artists);
    stand.wait_for("resolve-conflicts");
    stand.click("resolve-conflicts");
    stand.wait_until("there are none", is_done);
    stand.key("escape");
    assert!(!stand.has("game"));
    stand.stop();
    assert_eq!(artists(&place), ["Ash", "Birch", "Birch!", "Cedar", "Elm & Oak", "Fir"]);
    assert_eq!(
        (artists_of(&place, "d"), artists_of(&place, "f")),
        (vec!["Ash".into()], vec!["Cedar".into(), "Fir".into()])
    );
}

#[gpui_kit::test]
fn a_conflict_left_for_later_comes_up_again(cx: &mut TestAppContext) {
    let place = Place::new();
    place.add("d", 230, "ASH");
    place.add("e", 270, "Ash.");
    place.add("f", 310, "Birch & Fir");
    let over = Arc::new(AtomicBool::new(false));
    let mut stand = open(&place, &over, cx);
    stand.open(Page::Artists);
    stand.wait_for("resolve-conflicts");
    stand.click("resolve-conflicts");
    wait_for(&mut stand, &["ASH", "Ash", "Ash."]);
    stand.key("space");
    wait_for(&mut stand, &["Birch", "Fir"]);
    // Only spellings can be of different artists.
    assert!(!stand.has("conflict-differ"));
    stand.click("conflict-later");
    stand.wait_until("the rest is for later", is_done);
    stand.click("game-close");

    stand.click("resolve-conflicts");
    wait_for(&mut stand, &["ASH", "Ash", "Ash."]);
    // More than two are picked by their numbers: the first has two songs, the others go from A to Z.
    assert!(stand.has("conflict-2"));
    stand.key("left");
    assert_eq!(asked(&mut stand).unwrap().len(), 3);
    stand.key("3");
    wait_for(&mut stand, &["Birch", "Fir"]);
    stand.key("escape");
    stand.stop();
    assert_eq!(artists(&place), ["Ash.", "Birch", "Birch & Fir"]);
}

#[gpui_kit::test]
fn the_songs_of_every_name_are_shown_by_its_button_and_pick_nothing(cx: &mut TestAppContext) {
    let place = Place::new();
    place.add("d", 230, "ASH");
    place.add("e", 270, "Cedar & Fir");
    let over = Arc::new(AtomicBool::new(false));
    let mut stand = open(&place, &over, cx);
    stand.open(Page::Artists);
    stand.wait_for("resolve-conflicts");
    stand.click("resolve-conflicts");
    let names = ["ASH", "Ash"];
    wait_for(&mut stand, &names);

    // Ash has `a` and `c`, ASH has `d`. From one to the other by the button under the window's edge.
    stand.click("conflict-songs-0");
    stand.wait_for("conflict-song-1");
    assert!(!stand.has("conflict-song-2"));
    stand.click("conflict-songs-1");
    stand.wait_until("the songs of the other name", |stand| !stand.has("conflict-song-1"));
    assert!(stand.has("conflict-song-0"));

    // Neither the keys that pick nor the mouse on a card do so while songs are shown.
    for key in ["left", "right", "down", "space", "1"] {
        stand.key(key);
        assert!(stand.has("conflict-songs-window"), "{key}");
    }
    let card = stand.place("conflict-0", 0.1);
    stand.cx.simulate_click(card, Modifiers::default());
    assert!(!stand.has("conflict-songs-window"));
    stand.pass(Duration::from_secs(1));
    assert_eq!(asked(&mut stand).unwrap(), names);

    // Escape closes the songs first, and the button of the window does.
    stand.click("conflict-songs-0");
    stand.wait_for("conflict-songs-window");
    stand.key("escape");
    assert!(!stand.has("conflict-songs-window") && stand.has("game"));
    stand.click("conflict-songs-0");
    stand.wait_for("conflict-songs-window");
    stand.click("conflict-songs-close");
    assert!(!stand.has("conflict-songs-window") && stand.has("game"));

    // The keys pick again. Of a name of several artists only those there are have songs to show.
    stand.key("left");
    wait_for(&mut stand, &["Cedar", "Fir"]);
    assert!(!stand.has("conflict-songs-1") && !stand.has("conflict-songs-2"));
    stand.click("conflict-songs-0");
    stand.wait_for("conflict-song-0");
    assert!(!stand.has("conflict-song-1"));
    stand.key("escape");
    stand.key("escape");
    assert!(!stand.has("game"));
    stand.stop();
    assert_eq!(artists(&place), ["Ash", "Birch", "Cedar & Fir"]);
}

fn loved(stand: &mut Stand) -> Vec<String> {
    let mut loved: Vec<_> = stand.with_app(|app| commands::liked_artists(&app.read()).unwrap()).into_iter().collect();
    loved.sort();
    loved
}

#[gpui_kit::test]
fn a_heart_goes_to_those_who_take_the_place(cx: &mut TestAppContext) {
    let place = Place::new();
    place.add("d", 230, "ASH");
    place.add("e", 270, "Birch!");
    place.add("f", 310, "Cedar & Fir");
    place.add("g", 350, "Elm");
    let over = Arc::new(AtomicBool::new(false));
    let mut stand = open(&place, &over, cx);
    stand.open(Page::Artists);
    stand.wait_for("artist-5");
    // From A to Z: Ash, ASH, Birch, Birch!, Cedar & Fir, Elm. The two that go are loved, and Elm is.
    for artist in ["ASH", "Cedar & Fir", "Elm"] {
        let at = stand.with_app(|app| {
            let artists = library::artists(&app.read(), NameSort::NameAsc).unwrap();
            artists.iter().position(|row| row.name == artist).unwrap()
        });
        stand.right_click(["artist-0", "artist-1", "artist-2", "artist-3", "artist-4", "artist-5"][at]);
        stand.click("menu: Add artist to favorites");
    }
    stand.wait_until("the hearts are kept", |stand| loved(stand) == ["ASH", "Cedar & Fir", "Elm"]);

    stand.click("resolve-conflicts");
    wait_for(&mut stand, &["ASH", "Ash"]);
    // Ash has more songs and stays; of the Birches nobody is loved, whoever stays.
    stand.key("left");
    wait_for(&mut stand, &["Birch", "Birch!"]);
    assert_eq!(loved(&mut stand), ["Ash", "Cedar & Fir", "Elm"]);
    stand.key("left");
    wait_for(&mut stand, &["Cedar", "Fir"]);
    assert_eq!(loved(&mut stand), ["Ash", "Cedar & Fir", "Elm"]);
    // Whoever loved the two together loves both.
    stand.click("conflict-1");
    stand.wait_until("there are no more", is_done);
    assert_eq!(loved(&mut stand), ["Ash", "Cedar", "Elm", "Fir"]);
    stand.stop();
}
