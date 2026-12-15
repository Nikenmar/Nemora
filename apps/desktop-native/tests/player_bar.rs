//! The window's controls over a real player: a profile of its own, an engine without a device, and
//! clicks where the buttons are drawn.

mod stand;

use stand::*;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use gpui_kit::{Modifiers, TestAppContext, point, px};
use nemora_app::view_state::Repeat;
use nemora_desktop_native::data::{self};
use nemora_desktop_native::navigation::Page;

#[gpui_kit::test]
fn the_controls_work_and_the_next_window_goes_on(cx: &mut TestAppContext) {
    let place = Place::new();
    let over = Arc::new(AtomicBool::new(false));
    let mut stand = open(&place, &over, cx);
    assert_eq!(stand.bar().song, None);

    stand.double_click("song-1");
    let bar = stand.wait("the second song plays", |bar| title(bar) == "b" && bar.is_playing && seconds(bar) > 0.4);
    assert_eq!(bar.song.unwrap().duration_ms, 20_000);

    // What comes next takes the artists' place for a while, sooner after two presses of Ctrl.
    stand.cx.executor().advance_clock(Duration::from_secs(46));
    assert!(stand.has("next-song"));
    stand.cx.executor().advance_clock(Duration::from_secs(11));
    assert!(!stand.has("next-song"));
    for modifiers in [Modifiers::control(), Modifiers::none(), Modifiers::control(), Modifiers::none()] {
        stand.cx.simulate_modifiers_change(modifiers);
    }
    assert!(stand.has("next-song"));

    stand.click("next");
    stand.wait("the next one", |bar| title(bar) == "c" && bar.is_playing);
    stand.click("previous");
    stand.wait("back again", |bar| title(bar) == "b" && bar.is_playing);

    stand.drag("seek-bar", 0.1, 0.5);
    stand.wait("the middle of the song", |bar| (10.0..12.0).contains(&seconds(bar)) && bar.is_playing);
    stand.click("play-pause");
    stand.wait("a pause", |bar| !bar.is_playing);
    // The time under the mouse goes with it, and what the user goes back to is marked when wanted.
    assert!(!stand.has("seek-time") && !stand.has("moment"));
    let middle = stand.place("seek-bar", 0.5);
    stand.cx.simulate_mouse_move(middle, None, Modifiers::none());
    assert!(stand.has("seek-time"));
    let time = stand.cx.debug_bounds("seek-time").unwrap();
    assert!((time.center().x - middle.x).abs() < px(1.0) && time.bottom() < middle.y);
    stand.cx.simulate_mouse_move(middle - point(px(0.0), px(200.0)), None, Modifiers::none());
    assert!(!stand.has("seek-time"));
    stand.prefer("isFavouriteMomentsEnabled");
    stand.wait_for("moment");
    let (mark, place_of) = (stand.cx.debug_bounds("moment").unwrap(), stand.place("seek-bar", 0.25));
    assert!((mark.center().x - place_of.x).abs() < px(1.0));

    stand.drag("volume-bar", 0.9, 0.25);
    // The thumb's centre runs between its halves: a quarter of 120 px is (30 - 6) / 108.
    stand.wait("a quarter of the slider", |bar| bar.volume == 22.0);
    stand.click("mute");
    stand.wait("no sound", |bar| bar.is_muted);
    stand.click("repeat");
    stand.wait("the queue repeats", |bar| bar.repeat == Repeat::All);
    stand.click("like");
    stand.wait("a favourite", |bar| bar.is_liked);
    stand.click("shuffle");
    stand.wait("shuffled", |bar| bar.is_shuffling && title(bar) == "b");
    stand.click("shuffle");
    stand.wait("in order", |bar| !bar.is_shuffling);

    // Smart Shuffle says why a song comes: beside the next one, and in the bar's menu.
    stand.click("player-more");
    stand.cx.simulate_keystrokes("end up up up enter");
    assert!(!stand.has("why-song"));
    stand.cx.simulate_keystrokes("escape");
    stand.click("smart-shuffle");
    stand.wait("Smart Shuffle", |bar| bar.is_smart && bar.next.is_some());
    stand.click("player-more");
    stand.cx.simulate_keystrokes("end up up up enter");
    assert!(stand.has("why-song"));
    stand.cx.simulate_keystrokes("escape ctrl-up ctrl-down");
    for modifiers in [Modifiers::control(), Modifiers::none(), Modifiers::control(), Modifiers::none()] {
        stand.cx.simulate_modifiers_change(modifiers);
    }
    stand.wait_for("next-reason");
    stand.click("next-reason");
    assert!(stand.has("why-song"));
    stand.cx.simulate_keystrokes("escape");
    stand.click("smart-shuffle");
    stand.wait("in order again", |bar| !bar.is_smart);

    // The pages: Lyrics leads back to where it was opened from, and so does Back.
    stand.click("lyrics");
    assert_eq!(stand.page(), Page::Lyrics);
    stand.click("lyrics");
    assert_eq!(stand.page(), Page::Songs);
    stand.click("sidebar-album");
    stand.click("dock-settings");
    assert_eq!(stand.page(), Page::Settings { section: None });
    stand.click("title-back");
    assert_eq!(stand.page(), Page::Albums);
    stand.click("title-forward");
    assert_eq!(stand.page(), Page::Settings { section: None });

    // A pinned playlist opens its page, and its menu takes it out of the sidebar.
    stand.click("pinned-playlist");
    assert_eq!(stand.page(), Page::Playlist { id: "Favorites".to_owned() });
    stand.click("title-back");
    stand.right_click("pinned-playlist");
    stand.cx.simulate_keystrokes("home enter");
    assert!(!stand.has("pinned-playlist"));

    // The bar's menus: the right button on Smart Shuffle steers it, and turns it on.
    stand.click("player-more");
    stand.cx.simulate_keystrokes("end up up enter");
    assert_eq!(stand.page(), Page::Queue);
    stand.click("title-back");

    // The mini player: the same song in the same window, with no pages and no player bar.
    stand.click("mini-player");
    assert!(stand.has("go-to-main-player") && !stand.has("player-more") && !stand.has("sidebar-album"));
    stand.click("like");
    stand.wait("no favourite", |bar| !bar.is_liked);
    stand.cx.simulate_keystrokes("ctrl-q");
    assert_eq!(stand.page(), Page::Settings { section: None });
    // Its lyrics, which a key shows and hides too.
    stand.click("lyrics");
    stand.wait_for("lyric-0");
    stand.cx.simulate_keystrokes("ctrl-l");
    assert!(!stand.has("lyric-0"));
    stand.click("go-to-main-player");
    assert!(stand.has("player-more"));
    stand.cx.simulate_keystrokes("ctrl-n");
    stand.click("like");
    stand.wait("a favourite again", |bar| bar.is_liked);
    stand.cx.simulate_keystrokes("ctrl-n");
    assert!(stand.has("player-more"));

    // The full screen: its own controls and the way back.
    stand.click("full-screen");
    assert!(stand.has("full-cover") && stand.has("leave-full-screen") && !stand.has("player-more"));
    stand.click("like");
    stand.wait("not a favourite in the full screen", |bar| !bar.is_liked);
    stand.click("like");
    stand.wait("a favourite in the full screen", |bar| bar.is_liked);
    // The lyrics beside the cover: a line is a place in the song, and so are the next and the last.
    stand.wait_for("lyric-0");
    stand.click("lyric-1");
    stand.wait("the second line", |bar| (6.0..7.0).contains(&seconds(bar)));
    stand.cx.simulate_keystrokes("alt-down");
    stand.wait("the third line", |bar| (12.0..13.0).contains(&seconds(bar)));
    stand.cx.simulate_keystrokes("alt-up alt-up");
    stand.wait("the first line", |bar| seconds(bar) < 1.0);
    // A line as a card to share; the dialog keeps the plain keys to itself.
    stand.right_click("lyric-1");
    stand.cx.simulate_keystrokes("end enter");
    assert!(stand.has("moment-card"));
    let before = seconds(&stand.bar());
    stand.cx.simulate_keystrokes("shift-right");
    // Longer than the player takes to answer.
    std::thread::sleep(Duration::from_millis(300));
    assert!((before..before + 5.0).contains(&seconds(&stand.bar())));
    stand.cx.simulate_keystrokes("escape");
    assert!(!stand.has("moment-card"));
    stand.click("lyrics");
    assert!(!stand.has("lyric-0"));
    stand.click("lyrics");
    assert!(stand.has("lyric-0"));
    // The bars under the cover and the light behind it come when the user prefers them, the light
    // after a minute; the press that finds it there only brings the controls back.
    assert!(!stand.has("spectrum"));
    stand.prefer("isFullScreenSpectrum");
    stand.wait_for("spectrum");
    stand.cx.executor().advance_clock(Duration::from_secs(61));
    assert!(!stand.has("ambient"));
    stand.prefer("isAmbientFullScreen");
    stand.wait("the light is preferred", |bar| bar.preferences.has_ambient);
    stand.cx.executor().advance_clock(Duration::from_secs(59));
    assert!(!stand.has("ambient"));
    stand.cx.executor().advance_clock(Duration::from_secs(2));
    assert!(stand.has("ambient"));
    let is_liked = stand.bar().is_liked;
    stand.click("like");
    assert!(!stand.has("ambient"));
    stand.click("like");
    stand.wait("only the second press counts", |bar| bar.is_liked != is_liked);
    stand.click("like");
    stand.wait("and the third", |bar| bar.is_liked == is_liked);
    stand.cx.executor().advance_clock(Duration::from_secs(61));
    assert!(stand.has("ambient"));
    stand.cx.simulate_keystrokes("alt-down alt-down");
    assert!(!stand.has("ambient"));
    stand.wait("the third line again", |bar| (12.0..13.0).contains(&seconds(bar)));
    stand.click("leave-full-screen");
    assert!(stand.has("player-more") && !stand.has("full-cover"));
    stand.click("player-more");
    stand.cx.simulate_keystrokes("end enter");
    assert!(stand.has("full-cover"));
    stand.click("leave-full-screen");

    // The sound panel: its own changes are heard and shown, a press outside closes it.
    stand.click("sound");
    stand.click("sound.preset.slowed");
    let bar = stand.wait("slowed", |bar| bar.sound.tag().as_deref() == Some("Slowed"));
    assert_eq!(bar.sound.heard().semitones, -2.0);
    stand.click("sound-plus-reverb");
    stand.wait("with reverb", |bar| bar.sound.tag().as_deref() == Some("Slowed + Reverb"));
    stand.double_click("sound-speed");
    stand.wait("the speed as it was", |bar| bar.sound.heard().semitones == 0.0 && bar.sound.heard().reverb > 0.0);
    let file = place.0.join("saved.wav");
    stand.save_sound(&file);
    assert!(file.is_file());
    stand.click("sound-keep-pitch");
    stand.wait("the pitch kept", |bar| bar.sound.heard().keep_pitch);
    stand.click("sound-reset");
    stand.wait("the original", |bar| bar.sound.heard().is_original() && !bar.sound.heard().keep_pitch);
    stand.click("sound");
    assert!(!stand.has("sound-panel"));
    stand.click("sound");
    stand.cx.simulate_click(point(px(700.0), px(300.0)), Modifiers::none());
    assert!(!stand.has("sound-panel"));

    // The song in the player: its title leads to its page, its menu switches its sound.
    stand.click("playing-title");
    let song = stand.bar().song.unwrap().id;
    assert_eq!(stand.page(), Page::Song { id: song.clone() });
    stand.click("title-back");
    stand.right_click("playing-cover");
    stand.cx.simulate_keystrokes("home down right enter");
    let bar = stand.wait("the song with a sound of its own", |bar| bar.sound.own_of(&song).is_some());
    assert!(bar.sound.tag().is_some() && bar.sound.panel().is_original());
    stand.right_click("playing-title");
    stand.cx.simulate_keystrokes("home down right end enter");
    stand.wait("the song as it was", |bar| bar.sound.own_of(&song).is_none() && bar.sound.heard().is_original());

    // Into the blacklist through the dialog, which is not to ask again, and out of it.
    stand.right_click("playing-cover");
    stand.cx.simulate_keystrokes("end up enter");
    stand.click("block-last");
    stand.click("block-songs");
    assert!(!stand.has("prompt-menu"));
    assert_eq!(stand.notices()[0], "1 song blacklisted and removed from the library");
    stand.wait("in the blacklist", |bar| {
        bar.preferences.blocks_at_once && bar.song.as_ref().is_some_and(|song| song.is_blocked)
    });
    stand.right_click("playing-cover");
    stand.cx.simulate_keystrokes("end up enter");
    stand.wait("out of it", |bar| bar.song.as_ref().is_some_and(|song| !song.is_blocked));
    // The question about the file is there to be refused.
    stand.right_click("playing-cover");
    stand.cx.simulate_keystrokes("end enter");
    assert!(stand.has("delete-songs"));
    stand.cx.simulate_keystrokes("escape");
    assert!(!stand.has("prompt-menu"));

    // The dialog: the keyboard stays in it, and a click beside it or Escape closes it.
    stand.click("player-more");
    stand.cx.simulate_keystrokes("home enter");
    assert!(stand.has("prompt-menu"));
    stand.cx.simulate_keystrokes("tab escape");
    assert!(!stand.has("prompt-menu"));
    stand.click("player-more");
    stand.cx.simulate_keystrokes("home enter");
    stand.cx.simulate_click(point(px(700.0), px(300.0)), Modifiers::none());
    assert!(stand.has("prompt-menu"), "a click inside keeps it");
    stand.cx.simulate_click(point(px(20.0), px(300.0)), Modifiers::none());
    assert!(!stand.has("prompt-menu"));

    // The keys: Space is the player's while no control has the focus.
    stand.cx.simulate_keystrokes("space");
    stand.wait("Space plays", |bar| bar.is_playing);
    stand.cx.simulate_keystrokes("space ctrl-up ctrl-]");
    stand.wait("a pause, louder and faster", |bar| !bar.is_playing && bar.volume == 27.0 && bar.rate == 1.05);
    assert_eq!(stand.notices()[0], "Playback rate changed to 1.05 x");
    stand.cx.simulate_keystrokes("ctrl-\\ alt-left");
    stand.wait("the usual speed", |bar| bar.rate == 1.0);
    assert_eq!(stand.notices()[0], "Playback rate has been reset to 1x");
    assert_eq!(stand.page(), Page::Albums);
    stand.click("sidebar-album");
    assert_eq!(stand.notices()[0], "You are already in the current page.");
    stand.cx.simulate_keystrokes("ctrl-y");

    // The search field drives its page; Space is a letter there.
    let of = |keyword: &str| Page::Search { keyword: keyword.to_owned() };
    stand.cx.simulate_keystrokes("ctrl-k");
    assert_eq!(stand.page(), of(""));
    stand.cx.simulate_input("a b");
    assert_eq!(stand.page(), of("a b"));
    stand.click("search-clear");
    assert_eq!(stand.page(), of(""));
    stand.cx.simulate_input("c");
    stand.cx.simulate_keystrokes("escape");
    assert_eq!(stand.page(), of(""));
    stand.cx.simulate_keystrokes("escape alt-left");
    assert_eq!(stand.page(), Page::Albums);
    stand.click("title-search");
    stand.cx.simulate_keystrokes("tab");
    stand.cx.simulate_input("d");
    assert_eq!(stand.page(), of(""));
    stand.click("title-back");
    stand.wait("nothing has played meanwhile", |bar| !bar.is_playing);

    stand.stop();
    drop(stand);

    let mut stand = open(&place, &over, cx);
    assert!(!stand.has("pinned-playlist"));
    let bar = stand.wait("the same song where it was", |bar| title(bar) == "b" && seconds(bar) >= 10.0);
    assert!(!bar.is_playing && bar.is_muted && bar.is_liked);
    assert_eq!((bar.repeat, bar.volume.round()), (Repeat::All, 27.0));
    assert!(!data::is_dark(&place.profile()).unwrap());
    // The song that plays is gone with its file.
    assert!(place.0.join("music/b.wav").is_file());
    stand.delete(&[bar.song.unwrap().id]);
    stand.wait("no song", |bar| bar.song.is_none());
    assert!(!place.0.join("music/b.wav").exists());
    stand.stop();
    over.store(true, Ordering::Relaxed);
}
