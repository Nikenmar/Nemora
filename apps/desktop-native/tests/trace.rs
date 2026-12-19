//! The state trace (docs/gpui/03-parity.md, section 8): the steps of the mouse and the keys that
//! `tools/redesign/shots.mjs --trace` walked in 3.0.5 over the same three songs lead here to the same
//! state after each of them. `tools/gpui-parity/trace.json` holds the steps and what 3.0.5 said.

mod stand;

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use gpui_kit::{Modifiers, MouseButton, MouseDownEvent, MouseUpEvent, TestAppContext, point, px};
use nemora_app::view_state::Repeat;
use nemora_desktop_native::navigation::Page;
use nemora_desktop_native::selection::Kind;
use nemora_desktop_native::theme::{Appearance, Tokens};
use serde_json::{Value, json};
use stand::{Place, Stand, seconds, title};

const TRACE: &str = include_str!("../../../tools/gpui-parity/trace.json");

/// Where the native build goes another way than 3.0.5 on purpose: the step, what is different, why.
const OTHERWISE: &[(usize, &str, &str)] = &[
    (43, "chosen", "Ctrl+A chooses every song wherever the focus is; 3.0.5 only once the page has it"),
    (47, "chosen", "3.0.5 counts the chosen rows it shows, and Home shows none; both keep them (step 48)"),
];

/// What the window says of itself, as `state` of `trace.mjs`, but for the notices.
fn state(stand: &mut Stand) -> Value {
    let bar = stand.bar();
    let page = stand.page();
    let (name, search) = match page {
        Page::Songs => ("Songs", String::new()),
        Page::Home => ("Home", String::new()),
        Page::Lyrics => ("Lyrics", String::new()),
        Page::Queue => ("CurrentQueue", String::new()),
        Page::Search { keyword } => ("Search", keyword),
        page => panic!("the trace does not go to {page:?}"),
    };
    let shape = if stand.has("go-to-main-player") { "mini" } else { "normal" };
    let parts = stand.shell.read_with(stand.cx, |shell, _| shell.parts().clone());
    let chosen = parts.selection.read_with(stand.cx, |selection, _| selection.ids(Kind::Songs).len());
    let is_dark = stand.cx.update(|_, cx| cx.global::<Tokens>().appearance == Appearance::Dark);
    json!({
        "page": name,
        "shape": shape,
        "song": title(&bar),
        "isLiked": bar.is_liked,
        "isPlaying": bar.is_playing,
        "seconds": seconds(&bar),
        "volume": bar.volume,
        "isMuted": bar.is_muted,
        "repeat": match bar.repeat {
            Repeat::Off => "false",
            Repeat::One => "repeat-1",
            Repeat::All => "repeat",
        },
        "isShuffling": bar.is_shuffling,
        "rate": bar.rate,
        "isDark": is_dark,
        "hasDialog": stand.has("prompt-menu"),
        "chosen": chosen,
        "search": search,
    })
}

/// What Windows calls the key of `/` under the layout the tests run under: a Russian one writes `.`
/// there, and `/` on the key of the backslash.
fn slash_key() -> String {
    use windows::Win32::UI::Input::KeyboardAndMouse::{MAPVK_VK_TO_CHAR, MAPVK_VSC_TO_VK, MapVirtualKeyW};
    // SAFETY: both only read the keyboard layout of this thread.
    let sign = unsafe { MapVirtualKeyW(MapVirtualKeyW(0x35, MAPVK_VSC_TO_VK), MAPVK_VK_TO_CHAR) };
    char::from_u32(sign & 0xffff).unwrap_or('/').to_string()
}

fn walk(stand: &mut Stand, step: &str) {
    let (name, value) = step.split_once(':').unwrap();
    let place = || {
        let (x, y) = value.split_once(',').unwrap();
        point(px(x.parse().unwrap()), px(y.parse().unwrap()))
    };
    match name {
        "key" => stand.key(&value.replace('/', &slash_key())),
        "type" => stand.cx.simulate_input(value),
        "click" => stand.cx.simulate_click(place(), Modifiers::none()),
        "double" => {
            let (position, button, modifiers) = (place(), MouseButton::Left, Modifiers::none());
            for click_count in [1, 2] {
                stand.cx.simulate_event(MouseDownEvent {
                    position,
                    button,
                    modifiers,
                    click_count,
                    first_mouse: false,
                });
                stand.cx.simulate_event(MouseUpEvent { position, button, modifiers, click_count });
            }
        }
        _ => panic!("no step {step}"),
    }
}

