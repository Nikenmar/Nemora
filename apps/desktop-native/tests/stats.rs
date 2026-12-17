//! The statistics page over a real library: its figures, a year told slide by slide, and the file
//! that carries them to another install.

mod stand;

use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use gpui_kit::TestAppContext;
use nemora_core::stats::{Range, SongEntry, dashboard};
use nemora_desktop_native::navigation::Page;
use nemora_shell::app::App;
use serde_json::Value;
use stand::*;

/// The songs heard most in this profile.
fn heard(place: &Place) -> Vec<SongEntry> {
    let app = App::open(&place.profile()).unwrap();
    dashboard(&app.read(), Range::AllTime, "2026-12-17").unwrap().top_songs
}

fn parts(stand: &mut Stand) -> nemora_desktop_native::parts::Parts {
    stand.shell.read_with(stand.cx, |shell, _| shell.parts().clone())
}

#[gpui_kit::test]
fn a_year_is_told_slide_by_slide(cx: &mut TestAppContext) {
    let (place, over) = (Place::new(), Arc::new(AtomicBool::new(false)));
    let mut stand = open(&place, &over, cx);
    stand.open(Page::Stats);
    stand.wait_for("stats-calendar");
    // The songs of the stand were heard in the first days of 1970.
    stand.click("stats-range");
    stand.click("menu: 1970");
    stand.wait_until("the year is chosen", |stand| !stand.has("menu: 1970"));
    stand.click("stats-recap");
    stand.wait_for("recap: 1");
    assert!(!stand.has("recap-back"), "there is nothing before the first slide");
    // A click anywhere goes on, and so do the arrow keys.
    stand.click("recap: 1");
    assert!(stand.has("recap: 2") && stand.has("recap-back"));
    stand.click("recap-back");
    assert!(stand.has("recap: 1"));
    stand.key("right");
    assert!(stand.has("recap: 2"));
    stand.key("left");
    stand.key("left");
    assert!(stand.has("recap: 1"));
    for _ in 0..20 {
        stand.key("right");
    }
    assert!(!stand.has("recap-next"), "there is nothing after the last slide");
    stand.key("escape");
    assert!(!stand.has("recap") && stand.has("stats-calendar"));
    // The button opens it again, and its own closes it without going on.
    stand.click("stats-recap");
    stand.wait_for("recap: 1");
    stand.click("recap-close");
    assert!(!stand.has("recap"));
    over.store(true, std::sync::atomic::Ordering::Relaxed);
}

#[gpui_kit::test]
fn the_statistics_go_to_another_install_in_a_file(cx: &mut TestAppContext) {
    let (from, to, over) = (Place::new(), Place::new(), Arc::new(AtomicBool::new(false)));
    let file = from.0.join("statistics");
    {
        let mut stand = open(&from, &over, cx);
        parts(&mut stand).deck.read_with(stand.cx, |deck, _| {
            let part = nemora_app::json::Json::Number(0.25);
            deck.live().unwrap().set("preferences", "tierShuffleIntensity", part);
        });
        stand.wait_until("the setting is kept", |stand| {
            stand.bar().settings.number("tierShuffleIntensity") == Some(0.25)
        });
        stand.open(Page::Stats);
        stand.click("stats-export");
        let chosen = file.clone();
        stand.cx.simulate_new_path_selection(move |_| Some(chosen));
        stand.wait_until("it is said", |stand| stand.notices().iter().any(|said| said.contains("xport")));
        stand.stop();
    }
    let file = file.with_extension("json");
    let written: Value = serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
    assert_eq!(written["preferences"]["tierShuffleIntensity"], 0.25);
    assert_eq!(heard(&to).first().map(|song| song.plays), Some(2));

    let mut stand = open(&to, &over, cx);
    stand.open(Page::Stats);
    stand.click("stats-import");
    stand.cx.simulate_path_prompt_response(move |_| Some(vec![file]));
    stand.wait_for("import-stats-close");
    stand.wait_until("Smart Shuffle goes on as it did there", |stand| {
        stand.bar().settings.number("tierShuffleIntensity") == Some(0.25)
    });
    assert_eq!(stand.notices().len(), 2);
    stand.click("import-stats-close");
    stand.wait_until("the dialog is closed", |stand| !stand.has("import-stats-close"));
    stand.stop();
    assert_eq!(heard(&to).first().map(|song| (song.title.as_str(), song.plays)), Some(("b", 4)));
    over.store(true, std::sync::atomic::Ordering::Relaxed);
}

#[gpui_kit::test]
fn a_file_of_something_else_is_refused(cx: &mut TestAppContext) {
    let (place, over) = (Place::new(), Arc::new(AtomicBool::new(false)));
    let file = place.0.join("other.json");
    std::fs::write(&file, "[1, 2]").unwrap();
    let mut stand = open(&place, &over, cx);
    stand.open(Page::Stats);
    stand.click("stats-import");
    stand.cx.simulate_path_prompt_response(move |_| Some(vec![file]));
    stand.wait_for("import-stats-close");
    assert!(stand.notices().is_empty());
    over.store(true, std::sync::atomic::Ordering::Relaxed);
}
