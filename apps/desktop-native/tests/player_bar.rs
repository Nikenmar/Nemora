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
use nemora_app::view_state::Repeat;
use nemora_audio::Player;
use nemora_desktop_native::data::{self, ViewSource};
use nemora_desktop_native::player::{Bar, Live};
use nemora_desktop_native::shell::Shell;
use nemora_desktop_native::theme::{Appearance, Tokens};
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

/// A profile in a folder of its own with the songs `a`, `b` and `c`, twenty seconds each.
struct Place(PathBuf);

impl Place {
    fn new() -> Self {
        let dir = std::env::temp_dir().join(format!("nemora-player-bar-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let music = dir.join("music");
        std::fs::create_dir_all(&music).unwrap();
        for (name, half_period) in [("a", 70), ("b", 110), ("c", 190)] {
            write_wav(&music.join(format!("{name}.wav")), 20, half_period);
        }
        let app = App::open(&dir.join("profile")).unwrap();
        app.write(|db| nemora_core::scan::scan_folders(db, &app.covers, std::slice::from_ref(&music))).unwrap();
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
        let bar = self.shell.update(self.cx, |shell, cx| {
            shell.follow(cx);
            shell.bar().clone()
        });
        self.cx.run_until_parked();
        bar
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
    let library = data::load(&place.profile(), &ViewSource::default(), None, 0.0).unwrap();
    let live = Live::open(&place.profile(), engine(over)).unwrap();
    let tokens = Tokens::for_appearance(Appearance::Dark);
    cx.update(|cx| {
        gpui_kit::init(cx);
        cx.set_global(tokens.clone());
    });
    let (shell, cx) = cx.add_window_view(|_, cx| Shell::new(library, &tokens).with_live(live, cx));
    cx.simulate_resize(size(px(1600.0), px(900.0)));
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

    stand.click("next");
    stand.wait("the next one", |bar| title(bar) == "c" && bar.is_playing);
    stand.click("previous");
    stand.wait("back again", |bar| title(bar) == "b" && bar.is_playing);

    stand.drag("seek-bar", 0.1, 0.5);
    stand.wait("the middle of the song", |bar| (10.0..12.0).contains(&seconds(bar)) && bar.is_playing);
    stand.click("play-pause");
    stand.wait("a pause", |bar| !bar.is_playing);

    stand.drag("volume-bar", 0.9, 0.25);
    stand.wait("a quarter of the volume", |bar| (bar.volume - 25.0).abs() <= 1.0);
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

    // The window goes: the player writes everything first.
    stand.shell.update(stand.cx, |shell, _| shell.stop());
    drop(stand);

    let mut stand = open(&place, &over, cx);
    let bar = stand.wait("the same song where it was", |bar| title(bar) == "b" && seconds(bar) >= 10.0);
    assert!(!bar.is_playing && bar.is_muted && bar.is_liked);
    assert_eq!((bar.repeat, bar.volume.round()), (Repeat::All, 25.0));
    stand.shell.update(stand.cx, |shell, _| shell.stop());
    over.store(true, Ordering::Relaxed);
}
