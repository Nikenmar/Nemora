//! The page of the lyrics over a real player: what is made of the lines, whose they are and the card
//! of one of them.

mod stand;

use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use gpui_kit::{Entity, TestAppContext};
use nemora_desktop_native::lyrics::{Found, Lyrics, Text};
use nemora_desktop_native::navigation::Page;
use stand::*;

fn lyrics(stand: &Stand) -> Entity<Lyrics> {
    stand.shell.read_with(stand.cx, |shell, _| shell.parts().lyrics.clone())
}

/// The lines as they are shown.
fn lines(stand: &mut Stand) -> Vec<String> {
    let lyrics = lyrics(stand);
    lyrics.read_with(stand.cx, |lyrics, _| match lyrics.found() {
        Found::Synced { lines, .. } | Found::Unsynced { lines, .. } => lines
            .iter()
            .map(|line| match &line.text {
                Text::Plain(text) => text.to_string(),
                Text::Words(words) => words.iter().map(|word| word.text.as_ref()).collect::<Vec<_>>().join(" "),
            })
            .collect(),
        _ => Vec::new(),
    })
}

#[gpui_kit::test]
fn the_lines_are_written_in_latin_letters_and_back(cx: &mut TestAppContext) {
    let place = Place::new();
    std::fs::write(place.0.join("music/a.lrc"), "[00:00.00]空のした\n[00:06.00]うみのそば").unwrap();
    let over = Arc::new(AtomicBool::new(false));
    let mut stand = open(&place, &over, cx);
    stand.wait_for("song-0");
    stand.double_click("song-0");
    stand.open(Page::Lyrics);
    stand.wait_for("lyrics-latin");
    assert_eq!(lines(&mut stand), ["空のした", "うみのそば"]);
    assert!(!stand.has("lyrics-reset"));

    stand.click("lyrics-latin");
    stand.wait_for("lyrics-reset");
    let latin = lines(&mut stand);
    assert!(latin.len() == 2 && latin.iter().all(|line| line.is_ascii()), "{latin:?}");
    assert!(latin[1].to_lowercase().contains("umi"), "{latin:?}");
    assert!(!stand.has("lyrics-latin"));
    stand.click("lyrics-reset");
    stand.wait_for("lyrics-latin");
    assert_eq!(lines(&mut stand), ["空のした", "うみのそば"]);
    stand.stop();
}

#[gpui_kit::test]
fn the_playing_line_is_followed_and_told_of(cx: &mut TestAppContext) {
    let place = Place::new();
    let over = Arc::new(AtomicBool::new(false));
    let mut stand = open(&place, &over, cx);
    stand.wait_for("song-0");
    stand.double_click("song-0");
    stand.open(Page::Lyrics);
    stand.wait_for("lyric-2");

    // A line takes the song to its time.
    stand.click("lyric-2");
    stand.wait("the third line", |bar| seconds(bar) >= 12.0);
    stand.click("lyrics-follow");
    let shown = lyrics(&stand);
    assert_eq!(shown.read_with(stand.cx, |lyrics, _| lyrics.line()), Some(2));

    stand.click("lyrics-share");
    assert!(stand.has("prompt-menu"));
    stand.cx.simulate_keystrokes("escape");
    assert!(!stand.has("prompt-menu"));

    // The song's own lyrics are the user's already, so there is nothing to keep or to look for again.
    assert!(!stand.has("lyrics-save") && !stand.has("lyrics-refresh"));
    stand.stop();
}
