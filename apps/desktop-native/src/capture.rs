//! Writes a finished frame to a PNG for the parity stand.
//!
//! `Window::render_to_image` draws the current frame's scene into a texture
//! without presenting it, so the window needs neither focus nor visibility.
//! GPUI builds it only with test support, hence the `parity` feature; without it the module
//! only says so.

use std::path::PathBuf;
use std::time::Duration;

#[cfg(feature = "parity")]
use crate::motion::Clock;
use gpui_kit::{App, Window};
#[cfg(feature = "parity")]
use gpui_kit::{
    Bounds, KeyUpEvent, Keystroke, Modifiers, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent,
    OperatingSystem, Pixels, PlatformInput, Point, ScrollDelta, ScrollEvent, point, px,
};

/// Input the stand sends before the shot, as its web driver does over CDP
/// (`tools/redesign/shots.mjs`, `Cdp.input`).
#[derive(Debug, Clone, PartialEq)]
pub enum Input {
    /// `hover:X,Y`: the mouse moves to that point of the window, in pixels.
    Hover(f32, f32),
    /// `click:X,Y`: the mouse moves there and its left button is pressed.
    Click(f32, f32),
    /// `menu:X,Y`: the same with the right button.
    Menu(f32, f32),
    /// `drag:X,Y,X,Y`: what is at the first point is dragged to the second one and held there.
    Drag([f32; 4]),
    /// `tab:N`: Tab is pressed N times; Shift+Tab where N is below nought.
    Tab(i32),
    /// `key:NAME`: a key is pressed, by GPUI's name for it (`ctrl-up`).
    Key(String),
    /// `type:TEXT`: the text is typed into whatever has the focus.
    Type(String),
    /// `wheel:N`: what is under the mouse, or else the middle of the window, goes down by N pixels.
    Wheel(f32),
    /// `player:play`, `player:like`, `player:TITLE`: the player answers, as `Deck::pretend` has it;
    /// the window the stand photographs has none to ask.
    Player(String),
    /// `cloud:STAGE`: Cloud Sync is there, as `CloudSync::pretend` has it.
    Cloud(String),
    /// `shape:full`, `shape:normal`: the view takes that shape, the window staying as it is.
    Shape(String),
    /// `wait:MS`: the time a tooltip or a search takes.
    Wait(u64),
}

impl Input {
    pub fn parse(step: &str) -> Result<Self, String> {
        let bad = || {
            format!(
                "--input takes hover:X,Y, click:X,Y, menu:X,Y, drag:X,Y,X,Y, tab:N, key:NAME, type:TEXT, wheel:N, player:ANSWER, cloud:STAGE, shape:NAME or wait:MS, got {step}"
            )
        };
        let (name, value) = step.split_once(':').ok_or_else(bad)?;
        let at = || -> Option<(f32, f32)> {
            let (x, y) = value.split_once(',')?;
            Some((x.parse().ok()?, y.parse().ok()?))
        };
        let parsed = match name {
            "hover" => at().map(|(x, y)| Input::Hover(x, y)),
            "click" => at().map(|(x, y)| Input::Click(x, y)),
            "menu" => at().map(|(x, y)| Input::Menu(x, y)),
            "drag" => {
                let points: Option<Vec<f32>> = value.split(',').map(|side| side.parse().ok()).collect();
                points.and_then(|points| points.try_into().ok()).map(Input::Drag)
            }
            "tab" => value.parse().ok().map(Input::Tab),
            "key" => Some(Input::Key(value.to_owned())),
            "type" => Some(Input::Type(value.to_owned())),
            "wheel" => value.parse().ok().map(Input::Wheel),
            "player" => Some(Input::Player(value.to_owned())),
            "cloud" => Some(Input::Cloud(value.to_owned())),
            "shape" => Some(Input::Shape(value.to_owned())),
            "wait" => value.parse().ok().map(Input::Wait),
            _ => None,
        };
        parsed.ok_or_else(bad)
    }
}

/// Frames to wait before the shot: the first frame lays out, the next ones
/// settle anything that measured itself on the way.
#[cfg(feature = "parity")]
const SETTLE_FRAMES: u32 = 3;

/// Whether this build can photograph a frame.
pub const AVAILABLE: bool = cfg!(feature = "parity");

/// Sends `input` once the window has settled (`SETTLE_FRAMES` frames), writes the frame
/// `SETTLE_FRAMES` after it to `path`, then quits. The mouse leaves the window first: showing it
/// puts GPUI's mouse where the real cursor is, and that may be over something.
/// Without the `parity` feature there is no read-back and nothing is armed; `main` refuses
/// `--capture` first.
///
/// Everything is where its movement ends; with `motion` what the last step sets going is photographed
/// that far on its way.
pub fn arm(window: &Window, path: Option<PathBuf>, mut input: Vec<Input>, motion: Option<Duration>, cx: &mut App) {
    #[cfg(feature = "parity")]
    if let Some(path) = path {
        cx.set_global(Clock::Settled);
        use_us_keyboard();
        input.insert(0, Input::Hover(-1.0, -1.0));
        settle_then_send(window, SETTLE_FRAMES, input, Shot { path, motion });
    }
    #[cfg(not(feature = "parity"))]
    let _ = (window, path, &mut input, motion, cx);
}

