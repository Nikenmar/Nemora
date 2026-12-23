//! The tierlists over a real library: made, arranged by the mouse and the keys, kept and deleted.

mod stand;

use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::Duration;

use gpui_kit::{Modifiers, TestAppContext, px, size};
use nemora_app::songs::song_sort;
use nemora_core::elo::{self, Winner};
use nemora_core::library::{self, SongScope};
use nemora_core::playlists;
use nemora_desktop_native::layers::Tips;
use nemora_desktop_native::navigation::Page;
use nemora_shell::app::App;
use serde_json::Value;
use stand::*;

/// The id of a card, or of a button on it, for the song with this title.
fn of(part: &str, place: &Place, title: &str) -> &'static str {
    format!("{part}-{}", song(place, title)).leak()
}

fn song(place: &Place, title: &str) -> String {
    let app = App::open(&place.profile()).unwrap();
    let songs = library::songs(&app.read(), &SongScope::All, &song_sort(None, ""), 0, 10).unwrap();
    songs.rows.into_iter().find(|song| song.title == title).unwrap().song_id
}

/// The tierlist with this name as it is in the library.
fn kept(place: &Place, name: &str) -> Option<Value> {
    let app = App::open(&place.profile()).unwrap();
    let lists = playlists::tierlists(&app.read()).unwrap();
    lists.into_iter().map(|(_, list)| list).find(|list| list["name"] == name)
}

/// The titles in each tier of the tierlist as it is in the library.
fn ranked(place: &Place, name: &str) -> Vec<Vec<String>> {
    let titles: Vec<(String, &str)> = ["a", "b", "c"].map(|title| (song(place, title), title)).into();
    let title = |id: &Value| titles.iter().find(|(song, _)| id == song).map_or("?", |(_, title)| title).to_owned();
    let list = kept(place, name).unwrap();
    let tiers = list["tiers"].as_array().unwrap().iter();
    tiers.map(|tier| tier["items"].as_array().unwrap().iter().map(title).collect()).collect()
}

/// Waits until the tiers hold these songs in the library.
#[track_caller]
fn wait_ranked(stand: &mut Stand, place: &Place, name: &str, tiers: &[&[&str]]) {
    stand.wait_until(&format!("{tiers:?} is kept"), |stand| {
        stand.cx.executor().advance_clock(Duration::from_millis(500));
        let is = ranked(place, name);
        is.iter().zip(tiers).all(|(is, wanted)| is == wanted)
            && is[tiers.len().min(is.len())..].iter().all(Vec::is_empty)
    });
}

/// Makes the tierlist `Aurora` of the folder with the three songs, and opens it.
fn make(stand: &mut Stand) {
    stand.open(Page::Tierlists);
    stand.wait_for("tierlist-0");
    stand.click("tierlist-add");
    stand.wait_for("tier-folder-0");
    stand.cx.simulate_input(" Aurora ");
    stand.click("tier-folder-0");
    stand.click("tier-sources-save");
    stand.wait_for("tier-pool");
    // Room for every tier with the pool below them.
    stand.cx.simulate_resize(size(px(1600.0), px(1300.0)));
}

#[gpui_kit::test]
fn a_tierlist_is_made_renamed_and_deleted(cx: &mut TestAppContext) {
    let place = Place::new();
    let over = Arc::new(AtomicBool::new(false));
    let mut stand = open(&place, &over, cx);
    stand.open(Page::Tierlists);
    stand.wait_for("tierlist-0");

    // A name and something to make it of are needed.
    stand.click("tierlist-add");
    stand.wait_for("tier-folder-0");
    stand.click("tier-sources-save");
    assert_eq!(stand.notices().len(), 1);
    stand.cx.simulate_input("Aurora");
    stand.click("tier-sources-save");
    assert_eq!(stand.notices().len(), 2);
    assert!(stand.has("tier-sources-save") && kept(&place, "Aurora").is_none());
    stand.click("tier-folder-0");
    stand.click("tier-sources-save");
    stand.wait_for("tier-pool");
    assert!(!stand.has("tier-sources-save"));
    let Page::Tierlist { id } = stand.page() else { panic!("the new tierlist is not open") };
    // The songs wait below the tiers, and only what is in view is drawn.
    stand.cx.simulate_resize(size(px(1600.0), px(1300.0)));
    stand.wait_for(of("tier-card", &place, "a"));

    // Its tiers are named, added and taken away.
    let tiers = kept(&place, "Aurora").unwrap()["tiers"].as_array().unwrap().len();
    stand.click("tier-add");
    let last = format!("tier-band-{tiers}").leak();
    stand.wait_for(last);
    stand.click("tier-band-0");
    stand.cx.simulate_keystrokes("ctrl-a");
    stand.cx.simulate_input("Gems");
    stand.cx.simulate_keystrokes("enter");
    let over_it = stand.place(last, 0.5);
    stand.cx.simulate_mouse_move(over_it, None, Modifiers::default());
    stand.click(format!("tier-remove-{}", tiers - 1).leak());
    stand.wait_until("its tiers are kept", |stand| {
        stand.cx.executor().advance_clock(Duration::from_millis(500));
        let list = kept(&place, "Aurora").unwrap();
        list["tiers"][0]["name"] == "Gems" && list["tiers"].as_array().unwrap().len() == tiers
    });

    // Deleted from its own page, it gives way to the list.
    stand.click("tier-more");
    stand.click("menu: Delete tierlist");
    stand.wait_for("delete-tierlist");
    stand.click("delete-tierlist");
    stand.wait_until("the list is open", |stand| stand.page() == Page::Tierlists);
    stand.wait_until("it is gone", |stand| stand.has("tierlist-0") && !stand.has("tierlist-1"));
    assert!(kept(&place, "Aurora").is_none() && kept(&place, "best").is_some());
    // Going back to it finds nothing, and writes nothing.
    stand.open(Page::Tierlist { id });
    stand.cx.executor().advance_clock(Duration::from_secs(1));
    assert!(!stand.has("tier-pool") && kept(&place, "Aurora").is_none());
    stand.stop();
}

