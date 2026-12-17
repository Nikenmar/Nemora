//! `nemora-native [--theme light|dark] [--profile <dir>] [--play] [--fresh-view] [--set <path>=<JSON>]... [--less-of <artist>]... [--playing <song title>] [--open <page>] [--prompt <name>] [--duel <title> <title>] [--guessr <title>] [--update <stage>] [--now <ms>] [--input <step>]... [--size <W>x<H>] [--capture <file.png>]`
//!
//! `--profile` is a Nemora profile folder (`nemora.db`, `covers`), opened read-only: the stand
//! passes a copy of the reference profile. The window starts in the theme saved there unless
//! `--theme` names one, and follows the view's saved state: the Songs order, the player's song and
//! controls. `--fresh-view` starts from the view's defaults instead, as a stand run's new web
//! storage does, and `--set` changes one value by its dotted path
//! (`--set playback.volume.isMuted=true`). `--playing` puts that song in the player bar, 40% in, as
//! the stand's web run does. `--open` goes on from the start page to the one the view calls so
//! (`--open Songs`, `--open 'GenreInfo:{"genreId":"Rock"}'`). `--prompt` opens a dialog over the shell, as the stand's step
//! `prompt <name>`, `--duel` the duel of the two songs with these titles, and `--guessr` Song Guessr with this song to
//! guess. `--now` stops the clock at this moment (Unix time in milliseconds), as `NEMORA_BENCH_NOW` does for the stand.
//!
//! `--play` opens the profile for writing and plays from it: the last song comes back where it was,
//! the player bar works, and what is heard is recorded there. It is refused for the profile of the
//! installed Nemora, which a build under development must not write to: pass a copy.
//!
//! With `--capture` (feature `parity`) the first finished frame is written to
//! the file and the app quits: the stand's way to photograph a surface
//! (docs/gpui/03-parity.md, section 4), at 1600 × 900 unless `--size` says
//! otherwise. `--input` (repeatable: `hover:X,Y`, `click:X,Y`, `menu:X,Y`, `drag:X,Y,X,Y`, `tab:N`, `key:NAME`,
//! `type:TEXT`, `wheel:N`, `player:ANSWER`, `shape:NAME`, `wait:MS`) is sent once the window has settled, as the stand's
//! web driver sends its own over CDP.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::path::PathBuf;
use std::time::Duration;

use gpui_kit::{AppContext, Bounds, TaskExt, TitlebarOptions, WindowBounds, WindowOptions, px, size};
use nemora_desktop_native::capture;
use nemora_desktop_native::data::{self, Library, ViewSource};
use nemora_desktop_native::fonts;
use nemora_desktop_native::geometry;
use nemora_desktop_native::layers::update::Stage;
use nemora_desktop_native::navigation::Page;
use nemora_desktop_native::player::{Live, is_installed_profile};
use nemora_desktop_native::reveal;
use nemora_desktop_native::shapes::Shape;
use nemora_desktop_native::shell::{OpenPrompt, Shell, update_stage};
use nemora_desktop_native::theme::{Appearance, Tokens};
use nemora_desktop_native::words::Words;

/// The size the stand photographs at (`--capture`); otherwise the window opens where the web build
/// left it (`geometry.rs`).
const CAPTURE_SIZE: (f32, f32) = (1600.0, 900.0);