/// The keys of `--input` are named as on a US keyboard, wherever the user's layout has them: this
/// thread reads them by that layout, if the user has it.
#[cfg(all(feature = "parity", windows))]
fn use_us_keyboard() {
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        ACTIVATE_KEYBOARD_LAYOUT_FLAGS, ActivateKeyboardLayout, GetKeyboardLayoutList, HKL,
    };
    const US: usize = 0x0409;
    let mut layouts = [HKL::default(); 32];
    // SAFETY: the list is as long as its slice, and a layout in it is loaded already.
    unsafe {
        let count = GetKeyboardLayoutList(Some(&mut layouts)).clamp(0, 32) as usize;
        if let Some(us) = layouts[..count].iter().find(|layout| layout.0 as usize >> 16 & 0xFFFF == US) {
            let _ = ActivateKeyboardLayout(*us, ACTIVATE_KEYBOARD_LAYOUT_FLAGS(0));
        }
    }
}

#[cfg(all(feature = "parity", not(windows)))]
fn use_us_keyboard() {}

/// What the stand's steps reach in the window: the player for [`Input::Player`], its shapes for
/// [`Input::Shape`].
#[cfg(feature = "parity")]
#[derive(Clone)]
pub struct Stand {
    pub deck: gpui_kit::Entity<crate::deck::Deck>,
    pub shapes: gpui_kit::Entity<crate::shapes::Shapes>,
    pub cloud: gpui_kit::Entity<crate::cloud::CloudSync>,
}

#[cfg(feature = "parity")]
impl gpui_kit::Global for Stand {}

#[cfg(feature = "parity")]
struct Shot {
    path: PathBuf,
    motion: Option<Duration>,
}

#[cfg(feature = "parity")]
fn settle_then_send(window: &Window, frames_left: u32, input: Vec<Input>, shot: Shot) {
    window.on_next_frame(move |window, _| {
        if frames_left > 0 {
            window.refresh();
            settle_then_send(window, frames_left - 1, input, shot);
            return;
        }
        send_all(window, input.into_iter(), shot);
    });
}

/// Each step meets the window as the one before it left it, drawn.
#[cfg(feature = "parity")]
fn send_all(window: &Window, mut steps: std::vec::IntoIter<Input>, shot: Shot) {
    window.on_next_frame(move |window, cx| {
        let Some(step) = steps.next() else {
            window.refresh();
            wait(window, SETTLE_FRAMES, shot.path);
            return;
        };
        // The last step that is not a wait sets the motion going; waits after it let work in the
        // background (a cover's tone) come in before the shot.
        let is_last = steps.as_slice().iter().all(|step| matches!(step, Input::Wait(_)));
        if let Some(at) = shot.motion.filter(|_| is_last && !matches!(step, Input::Wait(_))) {
            cx.set_global(Clock::Held { from: cx.background_executor().now(), at });
        }
        if let Input::Wait(ms) = step {
            let over = cx.background_executor().timer(std::time::Duration::from_millis(ms));
            window
                .spawn(cx, async move |cx| {
                    over.await;
                    let _ = cx.update(|window, _| {
                        window.refresh();
                        send_all(window, steps, shot);
                    });
                })
                .detach();
            return;
        }
        send(step, window, cx);
        window.refresh();
        send_all(window, steps, shot);
    });
}

#[cfg(feature = "parity")]
fn move_to(position: Point<Pixels>, window: &mut Window, cx: &mut App) {
    let event = MouseMoveEvent { position, pressed_button: None, modifiers: Modifiers::default() };
    window.dispatch_event(PlatformInput::MouseMove(event), cx);
}

#[cfg(feature = "parity")]
fn press(button: MouseButton, position: Point<Pixels>, window: &mut Window, cx: &mut App) {
    move_to(position, window, cx);
    let modifiers = Modifiers::default();
    let down = MouseDownEvent { button, position, modifiers, click_count: 1, first_mouse: false };
    window.dispatch_event(PlatformInput::MouseDown(down), cx);
    let up = MouseUpEvent { button, position, modifiers, click_count: 1 };
    window.dispatch_event(PlatformInput::MouseUp(up), cx);
}

#[cfg(feature = "parity")]
fn press_key(name: &str, window: &mut Window, cx: &mut App) {
    match Keystroke::parse_with_os(name, OperatingSystem::Windows) {
        Ok(keystroke) => {
            window.dispatch_keystroke(keystroke.clone(), cx);
            // Let go of it too: a focused button is pressed by Space and Enter as they come up.
            window.dispatch_event(PlatformInput::KeyUp(KeyUpEvent { keystroke }), cx);
        }
        Err(_) => eprintln!("--input key:{name}: GPUI knows no such key"),
    }
}

