//! `nemora-native [--theme light|dark] [--profile <dir>] [--fresh-view] [--set <path>=<JSON>]... [--playing <song title>] [--prompt <name>] [--input <step>]... [--capture <file.png>]`
//!
//! `--profile` is a Nemora profile folder (`nemora.db`, `covers`), opened read-only: the stand
//! passes a copy of the reference profile. The window starts in the theme saved there unless
//! `--theme` names one, and follows the view's saved state: the Songs order, the player's song and
//! controls. `--fresh-view` starts from the view's defaults instead, as a stand run's new web
//! storage does, and `--set` changes one value by its dotted path
//! (`--set playback.volume.isMuted=true`). `--playing` puts that song in the player bar, 40% in, as
//! the stand's web run does. `--prompt` opens a dialog over the shell, as the stand's step
//! `prompt <name>` (only `showcase` so far).
//!
//! With `--capture` (feature `parity`) the first finished frame is written to
//! the file and the app quits: the stand's way to photograph a surface
//! (docs/gpui/03-parity.md, section 4). `--input hover:X,Y` and `--input tab:N` (repeatable) are
//! sent once the window has settled (three frames), as the stand's web driver sends them over CDP.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::path::PathBuf;

use gpui_kit::{AppContext, Bounds, TaskExt, TitlebarOptions, WindowBounds, WindowOptions, px, size};
use nemora_desktop_native::capture;
use nemora_desktop_native::data::{self, Library, ViewSource};
use nemora_desktop_native::fonts;
use nemora_desktop_native::geometry;
use nemora_desktop_native::reveal;
use nemora_desktop_native::shell::{OpenPrompt, Shell};
use nemora_desktop_native::theme::{Appearance, Tokens};

/// The size the stand photographs at (`--capture`); otherwise the window opens where the web build
/// left it (`geometry.rs`).
const CAPTURE_SIZE: (f32, f32) = (1600.0, 900.0);

#[derive(Debug, Default)]
struct Args {
    appearance: Option<Appearance>,
    capture: Option<PathBuf>,
    profile: Option<PathBuf>,
    playing: Option<String>,
    prompt: Option<OpenPrompt>,
    input: Vec<capture::Input>,
    view: ViewSource,
    /// `--snapped-layout`: GPUI's own rounding of every length before layout, to measure it.
    snapped_layout: bool,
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
                "--profile" => args.profile = Some(PathBuf::from(raw.next().ok_or("--profile takes a folder")?)),
                "--snapped-layout" => args.snapped_layout = true,
                "--playing" => args.playing = Some(raw.next().ok_or("--playing takes a song title")?),
                "--prompt" => {
                    let name = raw.next().ok_or("--prompt takes a dialog name")?;
                    args.prompt = Some(OpenPrompt::from_name(&name).ok_or(format!("no dialog named {name}"))?);
                }
                "--fresh-view" => args.view.fresh = true,
                "--set" => args.view.sets.push(ViewSource::parse_set(&raw.next().ok_or("--set takes <path>=<JSON>")?)?),
                "--input" => args.input.push(capture::Input::parse(&raw.next().ok_or("--input takes a step")?)?),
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
    // `--theme`, else the profile's stored theme, else dark (the view's default).
    let appearance = args.appearance.unwrap_or_else(|| {
        let dark = args.profile.as_deref().map_or(Ok(true), data::is_dark).unwrap_or_else(|message| {
            eprintln!("{message}");
            true
        });
        if dark { Appearance::Dark } else { Appearance::Light }
    });
    let capture = args.capture;
    let input = args.input;
    if capture.is_some() && !capture::AVAILABLE {
        eprintln!("--capture needs a build with the `parity` feature");
        std::process::exit(2);
    }

    let snapped_layout = args.snapped_layout;
    let saved_geometry = match (&capture, &args.profile) {
        (None, Some(profile)) => geometry::saved(profile),
        _ => None,
    };
    let prompt = args.prompt;
    let library = match &args.profile {
        Some(profile) => match data::load(profile, &args.view, args.playing.as_deref(), 0.4) {
            Ok(library) => library,
            Err(message) => {
                eprintln!("{message}");
                std::process::exit(1);
            }
        },
        None => Library::empty(),
    };

    gpui_kit::application().run(move |cx| {
        gpui_kit::init(cx);
        // Lay out in fractions of a pixel, as Chromium does (third_party/gpui-pre/NEMORA.md, F1).
        gpui_kit::set_fractional_layout(!snapped_layout);
        // WebView2 draws text with grayscale anti-aliasing, not ClearType's coloured fringes.
        cx.set_text_rendering_mode(gpui_kit::TextRenderingMode::Grayscale);
        if let Err(message) = fonts::load(cx) {
            eprintln!("{message}");
            std::process::exit(1);
        }
        let tokens = Tokens::for_appearance(appearance);
        cx.set_global(tokens.clone());

        let (display_id, bounds) = if capture.is_some() {
            (None, Bounds::centered(None, size(px(CAPTURE_SIZE.0), px(CAPTURE_SIZE.1)), cx))
        } else {
            geometry::initial(saved_geometry, cx)
        };
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            display_id,
            titlebar: Some(TitlebarOptions {
                title: Some("Nemora".into()),
                appears_transparent: true,
                ..Default::default()
            }),
            window_min_size: Some(size(px(geometry::MIN_SIZE.0 as f32), px(geometry::MIN_SIZE.1 as f32))),
            // Shown by `reveal::hold` once there is a frame to show; a window the stand photographs
            // is shown at once but never activated, and `reveal::conceal` keeps it off the screen.
            show: capture.is_some(),
            focus: capture.is_none(),
            ..Default::default()
        };
        let capture = capture.clone();
        gpui_kit::open_window(options, cx, move |window, cx| {
            if capture.is_some() {
                reveal::conceal(window);
            } else {
                reveal::hold(window);
            }
            capture::arm(window, capture.clone(), input.clone());
            let library = library.clone();
            cx.new(|_| Shell::new(library, &tokens).with_prompt(prompt))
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
        let args = parse("--theme light --capture out.png --profile E:/p --playing Key --prompt showcase").unwrap();
        assert_eq!(args.prompt, Some(OpenPrompt::Showcase));
        assert!(parse("--prompt nope").is_err());
        assert_eq!(args.profile, Some(PathBuf::from("E:/p")));
        assert_eq!(args.playing.as_deref(), Some("Key"));
        assert_eq!(args.appearance, Some(Appearance::Light));
        assert_eq!(args.capture, Some(PathBuf::from("out.png")));
        assert!(parse("--theme sepia").is_err());
        assert!(parse("--capture").is_err());
        assert!(parse("--what").is_err());
    }

    #[test]
    fn reads_input_steps_in_order() {
        let args = parse("--input hover:402.5,212 --input tab:3").unwrap();
        assert_eq!(args.input, vec![capture::Input::Hover(402.5, 212.0), capture::Input::Tab(3)]);
        assert!(parse("--input hover:1").is_err());
        assert!(parse("--input tab:x").is_err());
        assert!(parse("--input press:1,2").is_err());
    }
}
