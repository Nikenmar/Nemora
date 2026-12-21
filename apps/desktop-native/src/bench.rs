//! The native half of the benchmark (`tools/bench`). Started with `--bench=<folder>`, the app keeps
//! its profile in that folder, asks nothing of the internet, and runs the scenario the harness wrote
//! there: the steps `tools/bench/app/bench.ts` takes inside the web build's view, through this
//! window's own navigation, search field, player and library. Every step leaves a mark with the wall
//! clock's time in the folder's `marks.jsonl`, with the same names and data as the web build's, so
//! the harness reads both alike. Nothing here acts without the flag.
//!
//! A page counts as drawn as the web scenario counts it: the frame after the one that drew its
//! first item (a song row, a card) or, for Home and Search, the page itself.

use std::cell::Cell;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use gpui_kit::*;
use nemora_shell::Host;
use nemora_shell::native::Native;
use serde_json::{Value, json};

use crate::navigation::Page;
use crate::player::{Press, Source};
use crate::shell::Shell;

/// The profile of a bench run, inside its folder.
pub fn profile() -> Option<PathBuf> {
    nemora_shell::bench::profile()
}

fn mark(name: &str, data: Option<Value>) {
    nemora_shell::bench::mark(name, None, data);
}

/// How often the window has drawn a page itself, and a page's items, since the run began.
#[derive(Default)]
struct Drawn {
    pages: Cell<u64>,
    items: Cell<u64>,
}

impl Global for Drawn {}

/// Home or Search drew itself. Counts in a bench run only.
pub fn page_drawn(cx: &App) {
    if let Some(drawn) = cx.try_global::<Drawn>() {
        drawn.pages.set(drawn.pages.get() + 1);
    }
}

/// A list drew some of its items: song rows, cards. Counts in a bench run only.
pub fn items_drawn(cx: &App) {
    if let Some(drawn) = cx.try_global::<Drawn>() {
        drawn.items.set(drawn.items.get() + 1);
    }
}

#[derive(Clone, Copy)]
enum Counter {
    Pages,
    Items,
}

fn count(counter: Counter, cx: &App) -> u64 {
    cx.try_global::<Drawn>().map_or(0, |drawn| match counter {
        Counter::Pages => drawn.pages.get(),
        Counter::Items => drawn.items.get(),
    })
}

/// Runs the scenario of the run's folder in `window`, once the shell is there.
pub fn start(shell: Entity<Shell>, window: &mut Window, cx: &mut App) {
    let Some(config) = nemora_shell::bench::bench_config() else { return };
    cx.set_global(Drawn::default());
    let steps = config["steps"].as_array().cloned().unwrap_or_default();
    let library = config["structures"][0]["path"].as_str().map(str::to_owned);
    window.spawn(cx, async move |cx| run(shell, steps, library, cx).await).detach();
}

enum Flow {
    Next,
    Quit,
}

async fn run(shell: Entity<Shell>, steps: Vec<Value>, library: Option<String>, cx: &mut AsyncWindowContext) {
    mark("runner-start", None);
    for (index, step) in steps.iter().enumerate() {
        match take(&shell, step, library.as_deref(), cx).await {
            Ok(Flow::Next) => {}
            Ok(Flow::Quit) => {
                mark("done", None);
                quit(cx);
                return;
            }
            Err(message) => {
                let what = step["do"].as_str().unwrap_or_default();
                mark("error", Some(json!({ "step": index, "do": what, "message": message })));
                quit(cx);
                return;
            }
        }
    }
    mark("done", None);
}

fn quit(cx: &mut AsyncWindowContext) {
    let _ = cx.update(|_, cx| cx.quit());
}

const GONE: &str = "the window is gone";

/// The next frame of the window, when it begins: the one before it is on the screen.
async fn frame(cx: &mut AsyncWindowContext) -> Result<Instant, String> {
    let (tell, told) = async_channel::bounded(1);
    cx.update(|window, _| {
        window.on_next_frame(move |_, _| {
            let _ = tell.try_send(Instant::now());
        });
    })
    .map_err(|_| GONE.to_owned())?;
    told.recv().await.map_err(|_| GONE.to_owned())
}

async fn sleep(ms: u64, cx: &mut AsyncWindowContext) {
    cx.background_executor().timer(Duration::from_millis(ms)).await;
}