#[gpui_kit::test]
fn songs_are_ranked_by_the_mouse_and_by_the_keys(cx: &mut TestAppContext) {
    let place = Place::new();
    let over = Arc::new(AtomicBool::new(false));
    let mut stand = open(&place, &over, cx);
    make(&mut stand);
    let [a, b, c] = ["a", "b", "c"].map(|title| of("tier-card", &place, title));
    stand.wait_for(a);

    // By the mouse: onto a tier, after another card, and back into the pool.
    stand.drag_onto(a, "tier-0");
    wait_ranked(&mut stand, &place, "Aurora", &[&["a"]]);
    stand.drag_onto(b, "tier-0");
    wait_ranked(&mut stand, &place, "Aurora", &[&["a", "b"]]);
    stand.drag_onto(b, a);
    wait_ranked(&mut stand, &place, "Aurora", &[&["b", "a"]]);
    stand.drag_onto(b, "tier-pool");
    wait_ranked(&mut stand, &place, "Aurora", &[&["a"]]);

    // By the keys, from the card that was clicked.
    stand.click(c);
    stand.cx.simulate_keystrokes("2");
    wait_ranked(&mut stand, &place, "Aurora", &[&["a"], &["c"]]);
    stand.cx.simulate_keystrokes("1 shift-left");
    wait_ranked(&mut stand, &place, "Aurora", &[&["c", "a"]]);
    stand.cx.simulate_keystrokes("right 3 up 0");
    wait_ranked(&mut stand, &place, "Aurora", &[&[], &[], &["a"]]);

    // A card out of view keeps the keyboard.
    stand.click(a);
    stand.cx.simulate_resize(size(px(1600.0), px(420.0)));
    stand.wheel("tier-0", 5_000.0);
    let (card, pool) = (stand.place(a, 0.5), stand.place("tier-pool", 0.5));
    assert!(card.y < px(0.0) && pool.y > px(0.0), "{card:?} is scrolled away and {pool:?} is seen");
    stand.cx.simulate_keystrokes("2");
    wait_ranked(&mut stand, &place, "Aurora", &[&[], &["a"]]);
    stand.cx.simulate_keystrokes("3");
    wait_ranked(&mut stand, &place, "Aurora", &[&[], &[], &["a"]]);
    stand.cx.simulate_resize(size(px(1600.0), px(1300.0)));

    // Leaving the page at once loses nothing.
    stand.click(b);
    stand.cx.simulate_keystrokes("1");
    stand.open(Page::Songs);
    assert!(!stand.has("tier-pool"));
    wait_ranked(&mut stand, &place, "Aurora", &[&["b"], &[], &["a"]]);
    stand.stop();
}

