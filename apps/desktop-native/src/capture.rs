//! Writes a finished frame to a PNG for the parity stand.
//!
//! `Window::render_to_image` draws the current frame's scene into a texture
//! without presenting it, so the window needs neither focus nor visibility.
//! GPUI builds it only with test support, hence the `parity` feature; without it the module
//! only says so.

use std::path::PathBuf;

use gpui_kit::Window;
#[cfg(feature = "parity")]
use gpui_kit::{App, Keystroke, Modifiers, MouseMoveEvent, PlatformInput, point, px};

/// Input the stand sends before the shot, as its web driver does over CDP
/// (`tools/redesign/shots.mjs`, `Cdp.input`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Input {
    /// `hover:X,Y`: the mouse moves to that point of the window, in pixels.
    Hover(f32, f32),
    /// `tab:N`: Tab is pressed N times.
    Tab(u32),
}

impl Input {
    pub fn parse(step: &str) -> Result<Self, String> {
        let bad = || format!("--input takes hover:X,Y or tab:N, got {step}");
        match step.split_once(':') {
            Some(("hover", at)) => {
                let (x, y) = at.split_once(',').ok_or_else(bad)?;
                Ok(Input::Hover(x.parse().map_err(|_| bad())?, y.parse().map_err(|_| bad())?))
            }
            Some(("tab", count)) => Ok(Input::Tab(count.parse().map_err(|_| bad())?)),
            _ => Err(bad()),
        }
    }
}

/// Frames to wait before the shot: the first frame lays out, the next ones
/// settle anything that measured itself on the way.
#[cfg(feature = "parity")]
const SETTLE_FRAMES: u32 = 3;

/// Whether this build can photograph a frame.
pub const AVAILABLE: bool = cfg!(feature = "parity");

/// Writes the frame `SETTLE_FRAMES` frames from now to `path`, then quits; with `input`, the
/// input is sent once the window has settled (`SETTLE_FRAMES` frames: showing the window resets
/// GPUI's mouse position to the real cursor's) and the frame `SETTLE_FRAMES` after it is written.
/// Without the `parity` feature there is no read-back and nothing is armed; `main` refuses
/// `--capture` first.
pub fn arm(window: &Window, path: Option<PathBuf>, input: Vec<Input>) {
    #[cfg(feature = "parity")]
    if let Some(path) = path {
        if input.is_empty() {
            wait(window, SETTLE_FRAMES, path);
        } else {
            settle_then_send(window, SETTLE_FRAMES, input, path);
        }
    }
    #[cfg(not(feature = "parity"))]
    let _ = (window, path, input);
}

#[cfg(feature = "parity")]
fn settle_then_send(window: &Window, frames_left: u32, input: Vec<Input>, path: PathBuf) {
    window.on_next_frame(move |window, cx| {
        if frames_left > 0 {
            window.refresh();
            settle_then_send(window, frames_left - 1, input, path);
            return;
        }
        for step in input {
            send(step, window, cx);
        }
        window.refresh();
        wait(window, SETTLE_FRAMES, path);
    });
}

#[cfg(feature = "parity")]
fn send(step: Input, window: &mut Window, cx: &mut App) {
    match step {
        Input::Hover(x, y) => {
            let event =
                MouseMoveEvent { position: point(px(x), px(y)), pressed_button: None, modifiers: Modifiers::default() };
            window.dispatch_event(PlatformInput::MouseMove(event), cx);
        }
        Input::Tab(count) => {
            for _ in 0..count {
                let before = window.focused(cx);
                // The key press makes the input the keyboard's (`:focus-visible`); where nothing
                // binds Tab, the focus moves as the platform would move it.
                window.dispatch_keystroke(Keystroke::parse("tab").expect("a valid keystroke"), cx);
                if window.focused(cx) == before {
                    window.focus_next(cx);
                }
            }
        }
    }
}

#[cfg(feature = "parity")]
fn wait(window: &Window, frames_left: u32, path: PathBuf) {
    window.on_next_frame(move |window, cx| {
        if frames_left > 0 {
            window.refresh();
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