/// Waits, frame by frame, until `counter` has gone past `before` while `is_there` holds, and returns
/// at the start of the frame after the one that drew it.
async fn until_drawn(
    counter: Counter,
    before: u64,
    is_there: impl Fn(&Shell, &App) -> bool,
    shell: &Entity<Shell>,
    timeout: Duration,
    what: &str,
    cx: &mut AsyncWindowContext,
) -> Result<Instant, String> {
    let deadline = Instant::now() + timeout;
    loop {
        // The window draws after this frame's callbacks; what it drew is read once it has.
        frame(cx).await?;
        let done = cx
            .update(|_, cx| count(counter, cx) > before && is_there(shell.read(cx), cx))
            .map_err(|_| GONE.to_owned())?;
        if done {
            return frame(cx).await;
        }
        if Instant::now() > deadline {
            return Err(format!("timed out waiting for {what}"));
        }
    }
}

fn host(shell: &Entity<Shell>, cx: &mut AsyncWindowContext) -> Result<Native, String> {
    cx.update(|_, cx| shell.read(cx).deck().read(cx).live().map(|live| live.host().clone()))
        .map_err(|_| GONE.to_owned())?
        .ok_or_else(|| "this run plays nothing: no profile".to_owned())
}

/// The songs of the library, as the web scenario counts them.
async fn songs(host: &Native, cx: &mut AsyncWindowContext) -> Result<i64, String> {
    let host = host.clone();
    cx.background_executor()
        .spawn(async move { nemora_core::library::counts(&host.app().read()).map(|counts| counts.songs) })
        .await
        .map_err(|error| error.to_string())
}

/// The song whose file is at `path`, and how long it plays, in seconds.
async fn song_at(host: &Native, path: &str, cx: &mut AsyncWindowContext) -> Result<(String, f64), String> {
    let (host, path) = (host.clone(), path.to_owned());
    cx.background_executor()
        .spawn(async move {
            let db = host.app().read();
            let wanted = normalize(&path);
            let files = nemora_core::library::files(&db).map_err(|error| error.to_string())?;
            let file = files
                .into_iter()
                .find(|file| normalize(&file.path) == wanted)
                .ok_or_else(|| format!("the library has no song at {path}"))?;
            let rows = nemora_core::library::rows_by_id(&db, &[file.variant_id]).map_err(|error| error.to_string())?;
            let seconds = rows.first().map_or(0.0, |row| row.duration_ms as f64 / 1000.0);
            Ok((file.song_id, seconds))
        })
        .await
}

/// The wall clock in milliseconds, as the marks are stamped.
fn wall_ms() -> i64 {
    let since = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH);
    since.map_or(0, |since| since.as_millis() as i64)
}

fn normalize(path: &str) -> String {
    path.replace('/', "\\").to_lowercase()
}

/// The song that plays now, by its song's id (a row of a version or a file adds to it after a colon).
fn playing(shell: &Entity<Shell>, cx: &mut AsyncWindowContext) -> Result<Option<String>, String> {
    cx.update(|_, cx| {
        let bar = shell.read(cx).deck().read(cx).bar();
        bar.song.as_ref().map(|song| song.id.split(':').next().unwrap_or_default().to_owned())
    })
    .map_err(|_| GONE.to_owned())
}

/// A page of the web scenario by the view's name for it.
fn page_named(name: &str) -> Result<Page, String> {
    match name {
        "Search" => Ok(Page::Search { keyword: String::new() }),
        _ => Page::from_view(name, None).ok_or_else(|| format!("no page {name}")),
    }
}