#[derive(Debug, Default)]
struct Args {
    appearance: Option<Appearance>,
    capture: Option<PathBuf>,
    profile: Option<PathBuf>,
    playing: Option<String>,
    play: bool,
    open: Option<Page>,
    prompt: Option<OpenPrompt>,
    /// `--duel <title> <title>`: the duel of these two songs.
    duel: Option<[String; 2]>,
    /// `--guessr <title>`: Song Guessr with this song to guess.
    guessr: Option<String>,
    /// `--update offer|downloading|installing`: the card of a made-up version.
    update: Option<Stage>,
    input: Vec<capture::Input>,
    view: ViewSource,
    size: Option<(f32, f32)>,
    /// `--shape mini|full`, as the stand asks for it (`player mini`).
    shape: Option<Shape>,
    /// `--motion <ms>`: what the last `--input` that is not a wait sets going stands this far on its way.
    motion: Option<Duration>,
    /// `--now <ms since 1970>`: the clock stands still there, as the reference's did.
    now: Option<i64>,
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
                "--play" => args.play = true,
                "--size" => {
                    let size = raw.next().ok_or("--size takes <W>x<H>")?;
                    let sides = size.split_once('x').and_then(|(w, h)| Some((w.parse().ok()?, h.parse().ok()?)));
                    args.size = Some(sides.ok_or(format!("--size takes <W>x<H>, got {size}"))?);
                }
                "--shape" => {
                    args.shape = Some(match raw.next().as_deref() {
                        Some("mini") => Shape::Mini,
                        Some("full") => Shape::Full,
                        other => return Err(format!("--shape takes mini or full, got {other:?}")),
                    });
                }
                "--now" => {
                    let now = raw.next().and_then(|now| now.parse().ok());
                    args.now = Some(now.ok_or("--now takes milliseconds since 1970")?);
                }
                "--motion" => {
                    let at = raw.next().and_then(|at| at.parse().ok()).map(Duration::from_millis);
                    args.motion = Some(at.ok_or("--motion takes milliseconds")?);
                }
                "--snapped-layout" => args.snapped_layout = true,
                "--playing" => args.playing = Some(raw.next().ok_or("--playing takes a song title")?),
                "--open" => {
                    let title = raw.next().ok_or("--open takes a page")?;
                    args.open = Some(page(&title).ok_or(format!("no page named {title}"))?);
                }
                "--prompt" => {
                    let name = raw.next().ok_or("--prompt takes a dialog name")?;
                    args.prompt = Some(OpenPrompt::from_name(&name).ok_or(format!("no dialog named {name}"))?);
                }
                "--duel" => {
                    let mut title = || raw.next().ok_or("--duel takes the titles of two songs");
                    args.duel = Some([title()?, title()?]);
                }
                "--guessr" => args.guessr = Some(raw.next().ok_or("--guessr takes a song title")?),
                "--less-of" => args.view.less_of.push(raw.next().ok_or("--less-of takes an artist")?),
                "--fresh-view" => args.view.fresh = true,
                "--set" => args.view.sets.push(ViewSource::parse_set(&raw.next().ok_or("--set takes <path>=<JSON>")?)?),
                "--update" => {
                    let name = raw.next().ok_or("--update takes a stage")?;
                    args.update = Some(update_stage(&name).ok_or(format!("no stage of an update named {name}"))?);
                }
                "--input" => args.input.push(capture::Input::parse(&raw.next().ok_or("--input takes a step")?)?),
                "--capture" => {
                    let path = raw.next().ok_or("--capture takes a file path")?;
                    args.capture = Some(PathBuf::from(path));
                }
                other => return Err(format!("unknown argument {other}")),
            }
        }
        if args.play {
            let Some(profile) = &args.profile else { return Err("--play takes a --profile".to_owned()) };
            if is_installed_profile(profile) {
                return Err("--play is not for the installed Nemora's profile: pass a copy of it".to_owned());
            }
            if args.capture.is_some() || args.playing.is_some() || args.view != ViewSource::default() {
                return Err("--play goes on from the profile as it is".to_owned());
            }
        }
        Ok(args)
    }
}

/// `Songs`, or a page with its data: `AlbumInfo:{"albumId":"…"}`.
fn page(named: &str) -> Option<Page> {
    match named.split_once(':') {
        Some((title, data)) => Page::from_view(title, Some(&serde_json::from_str(data).ok()?)),
        None => Page::from_view(named, None),
    }
}

/// Nemora's own warnings, to the console it was started from; GPUI's are left out.
struct Console;

impl log::Log for Console {
    fn enabled(&self, about: &log::Metadata) -> bool {
        about.level() <= log::Level::Warn && about.target().starts_with("nemora")
    }

    fn log(&self, record: &log::Record) {
        if self.enabled(record.metadata()) {
            eprintln!("{}: {}", record.target(), record.args());
        }
    }

    fn flush(&self) {}
}

