//! The duels over a real library: picked by the keys and the mouse, heard, earned, and played as a
//! tournament.

mod stand;

use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::Duration;

use gpui_kit::TestAppContext;
use nemora_app::json;
use nemora_core::{elo, playlists, tournament};
use nemora_desktop_native::duels::{Bracket, Pair};
use nemora_desktop_native::player::Bar;
use nemora_shell::app::App;
use stand::*;

/// A profile where the user has put every song into a tierlist: only songs they know are in a duel.
fn known(others: &[&str]) -> Place {
    let place = Place::new();
    for (at, name) in others.iter().enumerate() {
        place.add(name, 60 + at as u32 * 20, name);
    }
    let songs = songs(&place);
    let tierlist = serde_json::json!({ "name": "known", "tiers": [{ "tierId": "s", "name": "S", "items": songs }] });
    let app = App::open(&place.profile()).unwrap();
    app.write(|db| playlists::save_tierlist(db, None, &tierlist)).unwrap();
    place
}

fn songs(place: &Place) -> Vec<String> {
    tournament::eligible(&App::open(&place.profile()).unwrap().read()).unwrap()
}

fn pair(stand: &mut Stand) -> Pair {
    let games = stand.games();
    games.read_with(stand.cx, |games, cx| games.duel().unwrap().read(cx).pair().clone())
}

fn bracket(stand: &mut Stand) -> Bracket {
    let games = stand.games();
    games.read_with(stand.cx, |games, cx| games.duel().unwrap().read(cx).bracket().clone())
}

fn is_voting(stand: &mut Stand) -> bool {
    let games = stand.games();
    games.read_with(stand.cx, |games, cx| games.duel().is_some_and(|duel| duel.read(cx).is_voting()))
}

/// The title of the song heard for the duel.
fn heard(stand: &mut Stand) -> Option<String> {
    let games = stand.games();
    let song = games.read_with(stand.cx, |games, cx| {
        let sampler = games.duel()?.read(cx).sampler().read(cx);
        sampler.heard().map(str::to_owned)
    })?;
    pair(stand).sides.into_iter().find(|side| side.id == song).map(|side| side.title.to_string())
}

/// The songs with a rating: how many duels each has played, and the rating.
fn rated(place: &Place) -> Vec<(String, i64, f64)> {
    let ratings = elo::ratings(&App::open(&place.profile()).unwrap().read()).unwrap();
    ratings.into_iter().map(|(song, rating)| (song, rating.games, rating.rating)).collect()
}

fn set(stand: &mut Stand, key: &'static str, value: &str) {
    let deck = stand.shell.read_with(stand.cx, |shell, _| shell.deck().clone());
    let value = json::parse(value).unwrap();
    deck.read_with(stand.cx, |deck, _| deck.live().unwrap().set("duels", key, value));
}

#[gpui_kit::test]
fn a_duel_is_decided_by_the_keys(cx: &mut TestAppContext) {
    let (place, over) = (known(&[]), Arc::new(AtomicBool::new(false)));
    let mut stand = open(&place, &over, cx);
    stand.click("dock-duel");
    stand.wait_for("duel-left");
    assert!(!stand.has("dock-duel"), "the button is away while the duel is open");
    let first = pair(&mut stand);
    let [left, right] = first.sides.clone();
    assert_ne!(left.id, right.id);

    stand.key("right");
    stand.wait_until("the pick is written", |_| rated(&place).len() == 2);
    let ratings = rated(&place);
    let of = |song: &str| ratings.iter().find(|(id, ..)| id == song).unwrap().2;
    assert!(of(&right.id) > 1200.0 && of(&left.id) < 1200.0);
    assert!(!is_voting(&mut stand), "the outcome is shown");
    stand.pass(Duration::from_millis(900));
    assert!(!is_voting(&mut stand));
    stand.pass(Duration::from_millis(200));
    assert!(is_voting(&mut stand), "and then the next duel");
    let games: i64 = pair(&mut stand).sides.iter().map(|side| side.games).sum();
    assert!(games > 0, "one of three songs has played already");

    // Enter does not wait for the second to pass.
    stand.key("left");
    stand.wait_until("the second pick is written", |stand| {
        rated(&place).iter().map(|(_, games, _)| games).sum::<i64>() == 4 && !is_voting(stand)
    });
    stand.key("enter");
    stand.wait_until("the third duel", is_voting);

    // Put away, it waits as it is, with a dot on its button.
    let third = pair(&mut stand);
    stand.key("escape");
    assert!(!stand.has("duel-left") && stand.has("dock-duel-dot"));
    stand.key("right");
    stand.pass(Duration::from_secs(2));
    assert_eq!(rated(&place).iter().map(|(_, games, _)| games).sum::<i64>(), 4, "the keys are the window's again");
    stand.click("dock-duel");
    assert!(stand.has("duel-left"));
    assert_eq!(pair(&mut stand), third);

    // Closed, it is over.
    stand.click("game-close");
    assert!(!stand.has("duel-left") && !stand.has("dock-duel-dot") && stand.has("dock-duel"));
}