async fn take(
    shell: &Entity<Shell>,
    step: &Value,
    library: Option<&str>,
    cx: &mut AsyncWindowContext,
) -> Result<Flow, String> {
    let text = |key: &str| step[key].as_str().map(str::to_owned).ok_or_else(|| format!("the step has no {key}"));
    let number = |key: &str| step[key].as_f64().ok_or_else(|| format!("the step has no {key}"));
    match step["do"].as_str().unwrap_or_default() {
        "home" => {
            home(shell, cx).await?;
            mark("home", None);
        }
        "ready" => {
            home(shell, cx).await?;
            let host = host(shell, cx)?;
            let deadline = Instant::now() + Duration::from_secs(60);
            while songs(&host, cx).await? == 0 {
                if Instant::now() > deadline {
                    return Err("the library never loaded".to_owned());
                }
                sleep(50, cx).await;
            }
            frame(cx).await?;
            mark("ready", None);
        }
        "addFolder" => add_folder(shell, library, number("expect")? as i64, cx).await?,
        "page" => {
            let name = text("page")?;
            let ms = open(shell, page_named(&name)?, cx).await?;
            let label = step["label"].as_str().map_or_else(|| name.clone(), str::to_owned);
            mark("page", Some(json!({ "page": name, "label": label, "ms": ms })));
        }
        "goto" => {
            let name = text("page")?;
            let page = page_named(&name)?;
            cx.update(|_, cx| shell.read(cx).navigation().clone().update(cx, |pages, cx| pages.open(page, cx)))
                .map_err(|_| GONE.to_owned())?;
            sleep(1_000, cx).await;
            frame(cx).await?;
            mark("goto", Some(json!({ "page": name })));
        }
        "typeSearch" => {
            let query = text("query")?;
            let ms = type_search(shell, &query, cx).await?;
            mark("search", Some(json!({ "query": query, "ms": ms })));
        }
        "scroll" => {
            mark("scroll-start", None);
            let stats = scroll(number("ms")?, cx).await?;
            mark("scroll", Some(stats));
        }
        "play" => {
            let host = host(shell, cx)?;
            let (song, _) = song_at(&host, &text("path")?, cx).await?;
            mark("play-requested", Some(json!({ "songId": song })));
            cx.update(|_, cx| shell.read(cx).deck().read(cx).press(Press::Play(song))).map_err(|_| GONE.to_owned())?;
        }
        "window" => {
            let state = text("state")?;
            cx.update(|window, _| match state.as_str() {
                "minimized" => window.minimize_window(),
                "hidden" => crate::system::window::hide(window),
                _ => crate::system::window::bring_forward(window),
            })
            .map_err(|_| GONE.to_owned())?;
            mark("window", Some(json!({ "state": state })));
        }
        "transition" => transition(shell, &text("from")?, &text("to")?, number("tailSec")?, cx).await?,
        "wait" => sleep(number("ms")? as u64, cx).await,
        "waitSignal" => {
            let name = text("name")?;
            let deadline = Instant::now() + Duration::from_millis(number("timeoutMs")? as u64);
            while !nemora_shell::bench::bench_signal(name.clone()) {
                if Instant::now() > deadline {
                    return Err(format!("no {name} signal"));
                }
                sleep(250, cx).await;
            }
        }
        "quit" => return Ok(Flow::Quit),
        other => return Err(format!("no step {other}")),
    }
    Ok(Flow::Next)
}

/// Home is on the screen.
async fn home(shell: &Entity<Shell>, cx: &mut AsyncWindowContext) -> Result<(), String> {
    let is_home = |shell: &Shell, cx: &App| *shell.navigation().read(cx).page() == Page::Home;
    until_drawn(Counter::Pages, 0, is_home, shell, Duration::from_secs(60), "the home page", cx).await?;
    Ok(())
}

/// Opens a page and times it until its first item is drawn, in milliseconds.
async fn open(shell: &Entity<Shell>, page: Page, cx: &mut AsyncWindowContext) -> Result<f64, String> {
    let counter = if matches!(page, Page::Home | Page::Search { .. }) { Counter::Pages } else { Counter::Items };
    let (before, started) = cx
        .update(|_, cx| {
            let before = count(counter, cx);
            let started = Instant::now();
            shell.read(cx).navigation().clone().update(cx, |pages, cx| pages.open(page.clone(), cx));
            (before, started)
        })
        .map_err(|_| GONE.to_owned())?;
    let what = format!("the {page:?} page");
    let is_there = move |shell: &Shell, cx: &App| *shell.navigation().read(cx).page() == page;
    let at = until_drawn(counter, before, is_there, shell, Duration::from_secs(30), &what, cx).await?;
    Ok(at.duration_since(started).as_secs_f64() * 1000.0)
}

