//! The window's controls over a real player: a profile of its own, an engine without a device, and
//! clicks where the buttons are drawn.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use gpui_kit::{
    Entity, Modifiers, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, Point, TestAppContext,
    VisualTestContext, point, px, size,
};
use nemora_app::songs::song_sort;
use nemora_app::user_data;
use nemora_app::version_menu::FileFormat;
use nemora_app::view_state::Repeat;
use nemora_audio::Player;
use nemora_core::library::{self, SongScope};
use nemora_core::playlists;
use nemora_core::plays::{self, EndReason, Fact, Session};
use nemora_desktop_native::data::{self, ViewSource};
use nemora_desktop_native::navigation::Page;
use nemora_desktop_native::player::{Bar, Live};
use nemora_desktop_native::shell::Shell;
use nemora_desktop_native::sound_file::SoundFile;
use nemora_desktop_native::theme::{Appearance, Tokens};
use nemora_desktop_native::words::Words;
use nemora_shell::app::App;
use nemora_shell::music::OpenEngine;

const RATE: u32 = 48_000;

/// A square wave, its pitch set by `half_period`.
fn write_wav(path: &Path, seconds: u32, half_period: u32) {
    let samples = RATE * seconds;
    let mut bytes = Vec::new();
    bytes.extend_from_slice(b"RIFF");
    bytes.extend_from_slice(&(36 + samples * 2).to_le_bytes());
    bytes.extend_from_slice(b"WAVEfmt ");
    bytes.extend_from_slice(&16u32.to_le_bytes());
    bytes.extend_from_slice(&1u16.to_le_bytes());
    bytes.extend_from_slice(&1u16.to_le_bytes());
    bytes.extend_from_slice(&RATE.to_le_bytes());
    bytes.extend_from_slice(&(RATE * 2).to_le_bytes());
    bytes.extend_from_slice(&2u16.to_le_bytes());
    bytes.extend_from_slice(&16u16.to_le_bytes());
    bytes.extend_from_slice(b"data");
    bytes.extend_from_slice(&(samples * 2).to_le_bytes());
    for i in 0..samples {
        let value: i16 = if (i / half_period).is_multiple_of(2) { 8000 } else { -8000 };
        bytes.extend_from_slice(&value.to_le_bytes());
    }
    std::fs::write(path, bytes).unwrap();
}

/// A profile in a folder of its own with the songs `a`, `b` and `c`, twenty seconds each, and their
/// lyrics beside them, so none are asked of the network.
struct Place(PathBuf);

