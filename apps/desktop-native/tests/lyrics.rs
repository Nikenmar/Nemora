//! The page of the lyrics over a real player: what is made of the lines, whose they are, the card of
//! one of them, and the editor that writes their times.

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

#[gpui_kit::test]
fn lines_are_timed_written_and_kept(cx: &mut TestAppContext) {
    let place = Place::new();
    std::fs::write(place.0.join("music/a.lrc"), "First line\nSecond line").unwrap();
    let over = Arc::new(AtomicBool::new(false));
    let mut stand = open(&place, &over, cx);
    stand.wait_for("song-0");
    stand.double_click("song-0");
    let id = stand.wait("the song", |bar| bar.song.is_some()).song.unwrap().id;
    stand.open(Page::LyricsEditor { id, lyrics: None });

    // It tells how it is used, and the page has the keys after that.
    stand.wait_for("editor-help-shortcuts");
    stand.cx.simulate_keystrokes("escape");
    assert!(!stand.has("editor-help-shortcuts") && !stand.has("editor-no-focus"));
    stand.wait_for("line-edit-1");
    stand.cx.simulate_keystrokes("enter");
    assert!(stand.has("line-instrumental-0"));
    stand.wait("a second", |bar| seconds(bar) >= 1.0);
    stand.cx.simulate_keystrokes("enter");
    assert!(stand.has("line-instrumental-1") && !stand.has("line-instrumental-0"));
    stand.cx.simulate_keystrokes("space");
    stand.wait("the pause", |bar| !bar.is_playing);

    stand.click("line-edit-1");
    stand.cx.simulate_keystrokes("ctrl-a");
    stand.cx.simulate_input("Another line");
    stand.cx.simulate_keystrokes("enter");
    assert!(stand.has("line-edit-1") && !stand.has("line-done-1"));

    stand.click("editor-save");
    stand.click("lyrics-keep");
    stand.wait_until("the lyrics are not kept", |stand| !stand.has("lyrics-keep"));
    stand.open(Page::Lyrics);
    // The wait before the first line is a line of its own.
    stand.wait_until("the new lines are not shown", |stand| {
        lines(stand).ends_with(&["First line", "Another line"].map(str::to_owned))
    });
    let start = lyrics(&stand).read_with(stand.cx, |lyrics, _| match lyrics.found() {
        Found::Synced { lines, .. } => lines.last().unwrap().start,
        _ => panic!("no times"),
    });
    assert!(start >= 1.0, "{start}");
    stand.stop();
}

#[gpui_kit::test]
fn the_editor_waits_for_its_own_song(cx: &mut TestAppContext) {
    let place = Place::new();
    let over = Arc::new(AtomicBool::new(false));
    let mut stand = open(&place, &over, cx);
    stand.prefer("doNotShowHelpPageOnLyricsEditorStartUp");
    stand.wait_for("song-0");
    stand.double_click("song-0");
    let id = stand.wait("the song", |bar| bar.song.is_some()).song.unwrap().id;
    stand.double_click("song-1");
    stand.wait("another song", |bar| bar.song.as_ref().is_some_and(|song| song.id != id));
    stand.open(Page::LyricsEditor { id: id.clone(), lyrics: None });
    stand.wait_for("editor-play-song");
    assert!(!stand.has("editor-help-shortcuts"));
    stand.click("editor-play-song");
    stand.wait("its song", |bar| bar.song.as_ref().is_some_and(|song| song.id == id));
    assert!(!stand.has("editor-play-song"));
    stand.stop();
}