/// Types into the title bar's search field, as the web scenario does into its box, and times it
/// until results are drawn.
async fn type_search(shell: &Entity<Shell>, query: &str, cx: &mut AsyncWindowContext) -> Result<f64, String> {
    // An empty field first, so the results before it are gone before these are timed.
    cx.update(|window, cx| Shell::search_for(shell, "", window, cx)).map_err(|_| GONE.to_owned())?;
    sleep(600, cx).await;
    let (before, started) = cx
        .update(|window, cx| {
            let before = count(Counter::Items, cx);
            let started = Instant::now();
            Shell::search_for(shell, query, window, cx);
            (before, started)
        })
        .map_err(|_| GONE.to_owned())?;
    let wanted = Page::Search { keyword: query.to_owned() };
    let is_there = move |shell: &Shell, cx: &App| *shell.navigation().read(cx).page() == wanted;
    let what = format!("results for {query}");
    let at = until_drawn(Counter::Items, before, is_there, shell, Duration::from_secs(15), &what, cx).await?;
    Ok(at.duration_since(started).as_secs_f64() * 1000.0)
}

/// Links the run's library as a music folder and waits until `expect` songs are there, recording
/// every frame meanwhile.
async fn add_folder(
    shell: &Entity<Shell>,
    library: Option<&str>,
    expect: i64,
    cx: &mut AsyncWindowContext,
) -> Result<(), String> {
    let library = library.ok_or("the scenario names no library")?.to_owned();
    let host = host(shell, cx)?;
    let frames = Frames::start(cx)?;
    mark("scan-start", None);
    let answered = cx
        .update(|_, cx| shell.read(cx).deck().read(cx).live().map(|live| live.add_folders(vec![library])))
        .map_err(|_| GONE.to_owned())?
        .ok_or("this run plays nothing: no profile")?;
    let deadline = Instant::now() + Duration::from_secs(30 * 60);
    let mut has_returned = false;
    let count = loop {
        if !has_returned && let Ok(answer) = answered.try_recv() {
            answer?;
            has_returned = true;
            mark("scan-returned", None);
        }
        let count = songs(&host, cx).await?;
        if count >= expect {
            break count;
        }
        if Instant::now() > deadline {
            return Err(format!("only {count} of {expect} songs appeared"));
        }
        sleep(100, cx).await;
    };
    let frames = frames.stop(cx)?;
    mark("scan-listed", Some(json!({ "count": count, "frames": frames })));
    Ok(())
}

/// Every frame from now until `stop`: the gaps are what was not drawn in time.
struct Frames {
    gaps: std::rc::Rc<std::cell::RefCell<Vec<f64>>>,
    is_on: std::rc::Rc<Cell<bool>>,
    started: Instant,
}

impl Frames {
    fn start(cx: &mut AsyncWindowContext) -> Result<Self, String> {
        let frames =
            Self { gaps: Default::default(), is_on: std::rc::Rc::new(Cell::new(true)), started: Instant::now() };
        let (gaps, is_on) = (frames.gaps.clone(), frames.is_on.clone());
        cx.update(|window, _| {
            window.on_next_frame(move |window, _| follow(Instant::now(), gaps, is_on, window));
        })
        .map_err(|_| GONE.to_owned())?;
        Ok(frames)
    }

    fn stop(self, _: &mut AsyncWindowContext) -> Result<Value, String> {
        self.is_on.set(false);
        let ms = self.started.elapsed().as_secs_f64() * 1000.0;
        Ok(frame_stats(&self.gaps.borrow(), ms))
    }
}

fn follow(
    last: Instant,
    gaps: std::rc::Rc<std::cell::RefCell<Vec<f64>>>,
    is_on: std::rc::Rc<Cell<bool>>,
    window: &mut Window,
) {
    if !is_on.get() {
        return;
    }
    window.on_next_frame(move |window, _| {
        let now = Instant::now();
        gaps.borrow_mut().push(now.duration_since(last).as_secs_f64() * 1000.0);
        follow(now, gaps, is_on, window);
    });
}

/// Scrolls the song list at 40 px a frame for `ms`, recording the gap between frames.
async fn scroll(ms: f64, cx: &mut AsyncWindowContext) -> Result<Value, String> {
    let wheel = |by: f32, cx: &mut AsyncWindowContext| {
        cx.update(|window, cx| {
            let size = window.viewport_size();
            let position = point(size.width * 0.6, size.height * 0.55);
            let moved = MouseMoveEvent { position, pressed_button: None, modifiers: Modifiers::default() };
            window.dispatch_event(PlatformInput::MouseMove(moved), cx);
            let delta = ScrollDelta::Pixels(point(px(0.0), px(by)));
            window.dispatch_event(PlatformInput::Scroll(ScrollEvent { position, delta, ..ScrollEvent::default() }), cx);
        })
        .map_err(|_| GONE.to_owned())
    };
    // From the top, as the web scenario's `scrollTop = 0`.
    wheel(1_000_000.0, cx)?;
    frame(cx).await?;
    let mut last = frame(cx).await?;
    let (started, mut gaps) = (last, Vec::new());
    while last.duration_since(started).as_secs_f64() * 1000.0 < ms {
        wheel(-40.0, cx)?;
        let now = frame(cx).await?;
        gaps.push(now.duration_since(last).as_secs_f64() * 1000.0);
        last = now;
    }
    Ok(frame_stats(&gaps, ms))
}