/// What differs, in the order of the trace's names. The place in a song that plays is not told: the
/// two builds were not asked at the same moment of it.
fn differences(here: &Value, there: &Value) -> Vec<(String, Value, Value)> {
    let is_playing = there["isPlaying"] == true;
    let told = here.as_object().unwrap().iter().filter(|(name, value)| match name.as_str() {
        "seconds" if is_playing || there["seconds"].is_null() => false,
        "seconds" => (value.as_f64().unwrap() - there["seconds"].as_f64().unwrap()).abs() > 1.0,
        "volume" | "rate" => (value.as_f64().unwrap() - there[*name].as_f64().unwrap()).abs() > 0.001,
        _ => **value != there[*name],
    });
    told.map(|(name, value)| (name.clone(), value.clone(), there[name].clone())).collect()
}

fn texts(of: &Value) -> Vec<String> {
    of["notices"].as_array().unwrap().iter().map(|text| text.as_str().unwrap().to_owned()).collect()
}

#[gpui_kit::test]
fn every_step_leads_where_it_did(cx: &mut TestAppContext) {
    let trace: Vec<Value> = serde_json::from_str(TRACE).unwrap();
    let place = Place::new();
    let over = Arc::new(AtomicBool::new(false));
    let mut stand = stand::open(&place, &over, cx);
    // The web stand is silent from its start.
    stand.click("mute");
    stand.wait("no sound", |bar| bar.is_muted);

    let mut found = Vec::new();
    let (mut said_there, mut said_here) = (texts(&trace[0]), stand.notices());
    for (number, there) in trace.iter().enumerate().skip(1) {
        let step = there["step"].as_str().unwrap();
        walk(&mut stand, step);
        // The player and the library answer from threads of their own.
        let until = Instant::now() + Duration::from_secs(3);
        let off = loop {
            let off = differences(&state(&mut stand), there);
            if off.is_empty() || Instant::now() > until {
                break off;
            }
            std::thread::sleep(Duration::from_millis(20));
        };
        // While 3.0.5 played, it took a step in about 1.3 s: the song goes on as long here.
        if there["isPlaying"] == true {
            std::thread::sleep(Duration::from_millis(1300));
        }
        for (name, here, there) in off {
            if !OTHERWISE.iter().any(|(at, what, _)| *at == number && *what == name) {
                found.push(format!("{number} {step}: {name} is {here}, was {there}"));
            }
        }
        // What was said at this step; how long a notice stays is the clock's matter.
        let (there, here) = (texts(there), stand.notices());
        let new = |all: &[String], before: &[String]| -> Vec<String> {
            all.iter().filter(|text| !before.contains(text)).cloned().collect()
        };
        let (new_there, new_here) = (new(&there, &said_there), new(&here, &said_here));
        if new_there != new_here && !OTHERWISE.iter().any(|(at, what, _)| *at == number && *what == "notices") {
            found.push(format!("{number} {step}: said {new_here:?}, was {new_there:?}"));
        }
        (said_there, said_here) = (there, here);
    }
    assert!(found.is_empty(), "{}", found.join("\n"));
    stand.stop();
    over.store(true, Ordering::Relaxed);
}

/// Leaves the three songs and their profile for `shots.mjs --trace`, and says where. The profile
/// speaks English, as the native stand: one with no language follows Windows in both builds.
#[test]
#[ignore = "only to shoot the trace of 3.0.5 again"]
fn the_songs_are_left_for_the_web_build() {
    let place = std::mem::ManuallyDrop::new(Place::new());
    let app = nemora_shell::app::App::open(&place.profile()).unwrap();
    app.write(|db| nemora_app::user_data::set(db, "language", &json!("en"))).unwrap();
    println!("{}", place.profile().display());
}
