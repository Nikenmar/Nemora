//! A window over a real player, for the tests: a profile of its own and an engine without a device.

// Every test uses a part of it.
#![allow(dead_code)]

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use gpui_kit::base::Root;
use gpui_kit::{
    AppContext, Entity, ExternalPaths, FileDropEvent, KeyUpEvent, Keystroke, Modifiers, MouseButton, MouseDownEvent,
    MouseMoveEvent, MouseUpEvent, OperatingSystem, Pixels, Point, ScrollDelta, ScrollEvent, TestAppContext,
    VisualTestContext, point, px, size,
};
use nemora_app::songs::song_sort;
use nemora_app::user_data;
use nemora_app::version_menu::FileFormat;
use nemora_audio::{Player, excerpt};
use nemora_core::library::{self, SongScope};
use nemora_core::playlists;
use nemora_core::plays::{self, EndReason, Fact, Session};
use nemora_core::settings;
use nemora_desktop_native::data::{self, ViewSource};
use nemora_desktop_native::games::Games;
use nemora_desktop_native::games::voice::OpenVoice;
use nemora_desktop_native::navigation::Page;
use nemora_desktop_native::player::{Bar, Live, News};
use nemora_desktop_native::shell::Shell;
use nemora_desktop_native::sound_file::SoundFile;
use nemora_desktop_native::theme::{Appearance, Tokens};
use nemora_desktop_native::words::Words;
use nemora_shell::app::App;
use nemora_shell::music::OpenEngine;

pub const RATE: u32 = 48_000;

/// A square wave, its pitch set by `half_period`, with tags by their RIFF names.
pub fn write_wav(path: &Path, seconds: u32, half_period: u32, tags: &[(&[u8; 4], &str)]) {
    let mut info = b"INFO".to_vec();
    for (name, value) in tags {
        info.extend_from_slice(*name);
        info.extend_from_slice(&(value.len() as u32 + 1).to_le_bytes());
        info.extend_from_slice(value.as_bytes());
        // The end of the text, and a byte more to keep the next one even.
        info.resize(info.len() + 1 + (value.len() + 1) % 2, 0);
    }
    let samples = RATE * seconds;
    let mut bytes = Vec::new();
    bytes.extend_from_slice(b"RIFF");
    bytes.extend_from_slice(&(44 + info.len() as u32 + samples * 2).to_le_bytes());
    bytes.extend_from_slice(b"WAVEfmt ");
    bytes.extend_from_slice(&16u32.to_le_bytes());
    bytes.extend_from_slice(&1u16.to_le_bytes());
    bytes.extend_from_slice(&1u16.to_le_bytes());
    bytes.extend_from_slice(&RATE.to_le_bytes());
    bytes.extend_from_slice(&(RATE * 2).to_le_bytes());
    bytes.extend_from_slice(&2u16.to_le_bytes());
    bytes.extend_from_slice(&16u16.to_le_bytes());
    bytes.extend_from_slice(b"LIST");
    bytes.extend_from_slice(&(info.len() as u32).to_le_bytes());
    bytes.extend_from_slice(&info);
    bytes.extend_from_slice(b"data");
    bytes.extend_from_slice(&(samples * 2).to_le_bytes());
    for i in 0..samples {
        let value: i16 = if (i / half_period).is_multiple_of(2) { 8000 } else { -8000 };
        bytes.extend_from_slice(&value.to_le_bytes());
    }
    std::fs::write(path, bytes).unwrap();
}

/// A profile in a folder of its own with the songs `a`, `b` and `c`, twenty seconds each, and their
/// lyrics beside them, so none are asked of the network. Ash sings `a` and `c`, Birch `b`; `a` and `b`
/// are on the album Dawn, `c` is on Dusk; `c` is Jazz and the others Rock.
pub struct Place(pub PathBuf);

