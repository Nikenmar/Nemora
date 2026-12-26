//! `nemora-native [<file>...] [--autostart] [--theme light|dark] [--profile <dir>] [--play] [--webview <dir>] [--fresh-view] [--set <path>=<JSON>]... [--less-of <artist>]... [--playing <song title>] [--open <page>] [--prompt <name>] [--duel <title> <title>] [--guessr <title>] [--conflicts] [--update <stage>] [--now <ms>] [--input <step>]... [--size <W>x<H>] [--capture <file.png>]`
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
//! guess. `--conflicts` opens the conflicts of the artists' names. `--now` stops the clock at this moment (Unix time in milliseconds), as `NEMORA_BENCH_NOW` does for the stand.
//!
//! `--play` opens the profile for writing and plays from it: the last song comes back where it was,
//! the player bar works, and what is heard is recorded there. It is refused for the profile of the
//! installed Nemora, which a build under development must not write to: pass a copy. `--webview`
//! names a copy of the web build's WebView2 `Local Storage\leveldb` to carry the view's state from
//! when the profile has none, as the installed Nemora carries its own at its first start.
//!
//! Without `--profile` and `--capture` this is Nemora as installed: it plays from the profile the web
//! build keeps (`%APPDATA%\Nemora`, `Nemora-dev` for a debug build, `NEMORA_PROFILE_DIR` if set),
//! one instance at a time with the web build's own names. A file among the arguments is played
//! ("Open with Nemora"); a later start hands its arguments to the one that runs. `--autostart` says
//! Windows started it.
//!
//! `--bench=<folder>` is a run of the benchmark (`tools/bench`, `bench.rs`): the profile is the
//! folder's `profile`, nothing is asked of the internet, and the window takes the steps the harness
//! wrote in the folder's `scenario.json`, leaving its marks there.
//!
//! With `--capture` (feature `parity`) the first finished frame is written to
//! the file and the app quits: the stand's way to photograph a surface
//! (tools/gpui-parity/README.md), at 1600 × 900 unless `--size` says
//! otherwise. `--input` (repeatable: `hover:X,Y`, `click:X,Y`, `menu:X,Y`, `drag:X,Y,X,Y`, `tab:N`, `key:NAME`,
//! `type:TEXT`, `wheel:N`, `player:ANSWER`, `shape:NAME`, `wait:MS`) is sent once the window has settled, as the stand's
//! web driver sends its own over CDP.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::path::PathBuf;
use std::time::Duration;