#[cfg(feature = "parity")]
fn send(step: Input, window: &mut Window, cx: &mut App) {
    match step {
        Input::Hover(x, y) => move_to(point(px(x), px(y)), window, cx),
        Input::Click(x, y) => press(MouseButton::Left, point(px(x), px(y)), window, cx),
        Input::Menu(x, y) => press(MouseButton::Right, point(px(x), px(y)), window, cx),
        Input::Drag([x, y, to_x, to_y]) => {
            let (button, modifiers) = (MouseButton::Left, Modifiers::default());
            let (position, to) = (point(px(x), px(y)), point(px(to_x), px(to_y)));
            move_to(position, window, cx);
            let down = MouseDownEvent { button, position, modifiers, click_count: 1, first_mouse: false };
            window.dispatch_event(PlatformInput::MouseDown(down), cx);
            // A drag begins once the mouse has gone a little way.
            for position in [position + point(px(0.0), px(8.0)), to] {
                let event = MouseMoveEvent { position, pressed_button: Some(button), modifiers };
                window.dispatch_event(PlatformInput::MouseMove(event), cx);
            }
        }
        Input::Tab(count) => {
            let (key, is_back) = if count < 0 { ("shift-tab", true) } else { ("tab", false) };
            for _ in 0..count.unsigned_abs() {
                let before = window.focused(cx);
                // The key press makes the input the keyboard's (`:focus-visible`); where nothing
                // binds Tab, the focus moves as the platform would move it.
                press_key(key, window, cx);
                if window.focused(cx) == before {
                    if is_back {
                        window.focus_prev(cx);
                    } else {
                        window.focus_next(cx);
                    }
                }
            }
        }
        Input::Key(name) => press_key(&name, window, cx),
        Input::Type(text) => {
            for letter in text.chars() {
                let name = if letter == ' ' { "space".to_owned() } else { letter.to_string() };
                let keystroke = Keystroke { key: name, key_char: Some(letter.to_string()), ..Keystroke::default() };
                window.dispatch_keystroke(keystroke, cx);
            }
        }
        Input::Wheel(down) => {
            let delta = ScrollDelta::Pixels(point(px(0.0), px(-down)));
            // Where the mouse was put, or else in the middle.
            let inside = Bounds { origin: Point::default(), size: window.viewport_size() };
            let mouse = window.mouse_position();
            let position = if inside.contains(&mouse) { mouse } else { inside.center() };
            move_to(position, window, cx);
            let event = ScrollEvent { position, delta, ..ScrollEvent::default() };
            window.dispatch_event(PlatformInput::Scroll(event), cx);
        }
        Input::Player(says) => {
            if let Some(Stand { deck, .. }) = cx.try_global::<Stand>().cloned() {
                deck.update(cx, |deck, cx| deck.pretend(&says, cx));
            }
        }
        Input::Cloud(stage) => {
            if let Some(Stand { cloud, .. }) = cx.try_global::<Stand>().cloned() {
                cloud.update(cx, |cloud, cx| cloud.pretend(&stage, cx));
            }
        }
        Input::Shape(name) => match (cx.try_global::<Stand>().cloned(), shape_named(&name)) {
            (Some(Stand { shapes, .. }), Some(shape)) => shapes.update(cx, |shapes, cx| shapes.show(shape, cx)),
            _ => eprintln!("--input shape:{name}: no such shape"),
        },
        // `send_all` keeps the time itself.
        Input::Wait(_) => {}
    }
}

#[cfg(feature = "parity")]
fn shape_named(name: &str) -> Option<crate::shapes::Shape> {
    use crate::shapes::Shape;
    Some(match name {
        "normal" => Shape::Normal,
        "full" => Shape::Full,
        "mini" => Shape::Mini,
        _ => return None,
    })
}

#[cfg(feature = "parity")]
fn wait(window: &Window, frames_left: u32, path: PathBuf) {
    window.on_next_frame(move |window, cx| {
        if frames_left > 0 {
            // `NEMORA_CAPTURE_REUSED`: the frames before the shot draw the shell anew and reuse
            // every part GPUI keeps (third_party/gpui/NEMORA.md, F33), so the shot shows what reuse
            // draws; else everything is drawn anew.
            if std::env::var_os("NEMORA_CAPTURE_REUSED").is_some() {
                cx.notify(gpui_kit::base::Root::read(window, cx).view().entity_id());
            } else {
                window.refresh();
            }
            wait(window, frames_left - 1, path);
            return;
        }
        let code = match window.render_to_image() {
            Ok(frame) => match frame.save(&path) {
                Ok(()) => {
                    println!("captured {}x{} to {}", frame.width(), frame.height(), path.display());
                    0
                }
                Err(e) => {
                    eprintln!("could not write {}: {e}", path.display());
                    1
                }
            },
            Err(e) => {
                eprintln!("frame read-back failed: {e:#}");
                1
            }
        };
        cx.quit();
        if code != 0 {
            std::process::exit(code);
        }
    });
}