impl Place {
    pub fn new() -> Self {
        static MADE: AtomicUsize = AtomicUsize::new(0);
        let number = MADE.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("nemora-native-{}-{number}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let music = dir.join("music");
        std::fs::create_dir_all(&music).unwrap();
        let songs =
            [("a", 70, "Ash", "Dawn", "Rock"), ("b", 110, "Birch", "Dawn", "Rock"), ("c", 190, "Ash", "Dusk", "Jazz")];
        for (name, half_period, artist, album, genre) in songs {
            let tags: [(&[u8; 4], &str); 4] = [(b"INAM", name), (b"IART", artist), (b"IPRD", album), (b"IGNR", genre)];
            write_wav(&music.join(format!("{name}.wav")), 20, half_period, &tags);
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

    /// One more song in the library, on the album Dusk.
    pub fn add(&self, name: &str, half_period: u32, artist: &str) {
        let music = self.0.join("music");
        let tags: [(&[u8; 4], &str); 3] = [(b"INAM", name), (b"IART", artist), (b"IPRD", "Dusk")];
        write_wav(&music.join(format!("{name}.wav")), 20, half_period, &tags);
        std::fs::write(music.join(format!("{name}.lrc")), format!("[00:00.00]first of {name}")).unwrap();
        App::open(&self.profile()).unwrap().scan().unwrap();
    }

    pub fn profile(&self) -> PathBuf {
        self.0.join("profile")
    }
}

impl Drop for Place {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// The ids of `a`, `b` and `c`.
pub fn ids(app: &App) -> [String; 3] {
    let rows = library::songs(&app.read(), &SongScope::All, &song_sort(None, ""), 0, 10).unwrap().rows;
    ["a", "b", "c"].map(|title| rows.iter().find(|song| song.title == title).unwrap().song_id.clone())
}

/// Keeps these songs as the Rediscover of `day`.
pub fn keep_rediscover(app: &App, songs: &[&str], day: &str) {
    app.write(|db| {
        settings::set_device(db, "rediscover.songs", &serde_json::json!(songs))?;
        settings::set_device(db, "rediscover.made", &serde_json::json!({ "day": day, "round": 0 }))
    })
    .unwrap();
}

/// The Rediscover list the profile keeps.
pub fn rediscover(stand: &mut Stand) -> Vec<String> {
    stand.with_app(|app| nemora_core::rediscover::kept(&app.read()))
}

/// Takes the sound away at the pace of a device, until `over`.
fn device(over: &Arc<AtomicBool>, mut fill: impl FnMut(&mut [f32]) + Send + 'static) {
    let over = Arc::clone(over);
    std::thread::spawn(move || {
        let (begun, mut taken) = (Instant::now(), 0u64);
        let mut period = [0.0f32; 960];
        while !over.load(Ordering::Relaxed) {
            while taken < (begun.elapsed().as_secs_f64() * f64::from(RATE)) as u64 {
                fill(&mut period);
                taken += 480;
            }
            std::thread::sleep(Duration::from_millis(3));
        }
    });
}

/// An engine without a device.
pub fn engine(over: &Arc<AtomicBool>) -> OpenEngine {
    let over = Arc::clone(over);
    Box::new(move |report| {
        let (player, mut output) = Player::start_detached(RATE, 2, report)?;
        device(&over, move |period| output.fill(period));
        Ok(player)
    })
}

/// The voice of the games without a device.
fn games_voice(over: &Arc<AtomicBool>) -> OpenVoice {
    let over = Arc::clone(over);
    Arc::new(move |report| {
        let (player, mut output) = excerpt::Player::open_detached(RATE, 2, report)?;
        device(&over, move |period| output.fill(period));
        Ok(player)
    })
}

pub struct Stand<'a> {
    pub shell: Entity<Shell>,
    pub cx: &'a mut VisualTestContext,
}

impl Stand<'_> {
    pub fn bar(&mut self) -> Bar {
        // The scheduler of the tests lets no other thread wake the window, so it asks by itself.
        let deck = self.shell.read_with(self.cx, |shell, _| shell.deck().clone());
        let bar = deck.update(self.cx, |deck, cx| {
            deck.follow(cx);
            deck.bar().clone()
        });
        self.hear();
        self.cx.run_until_parked();
        bar
    }

    /// Turns a setting of the settings page on.
    pub fn prefer(&mut self, key: &'static str) {
        let deck = self.shell.read_with(self.cx, |shell, _| shell.deck().clone());
        deck.read_with(self.cx, |deck, _| deck.live().unwrap().prefer(key, true));
    }

    /// Asks the core under the window.
    pub fn with_app<T>(&mut self, ask: impl FnOnce(&App) -> T) -> T {
        let deck = self.shell.read_with(self.cx, |shell, _| shell.deck().clone());
        let host = deck.read_with(self.cx, |deck, _| deck.live().unwrap().host().clone());
        ask(nemora_shell::Host::app(&host))
    }

    pub fn notices(&mut self) -> Vec<String> {
        let board = self.shell.read_with(self.cx, |shell, _| shell.notices().clone());
        board.read_with(self.cx, |board, _| board.shown().map(|notice| notice.text.clone()).collect())
    }

    /// Waits for what another thread is asked for to be drawn.
    #[track_caller]
    pub fn wait_for(&mut self, id: &'static str) {
        let until = Instant::now() + Duration::from_secs(10);
        while !self.has(id) {
            self.bar();
            assert!(Instant::now() < until, "{id} is not drawn");
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    /// Waits until this is so.
    #[track_caller]
    pub fn wait_until(&mut self, what: &str, is_so: impl Fn(&mut Self) -> bool) {
        let until = Instant::now() + Duration::from_secs(10);
        while !is_so(self) {
            self.bar();
            assert!(Instant::now() < until, "{what}");
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    /// Hands on what the core says of its changes, as `outside::serve` does.
    fn hear(&mut self) {
        let parts = self.shell.read_with(self.cx, |shell, _| shell.parts().clone());
        let news = parts.deck.read_with(self.cx, |deck, _| deck.live().unwrap().news());
        while let Ok(news) = news.try_recv() {
            match news {
                News::Changed(kinds) => parts.shelf.update(self.cx, |shelf, cx| shelf.changed(kinds, cx)),
                News::Cloud => {
                    parts.cloud.update(self.cx, |cloud, cx| cloud.follow(cx));
                }
                _ => {}
            }
        }
        self.games().update(self.cx, |games, cx| games.follow(cx));
    }

    pub fn games(&self) -> Entity<Games> {
        self.shell.read_with(self.cx, |shell, _| shell.games().clone())
    }

    /// Presses a key by its GPUI name.
    /// Presses the keys and lets go of each: a focused button is pressed by Space and Enter as they
    /// come up.
    pub fn key(&mut self, name: &str) {
        for key in name.split(' ') {
            self.cx.simulate_keystrokes(key);
            let keystroke = Keystroke::parse_with_os(key, OperatingSystem::Windows).unwrap();
            self.cx.simulate_event(KeyUpEvent { keystroke });
        }
        self.cx.run_until_parked();
    }

    /// Lets the timers of the window go on by this much.
    pub fn pass(&mut self, time: Duration) {
        self.cx.executor().advance_clock(time);
        self.cx.run_until_parked();
    }

    /// Lets this much time go by, and what moves by the frames of the screen with it.
    pub fn move_on(&mut self, time: Duration) {
        self.pass(time);
        self.cx.update(|window, cx| window.simulate_next_frame(cx));
        self.cx.run_until_parked();
    }

    /// Whether the element is drawn.
    pub fn has(&mut self, id: &'static str) -> bool {
        self.hear();
        self.cx.run_until_parked();
        self.cx.debug_bounds(id).is_some()
    }

    pub fn page(&mut self) -> Page {
        self.cx.run_until_parked();
        self.shell.read_with(self.cx, |shell, cx| shell.navigation().read(cx).page().clone())
    }

    pub fn open(&mut self, page: Page) {
        let parts = self.shell.read_with(self.cx, |shell, _| shell.parts().clone());
        self.cx.update(|_, cx| parts.open(page, cx));
        self.cx.run_until_parked();
    }

    /// Writes what plays into a file as it sounds. Not through the panel's button: its answer comes
    /// from another thread, which the scheduler of the tests does not take.
    #[track_caller]
    pub fn save_sound(&mut self, to: &Path) {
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
    pub fn stop(&mut self) {
        let deck = self.shell.read_with(self.cx, |shell, _| shell.deck().clone());
        deck.update(self.cx, |deck, _| deck.stop());
    }

    /// Waits until the window shows this.
    #[track_caller]
    pub fn wait(&mut self, what: &str, is_so: impl Fn(&Bar) -> bool) -> Bar {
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
    pub fn place(&mut self, id: &'static str, share: f32) -> Point<Pixels> {
        self.hear();
        self.cx.run_until_parked();
        let bounds = self.cx.debug_bounds(id).unwrap_or_else(|| panic!("{id} is not drawn"));
        point(bounds.left() + bounds.size.width * share, bounds.center().y)
    }

    #[track_caller]
    pub fn click(&mut self, id: &'static str) {
        let at = self.place(id, 0.5);
        self.cx.simulate_click(at, Modifiers::default());
    }

    #[track_caller]
    pub fn right_click(&mut self, id: &'static str) {
        let (position, button, modifiers) = (self.place(id, 0.5), MouseButton::Right, Modifiers::default());
        self.cx.simulate_event(MouseDownEvent { position, button, modifiers, click_count: 1, first_mouse: false });
        self.cx.simulate_event(MouseUpEvent { position, button, modifiers, click_count: 1 });
    }

    /// Scrolls what is under the middle of the element, down by this many pixels.
    #[track_caller]
    pub fn wheel(&mut self, id: &'static str, down: f32) {
        let (position, delta) = (self.place(id, 0.5), ScrollDelta::Pixels(point(px(0.0), px(-down))));
        self.cx.simulate_event(ScrollEvent { position, delta, ..Default::default() });
    }

    /// Deletes the files of these songs for good. Not through the dialog, as `save_sound`.
    #[track_caller]
    pub fn delete(&mut self, songs: &[String]) {
        let deck = self.shell.read_with(self.cx, |shell, _| shell.deck().clone());
        let deleted = deck.read_with(self.cx, |deck, _| {
            let live = deck.live().unwrap();
            live.delete(live.files(songs), true)
        });
        deleted.recv_blocking().unwrap().unwrap();
    }

    #[track_caller]
    pub fn double_click(&mut self, id: &'static str) {
        let (position, button, modifiers) = (self.place(id, 0.5), MouseButton::Left, Modifiers::default());
        for click_count in [1, 2] {
            self.cx.simulate_event(MouseDownEvent { position, button, modifiers, click_count, first_mouse: false });
            self.cx.simulate_event(MouseUpEvent { position, button, modifiers, click_count });
        }
    }

    /// Presses the mouse on the slider, moves it above the bar and lets go there.
    #[track_caller]
    pub fn drag(&mut self, id: &'static str, from: f32, to: f32) {
        let (start, end) = (self.place(id, from), self.place(id, to) - point(px(0.0), px(200.0)));
        self.carry(start, end);
    }

    /// Drags one thing onto another.
    #[track_caller]
    pub fn drag_onto(&mut self, id: &'static str, onto: &'static str) {
        let (start, end) = (self.place(id, 0.5), self.place(onto, 0.5));
        self.carry(start, end);
    }

    /// Files from Explorer dragged to the middle of the window and dropped there.
    pub fn drop_files(&mut self, paths: &[PathBuf]) {
        let position = point(px(800.0), px(450.0));
        let paths = ExternalPaths(paths.iter().cloned().collect());
        self.cx.simulate_event(FileDropEvent::Entered { position, paths });
        self.cx.simulate_event(FileDropEvent::Pending { position });
        self.cx.simulate_event(FileDropEvent::Submit { position });
        self.cx.run_until_parked();
    }

    fn carry(&mut self, start: Point<Pixels>, end: Point<Pixels>) {
        let (button, modifiers) = (MouseButton::Left, Modifiers::default());
        let held = MouseDownEvent { position: start, button, modifiers, click_count: 1, first_mouse: false };
        self.cx.simulate_event(held);
        self.cx.simulate_event(MouseMoveEvent { position: end, pressed_button: Some(button), modifiers });
        self.cx.simulate_event(MouseUpEvent { position: end, button, modifiers, click_count: 1 });
    }
}

pub fn title(bar: &Bar) -> &str {
    bar.song.as_ref().map_or("", |song| &song.title)
}

pub fn seconds(bar: &Bar) -> f64 {
    bar.song.as_ref().map_or(0.0, |song| song.position_ms as f64 / 1000.0)
}

pub fn open<'a>(place: &Place, over: &Arc<AtomicBool>, cx: &'a mut TestAppContext) -> Stand<'a> {
    open_with(place, over, |live| live, cx)
}

/// The same with Cloud Sync.
pub fn open_synced<'a>(place: &Place, over: &Arc<AtomicBool>, cx: &'a mut TestAppContext) -> Stand<'a> {
    open_with(place, over, |live| live.with_cloud(|| ()), cx)
}

fn open_with<'a>(
    place: &Place,
    over: &Arc<AtomicBool>,
    with: impl FnOnce(Live) -> Live,
    cx: &'a mut TestAppContext,
) -> Stand<'a> {
    let mut library = data::load(&place.profile(), &ViewSource::default(), None, 0.0).unwrap();
    library.start_page = Page::Songs;
    let live = Live::open(&place.profile(), engine(over)).unwrap().offline().with_games_voice(games_voice(over));
    let live = with(live);
    // The core answers from threads of its own, which the scheduler takes for a mistake in the test
    // unless it was allowed to wait once.
    cx.executor().allow_parking();
    cx.executor().forbid_parking();
    cx.update(|cx| {
        gpui_kit::init(cx);
        cx.set_global(Tokens::for_appearance(Appearance::Dark));
        cx.set_global(Words::saved(Some("en")));
    });
    // Under the kit's root, as `gpui_kit::open_window` puts it: its layers, the selection of text among them.
    let made = Rc::new(RefCell::new(None));
    let (_, cx) = cx.add_window_view({
        let made = made.clone();
        move |window, cx| {
            let shell = cx.new(|cx| Shell::new(library, Some(live), window, cx));
            *made.borrow_mut() = Some(shell.clone());
            Root::new(shell, window, cx)
        }
    });
    let shell = made.borrow_mut().take().unwrap();
    cx.simulate_resize(size(px(1600.0), px(900.0)));
    // The focus is told of only in the window the user is in.
    cx.update(|window, _| window.activate_window());
    Stand { shell, cx }
}