fn main() {
    if log::set_logger(&Console).is_ok() {
        log::set_max_level(log::LevelFilter::Warn);
    }
    let args = match Args::parse(std::env::args().skip(1)) {
        Ok(args) => args,
        Err(message) => {
            eprintln!("{message}");
            std::process::exit(2);
        }
    };
    if let Some(now) = args.now {
        nemora_core::time::freeze_now(now);
    }
    // What the last run left for this one to do before the profile is opened.
    if let Some(profile) = args.profile.as_deref().filter(|_| args.play)
        && let Err(error) = nemora_shell::appdata::apply_staged(profile)
    {
        eprintln!("what was left for this start: {error}");
        std::process::exit(1);
    }
    // `--theme`, else the profile's stored theme, else dark (the view's default).
    let appearance = args.appearance.unwrap_or_else(|| {
        let dark = args.profile.as_deref().map_or(Ok(true), data::is_dark).unwrap_or_else(|message| {
            eprintln!("{message}");
            true
        });
        if dark { Appearance::Dark } else { Appearance::Light }
    });
    let capture = args.capture;
    let (input, motion) = (args.input, args.motion);
    let capture_size = args.size.unwrap_or(CAPTURE_SIZE);
    if capture.is_some() && !capture::AVAILABLE {
        eprintln!("--capture needs a build with the `parity` feature");
        std::process::exit(2);
    }

    let snapped_layout = args.snapped_layout;
    let (open, prompt, update, shape) = (args.open, args.prompt, args.update, args.shape);
    let (duel, guessr) = (args.duel, args.guessr);
    let words = args.profile.as_deref().map_or_else(|| Words::saved(None), Words::of_profile);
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

    let live = match &args.profile {
        Some(profile) if args.play => match Live::open(profile, nemora_shell::music::device()) {
            Ok(live) => Some(live),
            Err(message) => {
                eprintln!("{message}");
                std::process::exit(1);
            }
        },
        _ => None,
    };

    gpui_kit::application().run(move |cx| {
        gpui_kit::init(cx);
        cx.set_restart_arguments(std::env::args_os().skip(1).collect());
        // Lay out in fractions of a pixel, as Chromium does (third_party/gpui/NEMORA.md, F1).
        gpui_kit::set_fractional_layout(!snapped_layout);
        // WebView2 draws text with grayscale anti-aliasing, not ClearType's coloured fringes.
        cx.set_text_rendering_mode(gpui_kit::TextRenderingMode::Grayscale);
        if let Err(message) = fonts::load(cx) {
            eprintln!("{message}");
            std::process::exit(1);
        }
        cx.set_global(Tokens::for_appearance(appearance));
        cx.set_global(words);

        let (display_id, bounds) = if capture.is_some() {
            (None, Bounds::centered(None, size(px(capture_size.0), px(capture_size.1)), cx))
        } else {
            geometry::initial(library.places.main, cx)
        };
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            display_id,
            titlebar: Some(TitlebarOptions {
                title: Some("Nemora".into()),
                appears_transparent: true,
                ..Default::default()
            }),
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
            capture::arm(window, capture.clone(), input.clone(), motion, cx);
            let library = library.clone();
            cx.new(|cx| {
                let shell = Shell::new(library, live, window, cx).with_prompt(prompt, window, cx);
                let shell = shell.with_update(update, cx).serving(window, cx).with_duel(duel, window, cx);
                let shell = shell.with_guessr(guessr, window, cx);
                let shell = match shape {
                    Some(shape) => shell.with_shape(shape, cx),
                    None => shell,
                };
                #[cfg(feature = "parity")]
                cx.set_global(capture::Stand { deck: shell.deck().clone(), shapes: shell.shapes().clone() });
                if let Some(page) = open {
                    shell.navigation().update(cx, |navigation, cx| navigation.open(page, cx));
                }
                shell
            })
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
        assert_eq!(parse("--open Songs").unwrap().open, Some(Page::Songs));
        let genre = parse(r#"--open GenreInfo:{"genreId":"Rock"}"#).unwrap().open;
        assert_eq!(genre, Some(Page::Genre { id: "Rock".to_owned() }));
        assert!(parse("--open GenreInfo").is_err());
        assert!(parse("--open Nowhere").is_err());
        assert_eq!(parse("--shape mini").unwrap().shape, Some(Shape::Mini));
        assert!(parse("--shape round").is_err());
        assert_eq!(parse("--size 900x600").unwrap().size, Some((900.0, 600.0)));
        assert!(parse("--size 900").is_err());
        assert_eq!(parse("--now 1797163200000").unwrap().now, Some(1_797_163_200_000));
        assert!(parse("--now today").is_err());
        assert_eq!(args.profile, Some(PathBuf::from("E:/p")));
        assert_eq!(args.playing.as_deref(), Some("Key"));
        assert_eq!(args.appearance, Some(Appearance::Light));
        assert_eq!(args.capture, Some(PathBuf::from("out.png")));
        assert!(parse("--theme sepia").is_err());
        assert!(parse("--capture").is_err());
        assert!(parse("--what").is_err());
    }

    #[test]
    fn plays_only_from_a_copy_as_it_is() {
        assert!(parse("--play --profile E:/p").unwrap().play);
        assert!(parse("--play").is_err());
        assert!(parse("--play --profile E:/p --fresh-view").is_err());
        assert!(parse("--play --profile E:/p --playing Key").is_err());
        if let Some(roaming) = std::env::var_os("APPDATA") {
            let installed = PathBuf::from(roaming).join("Nemora").display().to_string();
            assert!(Args::parse(["--play", "--profile", &installed].map(String::from).into_iter()).is_err());
        }
    }

    #[test]
    fn reads_input_steps_in_order() {
        let args = parse("--input hover:402.5,212 --input tab:3").unwrap();
        assert_eq!(args.input, vec![capture::Input::Hover(402.5, 212.0), capture::Input::Tab(3)]);
        assert!(parse("--input hover:1").is_err());
        assert!(parse("--input tab:x").is_err());
        assert!(parse("--input press:1,2").is_err());
        assert_eq!(parse("--motion 90").unwrap().motion, Some(Duration::from_millis(90)));
        assert!(parse("--motion soon").is_err());
    }
}