use gpui_kit::{AppContext, Bounds, TaskExt, TitlebarOptions, WindowBounds, WindowOptions, px, size};
use nemora_desktop_native::artist_pictures;
use nemora_desktop_native::bench;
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
use nemora_desktop_native::system::{self, arguments};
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
    /// `--conflicts`: the conflicts of the artists' names.
    conflicts: bool,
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
    /// What is not an option: files to open, a sign-in coming back.
    files: Vec<String>,
    /// `--autostart`: Windows started Nemora with itself.
    autostart: bool,
    /// `--webview <dir>`: WebView2's `localStorage` database to carry the view's state from.
    webview: Option<PathBuf>,
    /// `--bench=<dir>`: a run of the benchmark, kept in that folder.
    bench: bool,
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
                "--webview" => args.webview = Some(PathBuf::from(raw.next().ok_or("--webview takes a folder")?)),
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
                "--conflicts" => args.conflicts = true,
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
                "--autostart" => args.autostart = true,
                bench if bench.starts_with("--bench=") => args.bench = true,
                file if !file.starts_with("--") => args.files.push(file.to_owned()),
                other => return Err(format!("unknown argument {other}")),
            }
        }
        if args.bench {
            if args.profile.is_some() || args.capture.is_some() {
                return Err("--bench keeps its profile in its own folder".to_owned());
            }
            args.profile = nemora_desktop_native::bench::profile();
            args.play = true;
        }
        if args.webview.is_some() && !args.play {
            return Err("--webview carries the state into the profile --play writes".to_owned());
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

/// The profile the web build keeps: `%APPDATA%\Nemora`, `Nemora-dev` for a debug build, or
/// `NEMORA_PROFILE_DIR`.
fn installed_profile() -> Result<PathBuf, String> {
    let roaming = std::env::var_os("APPDATA").ok_or("no APPDATA folder to keep the profile in")?;
    let named = std::env::var_os(nemora_shell::profile::PROFILE_DIR_ENV).map(PathBuf::from);
    Ok(nemora_shell::profile::profile_dir(std::path::Path::new(&roaming), named, cfg!(debug_assertions)))
}

/// Becomes the Nemora that runs, or hands this start's arguments to it: `None` then, and this one
/// is done. The installed Nemora goes by its own name; any other run goes by its profile's, so it
/// never hands a file to the user's own Nemora.
#[cfg(windows)]
fn one_instance(
    as_installed: bool,
    profile: Option<&std::path::Path>,
    folder: &std::path::Path,
) -> Option<(system::instance::Instance, std::sync::mpsc::Receiver<system::instance::Arguments>)> {
    use system::instance::{Claim, INSTALLED, claim, name_for};
    let name = if as_installed { INSTALLED.to_owned() } else { name_for(profile) };
    let args = std::env::args().collect::<Vec<_>>();
    match claim(&name, folder, &args) {
        Claim::First(instance, arguments) => Some((instance, arguments)),
        Claim::Handed => None,
    }
}

fn main() {
    let mut args = match Args::parse(std::env::args().skip(1)) {
        Ok(args) => args,
        Err(message) => {
            eprintln!("{message}");
            std::process::exit(2);
        }
    };
    if let Some(now) = args.now {
        nemora_core::time::freeze_now(now);
    }
    // Before any thread exists: the run's folder and its first mark.
    if args.bench {
        nemora_shell::bench::prepare();
        // The shared start names WebView2's folder for the web build; this build has no web view,
        // and the harness takes a folder named and never made for one that went elsewhere.
        // SAFETY: no other thread exists yet.
        unsafe { std::env::remove_var("WEBVIEW2_USER_DATA_FOLDER") };
        if let Some(profile) = &args.profile {
            let _ = std::fs::create_dir_all(profile);
        }
    }
    // No profile named and nothing photographed: Nemora as installed.
    let installed = args.profile.is_none() && args.capture.is_none();
    if installed {
        match installed_profile() {
            Ok(profile) => args.profile = Some(profile),
            Err(message) => {
                eprintln!("{message}");
                std::process::exit(1);
            }
        }
        args.play = true;
    }
    // Only a release build on the profile it keeps stands for the installed Nemora: it goes by its
    // name and is what Windows starts with itself. A debug build or a profile named elsewhere never
    // touches either.
    let as_installed =
        installed && !cfg!(debug_assertions) && std::env::var_os(nemora_shell::profile::PROFILE_DIR_ENV).is_none();
    let folder = std::env::current_dir().unwrap_or_default();
    #[cfg(windows)]
    let later_starts = match args.play.then(|| one_instance(as_installed, args.profile.as_deref(), &folder)) {
        Some(None) => return,
        Some(Some(claimed)) => Some(claimed),
        None => None,
    };
    nemora_core::workers::keep_few();
    // Into the web build's journal only as installed; any other run tells the console its warnings.
    system::journal::start(as_installed);
    // A restore the settings staged takes the profile's place, and a new profile gets its database,
    // before anything reads it (`startup::open` in the web build).
    if let Some(profile) = args.profile.as_deref().filter(|_| args.play) {
        let opened = nemora_shell::appdata::apply_staged(profile).map_err(|error| error.to_string()).and_then(|()| {
            if profile.join("nemora.db").exists() {
                return Ok(());
            }
            nemora_shell::app::App::open(profile).map(drop).map_err(|error| error.to_string())
        });
        if let Err(error) = opened {
            eprintln!("the profile {}: {error}", profile.display());
            std::process::exit(1);
        }
    }
    // What the last run left for this one to do before the profile is opened.
    if let Some(profile) = args.profile.as_deref().filter(|_| args.play)
        && let Err(error) = nemora_shell::appdata::apply_staged(profile)
    {
        eprintln!("what was left for this start: {error}");
        std::process::exit(1);
    }
    // The view's state still only in WebView2, for someone who skipped the releases that saved it in
    // the core too: carried over once, before anything reads it.
    let webview = args.webview.clone().or_else(|| as_installed.then(system::webview::folder).flatten());
    if let (Some(profile), Some(leveldb)) = (args.profile.as_deref().filter(|_| args.play), webview) {
        match system::webview::carry_over(profile, &leveldb) {
            Ok(Some(count)) => {
                log::info!("carried {count} of the web view's saved texts over from {}", leveldb.display())
            }
            Ok(None) => {}
            Err(error) => log::warn!("the web view's state in {} was not carried over: {error}", leveldb.display()),
        }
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
    let (duel, guessr, conflicts) = (args.duel, args.guessr, args.conflicts);
    let is_bench = args.bench;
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
        Some(profile) if args.play => {
            let opening = arguments::file_to_open(&folder, &args.files).map(|path| path.display().to_string());
            match Live::open_with(profile, nemora_shell::music::device(), opening, as_installed) {
                // A benchmark run asks nothing of the internet: an answer one side gets and the
                // other does not would be in every figure.
                Ok(live) => {
                    let live = if args.bench { live.offline() } else { live };
                    // The library follows its folders, as the web build's start does.
                    nemora_shell::startup::start_library(live.host().clone());
                    live.rescan();
                    // The artists' pictures, for a window someone uses: not one the stand photographs.
                    let is_used = capture.is_none() && !args.bench;
                    if is_used {
                        artist_pictures::start(live.host().clone());
                    }
                    Some(if is_used { live.with_cloud() } else { live })
                }
                Err(message) => {
                    eprintln!("{message}");
                    std::process::exit(1);
                }
            }
        }
        _ => None,
    };
    // The arguments of later starts, from the window that takes them to the app's own thread.
    #[cfg(windows)]
    let (instance, later_starts) = match later_starts {
        Some((instance, arguments)) => {
            let (hand, starts) = async_channel::unbounded();
            std::thread::spawn(move || {
                while let Ok(start) = arguments.recv() {
                    if hand.send_blocking(start).is_err() {
                        break;
                    }
                }
            });
            (Some(instance), Some(starts))
        }
        None => (None, None),
    };
    // Started by Windows and asked to stay in the tray then: the window waits hidden.
    let starts_hidden = args.autostart
        && live.as_ref().is_some_and(|live| {
            live.is_preferred("autoLaunchApp") && live.is_preferred("openWindowAsHiddenOnSystemStart")
        });

    // Nemora is the one that runs for as long as the application does.
    #[cfg(windows)]
    let _instance = instance;
    // The tray, for a window that plays; `NEMORA_NO_TRAY` keeps a check run out of the user's
    // notification area.
    #[cfg(windows)]
    let (_tray, tray_asks) = if args.play && capture.is_none() {
        let (asks, asked) = async_channel::unbounded();
        match system::tray::start(asks, std::env::var_os("NEMORA_NO_TRAY").is_none()) {
            Ok(tray) => (Some(tray), Some(asked)),
            Err(error) => {
                log::warn!("the tray: {error}");
                (None, None)
            }
        }
    } else {
        (None, None)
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
        #[cfg(windows)]
        if as_installed {
            match system::autostart::Registration::of_this_program() {
                Ok(registration) => cx.set_global(system::autostart::Starts(registration)),
                Err(error) => log::warn!("the start with Windows: {error}"),
            }
        }

        let (display_id, bounds) = if capture.is_some() {
            // Larger than the screen when it was asked for: `Bounds::centered` would cut it.
            let middle = cx.primary_display().map(|display| display.visible_bounds().center()).unwrap_or_default();
            (None, Bounds::centered_at(middle, size(px(capture_size.0), px(capture_size.1))))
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
            } else if !starts_hidden {
                reveal::hold(window);
            }
            capture::arm(window, capture.clone(), input.clone(), motion, cx);
            let library = library.clone();
            let shell = cx.new(|cx| {
                let shell = Shell::new(library, live, window, cx).with_prompt(prompt, window, cx);
                let shell = shell.with_update(update, cx).serving(window, cx).with_duel(duel, window, cx);
                let shell = shell.with_guessr(guessr, window, cx).with_conflicts(conflicts, window, cx);
                let shell = match shape {
                    Some(shape) => shell.with_shape(shape, cx),
                    None => shell,
                };
                #[cfg(feature = "parity")]
                cx.set_global(capture::Stand {
                    deck: shell.deck().clone(),
                    shapes: shell.shapes().clone(),
                    cloud: shell.parts().cloud.clone(),
                });
                // As the web stand's `S.go`: the start page is not opened again, which would say so.
                if let Some(page) = open.filter(|page| shell.navigation().read(cx).page() != page) {
                    shell.navigation().update(cx, |navigation, cx| navigation.open(page, cx));
                }
                shell
            });
            if is_bench {
                bench::start(shell.clone(), window, cx);
            }
            // A new version is looked for by the installed Nemora only, as the web build skips it in
            // development and on the stand.
            #[cfg(windows)]
            if as_installed {
                system::update::offer(shell.read(cx).update_card().clone(), cx);
            }
            #[cfg(windows)]
            if let Some(asked) = tray_asks.clone() {
                system::window::hide_on_close(shell.read(cx).deck().clone(), cx);
                system::watch::follow(window, shell.read(cx).deck().clone(), cx);
                window
                    .spawn(cx, async move |cx| {
                        while let Ok(ask) = asked.recv().await {
                            let heard = cx.update(|window, cx| match ask {
                                system::tray::Ask::ShowOrHide => system::window::toggle(window),
                                // Where it stopped is kept as Nemora quits (`Deck`).
                                system::tray::Ask::Exit => cx.quit(),
                            });
                            if heard.is_err() {
                                break;
                            }
                        }
                    })
                    .detach();
            }
            #[cfg(windows)]
            if let Some(starts) = later_starts.clone() {
                let deck = shell.read(cx).deck().clone();
                window
                    .spawn(cx, async move |cx| {
                        while let Ok(start) = starts.recv().await {
                            let heard = cx.update(|window, cx| system::starts::later_start(&start, &deck, window, cx));
                            if heard.is_err() {
                                break;
                            }
                        }
                    })
                    .detach();
            }
            shell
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
    fn what_is_not_an_option_is_a_file_to_open() {
        let args = parse(r"C:\Music\song.flac --autostart nemora://auth?x").unwrap();
        assert_eq!(args.files, [r"C:\Music\song.flac", "nemora://auth?x"]);
        assert!(args.autostart);
        assert!(!parse("--theme dark").unwrap().autostart);
        assert!(parse("--autostrat").is_err());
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