#[gpui_kit::test]
fn cards_play_and_leave_the_shuffle_and_the_tierlist(cx: &mut TestAppContext) {
    let place = Place::new();
    let over = Arc::new(AtomicBool::new(false));
    // `Liked` holds two of the songs.
    let (first, second) = (song(&place, "a"), song(&place, "c"));
    let id = {
        let app = App::open(&place.profile()).unwrap();
        app.write(|db| {
            let liked = playlists::create(db, "Liked")?;
            playlists::add(db, &liked, &[(first.clone(), None), (second.clone(), None)], None)?;
            let list = serde_json::json!({
                "name": "Aurora", "sourcePlaylistIds": [liked],
                "tiers": [{ "tierId": "s", "name": "S", "items": [second] }, { "tierId": "a", "name": "A", "items": [] }],
            });
            playlists::save_tierlist(db, None, &list)
        })
        .unwrap()
    };
    let mut stand = open(&place, &over, cx);
    stand.open(Page::Tierlist { id });
    let [a, c] = ["a", "c"].map(|title| of("tier-card", &place, title));
    stand.wait_for(a);
    assert!(stand.has(c));

    // The whole tierlist plays, the best first. A card has its button while the mouse is on it.
    let play = of("tier-play", &place, "c");
    assert!(!stand.has(play));
    let over_it = stand.place(c, 0.5);
    stand.cx.simulate_mouse_move(over_it, None, Modifiers::default());
    stand.click(play);
    stand.wait("the song of the card plays", |bar| title(bar) == "c" && bar.is_playing);
    // Another card says what its button does, though the one of the song that plays has a button too.
    let other = of("tier-play", &place, "a");
    let over_it = stand.place(a, 0.5);
    stand.cx.simulate_mouse_move(over_it, None, Modifiers::default());
    let over_button = stand.place(other, 0.5);
    stand.cx.simulate_mouse_move(over_button, None, Modifiers::default());
    stand.cx.executor().advance_clock(Duration::from_millis(700));
    let tips = stand.cx.update(|_, cx| Tips::of_app(cx));
    let said = stand.cx.update(|_, cx| tips.read(cx).shown().cloned());
    assert_eq!(said.as_deref(), Some("Play track"));

    stand.click(play);
    stand.wait("a second press stops it", |bar| !bar.is_playing);
    stand.click("next");
    stand.wait("the pool comes after the tiers", |bar| title(bar) == "a");

    // Out of Smart Shuffle by the menu, and back by a click while songs are chosen for it.
    stand.right_click(c);
    stand.click("menu: Keep out of Smart Shuffle");
    let out = |place: &Place| kept(place, "Aurora").unwrap()["shuffleExcluded"].as_array().map_or(0, Vec::len);
    stand.wait_until("it is out", |stand| {
        stand.cx.executor().advance_clock(Duration::from_millis(500));
        out(&place) == 1
    });
    stand.click("tier-exclusions");
    stand.click(c);
    stand.click("tier-exclusions");
    stand.wait_until("it is in again", |stand| {
        stand.cx.executor().advance_clock(Duration::from_millis(500));
        out(&place) == 0
    });

    // A ranked song leaves the board together with the playlist it came from.
    stand.right_click(c);
    stand.click("menu: Remove from tierlist");
    stand.wait_until("its card is gone", |stand| !stand.has(c) && stand.has(a));
    wait_ranked(&mut stand, &place, "Aurora", &[&[]]);
    stand.stop();
}

#[gpui_kit::test]
fn what_the_duels_say_moves_a_song(cx: &mut TestAppContext) {
    let place = Place::new();
    for (name, half_period) in [("d", 90), ("e", 130)] {
        place.add(name, half_period, "Cedar");
    }
    let [a, b, c, d, e] = ["a", "b", "c", "d", "e"].map(|title| song(&place, title));
    {
        let app = App::open(&place.profile()).unwrap();
        app.write(|db| {
            for _ in 0..5 {
                for other in [&a, &b, &c] {
                    elo::submit(db, &d, other, Winner::A)?;
                    elo::submit(db, &e, other, Winner::A)?;
                }
            }
            let list = serde_json::json!({
                "name": "Aurora", "influencesShuffle": true,
                "tiers": [
                    { "tierId": "s", "name": "S", "items": [a, b, c] },
                    { "tierId": "b", "name": "B", "items": [d, e] },
                ],
            });
            playlists::save_tierlist(db, None, &list)
        })
        .unwrap();
    }
    let over = Arc::new(AtomicBool::new(false));
    let mut stand = open(&place, &over, cx);
    stand.open(Page::Tierlists);
    stand.wait_for("tier-suggestions");
    stand.click("tier-suggestions");
    stand.wait_for("tier-move-1");
    assert!(!stand.has("tier-move-2"));

    // One is taken, the other is never offered again.
    stand.click("tier-move-0");
    stand.wait_until("one is left", |stand| !stand.has("tier-move-1"));
    stand.click("tier-stay-0");
    stand.wait_until("none is left", |stand| !stand.has("tier-move-0"));
    let count = |tier: usize| kept(&place, "Aurora").unwrap()["tiers"][tier]["items"].as_array().unwrap().len();
    assert_eq!((count(0), count(1)), (4, 1));
    // The button that was pressed is gone with its line, and the keyboard still closes the dialog.
    stand.cx.simulate_keystrokes("escape");
    assert!(!stand.has("prompt-close"));
    stand.click("tier-suggestions");
    stand.wait_until("the dialog is open again", |stand| stand.has("prompt-close"));
    assert!(!stand.has("tier-move-0"));
    stand.stop();
}
