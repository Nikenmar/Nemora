//! Song Guessr over a real library: rounds won and lost, heard bit by bit, put away and kept.

mod stand;

use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::Duration;

use gpui_kit::{Context, TestAppContext};
use nemora_app::excerpt;
use nemora_app::guessr::{STORAGE_KEY, State};
use nemora_app::store::local_text;
use nemora_core::guessr::rounds_of;
use nemora_desktop_native::games::{Guessr, Phase, Tried};
use nemora_shell::app::App;
use nemora_shell::guessr::PoolKind;
use stand::*;

fn game<T>(stand: &mut Stand, read: impl FnOnce(&Guessr, &Context<Guessr>) -> T) -> T {
    let games = stand.games();
    let guessr = games.read_with(stand.cx, |games, _| games.guessr().expect("a game").clone());
    guessr.update(stand.cx, |guessr, cx| read(guessr, cx))
}

/// Opens the game and waits for its song.
fn begin(stand: &mut Stand) {
    stand.click("dock-songguessr");
    stand.wait_for("guess");
}

/// The id, the title and the artist of the song to guess.
fn answer(stand: &mut Stand) -> (String, String, String) {
    let song = game(stand, |game, _| game.answer().unwrap().song.clone());
    (song.song_id, song.title, song.artists.join(", "))
}

/// The titles of the songs found for what is written, and how many there are.
fn found(stand: &mut Stand) -> (Vec<String>, usize) {
    game(stand, |game, cx| {
        let (found, count) = game.field().read(cx).found();
        (found.iter().map(|track| track.song.title.clone()).collect(), count)
    })
}

/// Writes into the field and waits for the songs it may mean.
fn write(stand: &mut Stand, words: &str) {
    stand.cx.simulate_input(words);
    stand.pass(Duration::from_millis(120));
    stand.wait_for("guess-found");
}

/// Writes the title of a song and picks it.
fn pick(stand: &mut Stand, title: &str) {
    write(stand, title);
    let at = found(stand).0.iter().position(|song| song == title).expect("the song is found");
    for _ in 0..at {
        stand.key("down");
    }
    stand.key("enter");
    let chosen = game(stand, |game, cx| game.field().read(cx).chosen().map(|track| track.song.title.clone()));
    assert_eq!(chosen.as_deref(), Some(title));
}

fn heard(stand: &mut Stand) -> (excerpt::Phase, f64) {
    game(stand, |game, cx| {
        let audition = game.sampler().read(cx).audition();
        (audition.phase(), audition.position())
    })
}

/// The game as it is in the profile.
fn kept(place: &Place) -> State {
    let app = App::open(&place.profile()).unwrap();
    let text = local_text(&app.read(), STORAGE_KEY).unwrap();
    text.map(|text| State::load(&text)).unwrap_or_default()
}

/// How many rounds about a song were won and lost.
fn rounds(place: &Place, song: &str) -> (i64, i64) {
    let (won, lost, _) = rounds_of(&App::open(&place.profile()).unwrap().read(), song).unwrap();
    (won, lost)
}

