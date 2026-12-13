//! `nemora-native [--theme light|dark] [--capture <file.png>]`
//!
//! With `--capture` (feature `parity`) the first finished frame is written to
//! the file and the app quits: the stand's way to photograph a surface
//! (docs/gpui/03-parity.md, section 4).

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::path::PathBuf;

use gpui_kit::{AppContext, Bounds, TaskExt, TitlebarOptions, WindowBounds, WindowOptions, px, size};
use nemora_desktop_native::capture;
use nemora_desktop_native::probe::Probe;
use nemora_desktop_native::theme::{Appearance, Tokens};

/// The web build's default client size is 1280×800; the stand photographs at 1600×900.
const WINDOW_SIZE: (f32, f32) = (1600.0, 900.0);

#[derive(Debug, Default)]
struct Args {
    appearance: Option<Appearance>,
    capture: Option<PathBuf>,
}

impl Args {
    fn parse(mut raw: impl Iterator<Item = String>) -> Result<Self, String> {
        let mut args = Self::default();
        while let Some(arg) = raw.next() {
            match arg.as_str() {
                "--theme" => {
                    args.appearance = Some(match raw.next().as_deref() {
                        Some("light") => Appearance::Light,
                        Some("dark") => Appearance::Dark,
                        other => return Err(format!("--theme takes light or dark, got {other:?}")),
                    });
                }
                "--capture" => {
                    let path = raw.next().ok_or("--capture takes a file path")?;
                    args.capture = Some(PathBuf::from(path));
                }
                other => return Err(format!("unknown argument {other}")),
            }
        }
        Ok(args)
    }
}

fn main() {
    let args = match Args::parse(std::env::args().skip(1)) {
        Ok(args) => args,
        Err(message) => {
            eprintln!("{message}");
            std::process::exit(2);
        }
    };
    let appearance = args.appearance.unwrap_or(Appearance::Dark);
    let capture = args.capture;
    if capture.is_some() && !capture::AVAILABLE {
        eprintln!("--capture needs a build with the `parity` feature");
        std::process::exit(2);
    }

    gpui_kit::application().run(move |cx| {
        gpui_kit::init(cx);
        cx.set_global(Tokens::for_appearance(appearance));

        let bounds = Bounds::centered(None, size(px(WINDOW_SIZE.0), px(WINDOW_SIZE.1)), cx);
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            titlebar: Some(TitlebarOptions {
                title: Some("Nemora".into()),
                appears_transparent: true,
                ..Default::default()
            }),
            window_min_size: Some(size(px(700.0), px(500.0))),
            ..Default::default()
        };
        let capture = capture.clone();
        gpui_kit::open_window(options, cx, move |window, cx| {
            capture::arm(window, capture.clone());
            cx.new(|_| Probe)
        })
        .detach_and_log_err(cx);
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(line: &str) -> Result<Args, String> {
        Args::parse(line.split_whitespace().map(String::from))
    }

    #[test]
    fn reads_theme_and_capture() {
        let args = parse("--theme light --capture out.png").unwrap();
        assert_eq!(args.appearance, Some(Appearance::Light));
        assert_eq!(args.capture, Some(PathBuf::from("out.png")));
        assert!(parse("--theme sepia").is_err());
        assert!(parse("--capture").is_err());
        assert!(parse("--what").is_err());
    }
}