#[gpui_kit::test]
fn a_duel_needs_two_songs_the_user_knows(cx: &mut TestAppContext) {
    // Only `b` is in a tierlist.
    let (place, over) = (Place::new(), Arc::new(AtomicBool::new(false)));
    let mut stand = open(&place, &over, cx);
    stand.click("dock-duel");
    stand.wait_until("it is told", |stand| !stand.notices().is_empty());
    assert!(!stand.has("game") && stand.has("dock-duel"));
}

#[gpui_kit::test]
fn the_songs_of_a_duel_are_heard_apart_from_the_player(cx: &mut TestAppContext) {
    let (place, over) = (known(&[]), Arc::new(AtomicBool::new(false)));
    let mut stand = open(&place, &over, cx);
    stand.double_click("song-0");
    stand.wait("a song plays", |bar| bar.is_playing && seconds(bar) > 0.1);
    stand.click("dock-duel");
    stand.wait_for("duel-left");
    let sides = pair(&mut stand).sides.map(|side| side.title.to_string());

    stand.key("space");
    assert_eq!(heard(&mut stand).as_ref(), Some(&sides[0]), "the left one first");
    let paused = |bar: &Bar| !bar.is_playing;
    stand.wait("the player gives way", paused);
    stand.key("space");
    assert_eq!(heard(&mut stand).as_ref(), Some(&sides[1]), "and then the other");
    stand.key("space");
    assert_eq!(heard(&mut stand).as_ref(), Some(&sides[0]));

    // The button on the cover stops the song it plays, and is no vote.
    stand.click("duel-left-play");
    assert_eq!(heard(&mut stand), None);
    stand.click("duel-right-play");
    assert_eq!(heard(&mut stand).as_ref(), Some(&sides[1]));
    assert!(is_voting(&mut stand));

    // It starts a third into its twenty seconds and is over with the file. The player stays as it is.
    let position = |stand: &mut Stand| {
        let games = stand.games();
        games.read_with(stand.cx, |games, cx| games.duel().unwrap().read(cx).sampler().read(cx).audition().position())
    };
    stand.wait_until("it sounds", |stand| position(stand) > 6.6);
    assert!(position(&mut stand) < 9.0);
    assert!(paused(&stand.bar()));

    // What is heard goes with the window.
    stand.key("escape");
    assert_eq!(heard(&mut stand), None);
    assert!(paused(&stand.bar()), "the player is not taken up again");
}