impl Place {
    fn new() -> Self {
        let dir = std::env::temp_dir().join(format!("nemora-player-bar-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let music = dir.join("music");
        std::fs::create_dir_all(&music).unwrap();
        for (name, half_period) in [("a", 70), ("b", 110), ("c", 190)] {
            write_wav(&music.join(format!("{name}.wav")), 20, half_period);
            let lyrics = format!("[00:00.00]first of {name}\n[00:06.00]second of {name}\n[00:12.00]third of {name}");
            std::fs::write(music.join(format!("{name}.lrc")), lyrics).unwrap();
        }
        let app = App::open(&dir.join("profile")).unwrap();
        app.write(|db| nemora_core::scan::scan_folders(db, &app.covers, std::slice::from_ref(&music))).unwrap();
        // The user has gone back to the same place of `b` twice.
        app.write(|db| {
            let songs = library::songs(db, &SongScope::All, &song_sort(None, ""), 0, 10)?;
            let song_id = songs.rows.into_iter().find(|song| song.title == "b").unwrap().song_id;
            for started_at in [1_000_000, 2_000_000] {
                let facts = vec![
                    Fact::Play { at_ms: 0, position_ms: 0 },
                    Fact::Seek { at_ms: 17_000, from_ms: 17_000, to_ms: 5_000 },
                    Fact::End { at_ms: 32_000, position_ms: 20_000, reason: EndReason::Finished },
                ];
                let (song_id, duration_ms) = (song_id.clone(), 20_000);
                let (source_kind, source_id, utc_offset_min) = (None, None, 0);
                plays::record(
                    db,
                    &Session { song_id, started_at, utc_offset_min, duration_ms, source_kind, source_id, facts },
                )?;
            }
            // A tierlist lets Smart Shuffle go on.
            let tierlist = serde_json::json!({
                "name": "best", "influencesShuffle": true,
                "tiers": [{ "tierId": "s", "name": "S", "items": [song_id] }],
            });
            playlists::save_tierlist(db, None, &tierlist)?;
            user_data::toggle_pinned_playlist(db, "Favorites")
        })
        .unwrap();
        Self(dir)
    }

    fn profile(&self) -> PathBuf {
        self.0.join("profile")
    }
}

impl Drop for Place {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// An engine whose sound is taken away at the pace of a device, until `over`.
fn engine(over: &Arc<AtomicBool>) -> OpenEngine {
    let over = Arc::clone(over);
    Box::new(move |report| {
        let (player, mut output) = Player::start_detached(RATE, 2, report)?;
        let over = Arc::clone(&over);
        std::thread::spawn(move || {
            let (begun, mut taken) = (Instant::now(), 0u64);
            let mut period = [0.0f32; 960];
            while !over.load(Ordering::Relaxed) {
                while taken < (begun.elapsed().as_secs_f64() * f64::from(RATE)) as u64 {
                    output.fill(&mut period);
                    taken += 480;
                }
                std::thread::sleep(Duration::from_millis(3));
            }
        });
        Ok(player)
    })
}

struct Stand<'a> {
    shell: Entity<Shell>,
    cx: &'a mut VisualTestContext,
}

impl Stand<'_> {
    fn bar(&mut self) -> Bar {
        // The scheduler of the tests lets no other thread wake the window, so it asks by itself.
        let deck = self.shell.read_with(self.cx, |shell, _| shell.deck().clone());
        let bar = deck.update(self.cx, |deck, cx| {
            deck.follow(cx);
            deck.bar().clone()
        });
        self.cx.run_until_parked();
        bar
    }

    /// Turns a setting of the settings page on.
    fn prefer(&mut self, key: &'static str) {
        let deck = self.shell.read_with(self.cx, |shell, _| shell.deck().clone());
        deck.read_with(self.cx, |deck, _| deck.live().unwrap().prefer(key, true));
    }

    fn notices(&mut self) -> Vec<String> {
        let board = self.shell.read_with(self.cx, |shell, _| shell.notices().clone());
        board.read_with(self.cx, |board, _| board.shown().iter().map(|notice| notice.text.clone()).collect())
    }

    /// Waits for what another thread is asked for to be drawn.
    #[track_caller]
    fn wait_for(&mut self, id: &'static str) {
        let until = Instant::now() + Duration::from_secs(10);
        while !self.has(id) {
            self.bar();
            assert!(Instant::now() < until, "{id} is not drawn");
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    /// Whether the element is drawn.
    fn has(&mut self, id: &'static str) -> bool {
        self.cx.run_until_parked();
        self.cx.debug_bounds(id).is_some()
    }

    fn page(&mut self) -> Page {
        self.cx.run_until_parked();
        self.shell.read_with(self.cx, |shell, cx| shell.navigation().read(cx).page().clone())
    }

    /// Writes what plays into a file as it sounds. Not through the panel's button: its answer comes
    /// from another thread, which the scheduler of the tests does not take.
    #[track_caller]
    fn save_sound(&mut self, to: &Path) {
        let bar = self.bar();
        let song = bar.song.as_ref().unwrap();
        let file = SoundFile {
            song: song.id.clone(),
            title: song.title.clone(),
            name: bar.sound_name().unwrap(),
            sound: Some(*bar.sound.heard()),
            format: FileFormat::Float,
        };
        let deck = self.shell.read_with(self.cx, |shell, _| shell.deck().clone());
        let written = deck.read_with(self.cx, |deck, _| deck.live().unwrap().write_sound_file(file, to.to_owned()));
        written.recv_blocking().unwrap().unwrap();
    }

    /// The window goes: the player writes everything first.
    fn stop(&mut self) {
        let deck = self.shell.read_with(self.cx, |shell, _| shell.deck().clone());
        deck.update(self.cx, |deck, _| deck.stop());
    }

    /// Waits until the window shows this.
    #[track_caller]
    fn wait(&mut self, what: &str, is_so: impl Fn(&Bar) -> bool) -> Bar {
        let until = Instant::now() + Duration::from_secs(15);
        loop {
            let bar = self.bar();
            if is_so(&bar) {
                return bar;
            }
            assert!(Instant::now() < until, "{what}: {bar:?}");
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    /// A place in the element, as a share of its width, at half its height.
    #[track_caller]
    fn place(&mut self, id: &'static str, share: f32) -> Point<Pixels> {
        self.cx.run_until_parked();
        let bounds = self.cx.debug_bounds(id).unwrap_or_else(|| panic!("{id} is not drawn"));
        point(bounds.left() + bounds.size.width * share, bounds.center().y)
    }

    #[track_caller]
    fn click(&mut self, id: &'static str) {
        let at = self.place(id, 0.5);
        self.cx.simulate_click(at, Modifiers::default());
    }

    #[track_caller]
    fn right_click(&mut self, id: &'static str) {
        let (position, button, modifiers) = (self.place(id, 0.5), MouseButton::Right, Modifiers::default());
        self.cx.simulate_event(MouseDownEvent { position, button, modifiers, click_count: 1, first_mouse: false });
        self.cx.simulate_event(MouseUpEvent { position, button, modifiers, click_count: 1 });
    }

    /// Deletes the files of these songs for good. Not through the dialog, as `save_sound`.
    #[track_caller]
    fn delete(&mut self, songs: &[String]) {
        let deck = self.shell.read_with(self.cx, |shell, _| shell.deck().clone());
        let deleted = deck.read_with(self.cx, |deck, _| {
            let live = deck.live().unwrap();
            live.delete(live.files(songs), true)
        });
        deleted.recv_blocking().unwrap().unwrap();
    }

    #[track_caller]
    fn double_click(&mut self, id: &'static str) {
        let (position, button, modifiers) = (self.place(id, 0.5), MouseButton::Left, Modifiers::default());
        for click_count in [1, 2] {
            self.cx.simulate_event(MouseDownEvent { position, button, modifiers, click_count, first_mouse: false });
            self.cx.simulate_event(MouseUpEvent { position, button, modifiers, click_count });
        }
    }

    /// Presses the mouse on the slider, moves it above the bar and lets go there.
    #[track_caller]
    fn drag(&mut self, id: &'static str, from: f32, to: f32) {
        let (start, end) = (self.place(id, from), self.place(id, to) - point(px(0.0), px(200.0)));
        let (button, modifiers) = (MouseButton::Left, Modifiers::default());
        let held = MouseDownEvent { position: start, button, modifiers, click_count: 1, first_mouse: false };
        self.cx.simulate_event(held);
        self.cx.simulate_event(MouseMoveEvent { position: end, pressed_button: Some(button), modifiers });
        self.cx.simulate_event(MouseUpEvent { position: end, button, modifiers, click_count: 1 });
    }
}

fn title(bar: &Bar) -> &str {
    bar.song.as_ref().map_or("", |song| &song.title)
}

fn seconds(bar: &Bar) -> f64 {
    bar.song.as_ref().map_or(0.0, |song| song.position_ms as f64 / 1000.0)
}

fn open<'a>(place: &Place, over: &Arc<AtomicBool>, cx: &'a mut TestAppContext) -> Stand<'a> {
    let mut library = data::load(&place.profile(), &ViewSource::default(), None, 0.0).unwrap();
    library.start_page = Page::Songs;
    let live = Live::open(&place.profile(), engine(over)).unwrap();
    cx.update(|cx| {
        gpui_kit::init(cx);
        cx.set_global(Tokens::for_appearance(Appearance::Dark));
        cx.set_global(Words::saved(Some("en")));
    });
    let (shell, cx) = cx.add_window_view(|window, cx| Shell::new(library, Some(live), window, cx));
    cx.simulate_resize(size(px(1600.0), px(900.0)));
    // The focus is told of only in the window the user is in.
    cx.update(|window, _| window.activate_window());
    Stand { shell, cx }
}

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