#[gpui_kit::test]
fn a_song_is_guessed_by_the_keys(cx: &mut TestAppContext) {
    let (place, over) = (Place::new(), Arc::new(AtomicBool::new(false)));
    let mut stand = open(&place, &over, cx);
    begin(&mut stand);
    assert!(!stand.has("dock-songguessr"), "the button is away while the game is open");
    let (song, title, artist) = answer(&mut stand);
    let other = ["a", "b", "c"].into_iter().find(|name| *name != title).unwrap();

    // Nothing is guessed until a song is picked.
    stand.key("enter");
    stand.click("guessr-guess");
    assert!(game(&mut stand, |game, _| game.tried().is_empty()));
    stand.click("guess");

    pick(&mut stand, other);
    assert!(!stand.has("guess-found"));
    stand.key("enter");
    assert!(game(&mut stand, |game, _| matches!(game.tried(), [Tried::Wrong(label)] if label.starts_with(other))));
    assert!(stand.has("guessr-log-0"));

    // The field is empty and has the keyboard, so the next one is written at once.
    pick(&mut stand, &title);
    stand.click("guessr-guess");
    let label = format!("{title} — {artist}");
    assert_eq!(game(&mut stand, |game, _| game.tried()[1].clone()), Tried::Right(label));
    assert_eq!(game(&mut stand, |game, _| game.phase()), Phase::Over { is_won: true });
    assert!(stand.has("guessr-answer") && stand.has("guessr-streak") && !stand.has("guess"));

    // It counts in the profile, for the game and for Smart Shuffle.
    stand.wait_until("the round is written", |_| rounds(&place, &song) == (1, 0));
    stand.wait_until("the game is written", |_| kept(&place).stats.games_played() == 1);
    let state = kept(&place);
    assert_eq!((state.stats.current_streak(), state.stats.distribution()), (1, [0, 1, 0, 0, 0, 0]));
    assert_eq!(state.recent_song_ids, [song]);

    stand.click("guessr-next");
    stand.wait_for("guess");
    assert!(game(&mut stand, |game, _| game.tried().is_empty()));
    stand.click("game-close");
    assert!(!stand.has("game") && !stand.has("dock-songguessr-dot"));

    // Another game goes on with the streak.
    begin(&mut stand);
    assert!(stand.has("guessr-streak"));
}

#[gpui_kit::test]
fn six_skips_show_the_song(cx: &mut TestAppContext) {
    let (place, over) = (Place::new(), Arc::new(AtomicBool::new(false)));
    let mut stand = open(&place, &over, cx);
    begin(&mut stand);
    let (song, title, _) = answer(&mut stand);
    for at in 0..6 {
        assert_eq!(game(&mut stand, |game, _| (game.phase(), game.tried().len())), (Phase::Guessing, at));
        stand.click("guessr-skip");
    }
    assert_eq!(game(&mut stand, |game, _| game.phase()), Phase::Over { is_won: false });
    assert!(!stand.has("guessr-streak"));
    stand.wait_until("the round is written", |_| rounds(&place, &song) == (0, 1));
    stand.wait_until("the game is written", |_| kept(&place).stats.games_played() == 1);

    // What is shared does not tell the song.
    stand.click("guessr-copy");
    let copied = stand.cx.read_from_clipboard().and_then(|item| item.text()).unwrap();
    assert!(copied.ends_with("⬜⬜⬜⬜⬜⬜\nX/6"), "{copied}");
    assert!(game(&mut stand, |game, _| game.is_copied()));
    stand.pass(Duration::from_millis(1900));
    assert!(!game(&mut stand, |game, _| game.is_copied()));

    stand.click("guessr-play-answer");
    let bar = stand.wait("the song plays in full", |bar| bar.is_playing && bar.song.is_some());
    assert_eq!(stand::title(&bar), title);
    assert!(stand.has("guessr-answer"), "the game stays open");
}

#[gpui_kit::test]
fn more_of_the_song_is_heard_after_an_attempt(cx: &mut TestAppContext) {
    let (place, over) = (Place::new(), Arc::new(AtomicBool::new(false)));
    let mut stand = open(&place, &over, cx);
    stand.double_click("song-0");
    stand.wait("a song plays", |bar| bar.is_playing && seconds(bar) > 0.1);
    begin(&mut stand);
    assert!(stand.bar().is_playing, "nothing is heard of the game yet");

    // Space in the field is written; the button plays, and Space after it.
    stand.click("guessr-play");
    stand.wait("the player gives way", |bar| !bar.is_playing);
    stand.wait_until("the tenth of a second is over", |stand| heard(stand) == (excerpt::Phase::Finished, 0.1));
    assert!(!stand.bar().is_playing, "the player is not taken up again");

    stand.click("guessr-skip");
    assert_eq!(heard(&mut stand), (excerpt::Phase::Idle, 0.0));
    stand.click("guessr-play");
    stand.wait_until("half a second is over", |stand| heard(stand) == (excerpt::Phase::Finished, 0.5));

    // Put away, the game is silent and keeps its attempts.
    for _ in 0..4 {
        stand.click("guessr-skip");
    }
    stand.click("guessr-play");
    stand.wait_until("it sounds", |stand| heard(stand).1 > 0.1);
    let (song, ..) = answer(&mut stand);
    stand.click("game-minimize");
    assert!(!stand.has("game") && stand.has("dock-songguessr-dot"));
    assert_eq!(heard(&mut stand), (excerpt::Phase::Idle, 0.0));
    stand.click("dock-songguessr");
    assert!(stand.has("guess"));
    assert_eq!((answer(&mut stand).0, game(&mut stand, |game, _| game.tried().len())), (song, 5));
}

