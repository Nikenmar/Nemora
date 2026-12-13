//! Writes a finished frame to a PNG for the parity stand.
//!
//! `Window::render_to_image` draws the current frame's scene into a texture
//! without presenting it, so the window needs neither focus nor visibility.
//! GPUI builds it only with test support, hence the `parity` feature; without it the module
//! only says so.

use std::path::PathBuf;

use gpui_kit::Window;

/// Frames to wait before the shot: the first frame lays out, the next ones
/// settle anything that measured itself on the way.
#[cfg(feature = "parity")]
const SETTLE_FRAMES: u32 = 3;

/// Whether this build can photograph a frame.
pub const AVAILABLE: bool = cfg!(feature = "parity");

/// Writes the frame `SETTLE_FRAMES` frames from now to `path`, then quits. Without the `parity`
/// feature there is no read-back and nothing is armed; `main` refuses `--capture` first.
pub fn arm(window: &Window, path: Option<PathBuf>) {
    #[cfg(feature = "parity")]
    if let Some(path) = path {
        wait(window, SETTLE_FRAMES, path);
    }
    #[cfg(not(feature = "parity"))]
    let _ = (window, path);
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