#[gpui_kit::test]
fn an_earned_duel_comes_first_and_is_used_up(cx: &mut TestAppContext) {
    let (place, over) = (known(&[]), Arc::new(AtomicBool::new(false)));
    let mut stand = open(&place, &over, cx);
    let songs = songs(&place);
    let song = songs[1].clone();
    // The song of the first ticket is gone from the library.
    let tickets = format!(
        r#"[{{"anchorSongId":"gone","earnedAt":1}},{{"anchorSongId":"{song}","earnedAt":2}},
            {{"anchorSongId":"{}","earnedAt":3}}]"#,
        songs[2]
    );
    set(&mut stand, "pendingDuelTickets", &tickets);
    set(&mut stand, "pendingDuels", "3");
    let waiting = |count: usize| move |bar: &Bar| bar.settings.waiting_duels == count;
    stand.wait("three earned duels", waiting(3));
    // Earned duels hang no count over the button (the user's word, 2026-12-18).
    assert!(!stand.has("dock-duel-count"));

    stand.click("dock-duel");
    stand.wait_for("duel-left");
    assert_eq!(pair(&mut stand).around.as_ref(), Some(&song));
    stand.wait("the ticket without a song is gone", waiting(2));
    // A series goes on while duels are skipped too.
    stand.click("duel-series");
    stand.click("eloDuels.tooClose");
    stand.wait("the duel is used up", waiting(1));
    stand
        .wait_until("the next earned duel", |stand| is_voting(stand) && pair(stand).around.as_ref() == Some(&songs[2]));
    let drawn = rated(&place);
    assert!(drawn.len() == 2 && drawn.iter().all(|(_, games, _)| *games == 1), "too close is a draw: {drawn:?}");
    stand.key("down");
    stand.wait("no more earned duels", waiting(0));
    stand.wait_until("a duel of any songs", is_voting);
    assert_eq!(rated(&place).iter().map(|(_, games, _)| games).sum::<i64>(), 2, "undecided is no game");
}

#[gpui_kit::test]
fn a_tournament_goes_on_to_its_champion(cx: &mut TestAppContext) {
    let (place, over) = (known(&["d", "e", "f", "g", "h"]), Arc::new(AtomicBool::new(false)));
    let mut stand = open(&place, &over, cx);
    stand.click("dock-duel");
    stand.wait_for("duel-left");
    stand.click("duel-views: Tournament");
    stand.wait_for("tournament-8");
    stand.wait_until("the songs are counted", |stand| bracket(stand).eligible == 8);
    stand.click("tournament-16");
    assert!(bracket(&mut stand).state.is_none(), "there are too few songs for it");
    stand.click("tournament-8");
    stand.wait_until("it has begun", |stand| bracket(stand).now.is_some());
    assert!(!stand.has("tournament-8"));

    // Space on a card plays its song and picks nothing.
    stand.key("tab");
    for _ in 0..8 {
        if heard_in_match(&mut stand) {
            break;
        }
        stand.key("tab");
        if card_has_keyboard(&mut stand) {
            stand.key("space");
        }
    }
    assert!(heard_in_match(&mut stand));

    for played in 0..7 {
        let now = bracket(&mut stand).now.unwrap();
        let winner = if played % 2 == 0 { now.song_a.clone() } else { now.song_b.clone() };
        stand.click(if played % 2 == 0 { "duel-left" } else { "duel-right" });
        stand.wait_until("the match is played", |stand| {
            let state = bracket(stand).state.unwrap();
            state.matches.iter().find(|one| one.id == now.id).unwrap().winner == winner
        });
        assert!(!heard_in_match(&mut stand), "the song of a match ends with it");
    }
    stand.wait_until("there is a champion", |stand| bracket(stand).state.unwrap().status == "completed");
    assert!(stand.has("tournament-champion") && stand.has("tournament-8"));
    assert_eq!(rated(&place).iter().map(|(_, games, _)| games).sum::<i64>(), 14, "every match rates its songs");

    // The duel is as it was.
    stand.click("duel-views: Duel");
    assert!(stand.has("duel-series") && is_voting(&mut stand));
}

fn heard_in_match(stand: &mut Stand) -> bool {
    let games = stand.games();
    games.read_with(stand.cx, |games, cx| games.duel().unwrap().read(cx).sampler().read(cx).heard().is_some())
}

fn card_has_keyboard(stand: &mut Stand) -> bool {
    let games = stand.games();
    stand.cx.update(|window, cx| games.read(cx).duel().unwrap().read(cx).has_keyboard(window))
}