#[gpui_kit::test]
fn escape_takes_the_songs_found_away_before_the_game(cx: &mut TestAppContext) {
    let (place, over) = (Place::new(), Arc::new(AtomicBool::new(false)));
    for (at, name) in ["Cedar", "Cedar Falls", "Cedar Hill"].into_iter().enumerate() {
        place.add(name, 60 + at as u32 * 20, "Elm");
    }
    let mut stand = open(&place, &over, cx);
    begin(&mut stand);
    write(&mut stand, "cedar");
    let (songs, count) = found(&mut stand);
    assert_eq!((songs.len(), count), (3, 3));
    assert_eq!(songs[0], "Cedar", "the likeliest first");

    // Up from the first one is the last one.
    stand.key("up");
    stand.key("enter");
    let chosen = game(&mut stand, |game, cx| game.field().read(cx).chosen().unwrap().song.title.clone());
    assert_eq!(chosen, songs[2]);

    // Writing on is another guess, and a click picks a song as well.
    stand.key("backspace");
    assert!(game(&mut stand, |game, cx| game.field().read(cx).chosen().is_none()));
    stand.click("guess-clear");
    write(&mut stand, "cedar");
    stand.click("guess-1");
    let chosen = game(&mut stand, |game, cx| game.field().read(cx).chosen().unwrap().song.title.clone());
    assert_eq!(chosen, songs[1]);

    stand.click("guess-clear");
    write(&mut stand, "nothing like it");
    assert_eq!(found(&mut stand), (Vec::new(), 0));
    stand.key("escape");
    assert!(!stand.has("guess-found") && stand.has("guess"), "the game is still there");
    stand.key("escape");
    assert!(!stand.has("game") && stand.has("dock-songguessr-dot"));
}

#[gpui_kit::test]
fn the_songs_are_of_the_artist_chosen(cx: &mut TestAppContext) {
    let (place, over) = (Place::new(), Arc::new(AtomicBool::new(false)));
    for at in 0..10 {
        place.add(&format!("Leaf {at}"), 200 + at * 10, "Elm");
    }
    let mut stand = open(&place, &over, cx);
    begin(&mut stand);
    let source = |stand: &mut Stand| game(stand, |game, _| game.source().clone());
    assert_eq!(source(&mut stand).kind, PoolKind::Library);
    stand.click("guessr-skip");

    stand.click("guessr-kind");
    assert!(!stand.has("menu: By playlist"), "no playlist has ten songs");
    stand.click("menu: By artist");
    stand.wait_for("guess");
    assert_eq!(source(&mut stand).kind, PoolKind::Artist);
    assert!(source(&mut stand).id.is_some(), "the only artist with ten songs");
    assert_eq!(answer(&mut stand).2, "Elm");
    assert!(game(&mut stand, |game, _| game.tried().is_empty()), "a round of its own");
    assert!(stand.has("guessr-random"));

    // An artist is kept while the application runs, and not in the profile.
    let chosen = source(&mut stand);
    stand.click("game-close");
    begin(&mut stand);
    assert_eq!(source(&mut stand), chosen);
    assert_eq!(kept(&place).pool_id, None);

    stand.click("guessr-kind");
    stand.click("menu: Whole library");
    stand.wait_for("guess");
    assert!(!stand.has("guessr-pool"));
    stand.click("guessr-from-moment");
    stand.wait_until("the choice is written", |_| kept(&place).from_moment == Some(true));
}