/// Queues `from` and `to`, plays, and jumps to `tail` seconds before the end of `from`.
async fn transition(
    shell: &Entity<Shell>,
    from: &str,
    to: &str,
    tail: f64,
    cx: &mut AsyncWindowContext,
) -> Result<(), String> {
    let host = host(shell, cx)?;
    let (first, length) = song_at(&host, from, cx).await?;
    let (second, _) = song_at(&host, to, cx).await?;
    let list = vec![first.clone(), second.clone()];
    cx.update(|_, cx| {
        let press = Press::List { list, is_shuffled: false, from: Source::SONGS };
        shell.read(cx).deck().read(cx).press(press);
    })
    .map_err(|_| GONE.to_owned())?;
    mark("transition-start", None);
    // Let the first song load and play before jumping to its end.
    sleep(3_000, cx).await;
    let was = playing(shell, cx)?;
    cx.update(|_, cx| shell.read(cx).deck().clone().update(cx, |deck, cx| deck.seek((length - tail).max(0.0), cx)))
        .map_err(|_| GONE.to_owned())?;
    let ends_at = wall_ms() + (tail * 1000.0) as i64;
    mark("seek-to-end", Some(json!({ "endsAt": ends_at, "playing": was })));
    sleep((tail * 1000.0) as u64 + 2_500, cx).await;
    let now = playing(shell, cx)?;
    let check = json!({ "firstWasPlaying": was.as_deref() == Some(&first), "secondIsPlaying": now.as_deref() == Some(&second) });
    mark("transition-check", Some(check));
    Ok(())
}

/// Frame gaps reduced to what a person notices, as `frameStats` in the web scenario.
fn frame_stats(gaps: &[f64], ms: f64) -> Value {
    let mut sorted = gaps.to_vec();
    sorted.sort_by(f64::total_cmp);
    let percentile =
        |p: f64| sorted.get(((sorted.len().saturating_sub(1)) as f64 * p).floor() as usize).copied().unwrap_or(0.0);
    json!({
        "frames": gaps.len(),
        "fps": gaps.len() as f64 / (ms / 1000.0),
        "p50Ms": percentile(0.5),
        "p95Ms": percentile(0.95),
        "maxMs": sorted.last().copied().unwrap_or(0.0),
        // Two refreshes or more at 60 Hz: a frame the eye sees as missing.
        "longFrames": gaps.iter().filter(|gap| **gap > 33.4).count(),
        // Long enough to read as the interface hanging.
        "frozenMs": gaps.iter().filter(|gap| **gap > 100.0).sum::<f64>(),
    })
}

#[cfg(test)]
mod tests {
    // Not the parent's glob: it carries GPUI's `test` attribute, which would replace the plain one.
    use super::{frame_stats, page_named};
    use crate::navigation::Page;

    #[test]
    fn frame_gaps_are_reduced_as_the_web_scenario_reduces_them() {
        let stats = frame_stats(&[16.0, 17.0, 40.0, 120.0], 1000.0);
        assert_eq!(stats["frames"], 4);
        assert_eq!(stats["p50Ms"], 17.0);
        assert_eq!(stats["maxMs"], 120.0);
        assert_eq!(stats["longFrames"], 2);
        assert_eq!(stats["frozenMs"], 120.0);
        assert_eq!(frame_stats(&[], 1000.0)["maxMs"], 0.0);
    }

    #[test]
    fn the_web_scenarios_pages_have_their_native_pages() {
        assert_eq!(page_named("Songs").unwrap(), Page::Songs);
        assert_eq!(page_named("Search").unwrap(), Page::Search { keyword: String::new() });
        assert!(page_named("Nowhere").is_err());
    }
}
