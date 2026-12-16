//! The tag editor over a real library: what is written on the page is written into the file.

mod stand;

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use gpui_kit::TestAppContext;
use nemora_core::tags::{TagEdit, TrackTags, read_tags, write_tags};
use nemora_desktop_native::navigation::Page;
use stand::*;

fn song(place: &Place, name: &str) -> PathBuf {
    place.0.join("music").join(format!("{name}.wav"))
}

fn tags(path: &Path) -> TrackTags {
    read_tags(path).unwrap()
}

/// Replaces what is written in a field.
fn write(stand: &mut Stand, field: &'static str, text: &str) {
    stand.click(field);
    stand.cx.simulate_keystrokes("ctrl-a");
    match text {
        "" => stand.cx.simulate_keystrokes("backspace"),
        text => stand.cx.simulate_input(text),
    }
}

#[gpui_kit::test]
fn tags_are_written_into_the_file_and_the_library(cx: &mut TestAppContext) {
    let place = Place::new();
    let path = song(&place, "a");
    let picture = {
        let mut bytes = std::io::Cursor::new(Vec::new());
        image::RgbImage::from_pixel(8, 8, image::Rgb([200, 30, 30]))
            .write_to(&mut bytes, image::ImageFormat::Png)
            .unwrap();
        bytes.into_inner()
    };
    let before = tags(&path);
    let edit = TagEdit {
        title: before.title,
        artists: before.artists,
        album: before.album,
        genres: before.genres,
        cover: Some(picture),
        ..TagEdit::default()
    };
    write_tags(&path, &edit).unwrap();
    nemora_shell::app::App::open(&place.profile()).unwrap().scan().unwrap();

    let over = Arc::new(AtomicBool::new(false));
    let mut stand = open(&place, &over, cx);
    stand.wait_for("song-0");
    stand.right_click("song-0");
    stand.click("menu: Edit song tags");
    stand.wait_for("tags-title");
    assert!(matches!(stand.page(), Page::SongTags { .. }));

    // Going back to the file asks first, and does nothing while nothing was written.
    write(&mut stand, "tags-title", "wrong");
    stand.wheel("tag-editor", 3000.0);
    stand.click("tags-reset");
    stand.click("reset-tags");
    stand.wheel("tag-editor", -3000.0);

    write(&mut stand, "tags-year", "19x99");
    stand.click("artists-search-");
    stand.cx.simulate_input("birch");
    stand.wait_for("artists-found-Birch");
    stand.click("artists-found-Birch");
    assert!(stand.has("artists-remove-Ash") && stand.has("artists-remove-Birch"));
    stand.click("genres-remove-Rock");
    stand.click("genres-search-");
    stand.cx.simulate_input("Funk");
    stand.click("genres-add-");
    assert!(stand.has("genres-remove-Funk") && !stand.has("genres-remove-Rock"));
    stand.click("tags-picture-remove");
    assert!(!stand.has("tags-picture-remove"));
    stand.wheel("tag-editor", 3000.0);
    write(&mut stand, "tags-composer", "Cedar");
    stand.click("tags-save");
    stand.wait_until("the file is written", |_| tags(&path).composer.is_some());
    let saved = tags(&path);
    assert_eq!(
        (saved.title.as_str(), saved.year),
        ("a", Some(1999)),
        "the title was put back, the year has no letters"
    );
    assert_eq!((saved.artists, saved.genres), (vec!["Ash".to_owned(), "Birch".into()], vec!["Funk".to_owned()]));
    assert_eq!((saved.album.as_deref(), saved.cover), (Some("Dawn"), None), "the picture is out of the file");

    // The library has the new names.
    stand.open(Page::Genre { id: "Funk".into() });
    stand.wait_for("song-0");
    stand.stop();
}

#[gpui_kit::test]
fn lyrics_are_kept_with_the_tags(cx: &mut TestAppContext) {
    let place = Place::new();
    let path = song(&place, "b");
    let over = Arc::new(AtomicBool::new(false));
    let stored = |place: &Place| {
        let app = nemora_shell::app::App::open(&place.profile()).unwrap();
        let db = app.read();
        let song = nemora_core::library::song_at(&db, &path.to_string_lossy()).unwrap().unwrap();
        nemora_core::lyrics::stored(&db, &song).unwrap()
    };
    let mut stand = open(&place, &over, cx);
    stand.wait_for("song-1");
    stand.right_click("song-1");
    stand.click("menu: Edit song tags");
    stand.wait_for("tags-title");
    stand.wheel("tag-editor", 3000.0);
    stand.click("lyrics-unsynced");
    write(&mut stand, "lyrics-text", "one more line");
    stand.click("tags-save");
    stand.wait_until("the lyrics are kept", |_| stored(&place).is_some_and(|(text, _)| text == "one more line"));
    assert_eq!(stored(&place).unwrap().1, "user");

    // Wiped out, they are forgotten.
    write(&mut stand, "lyrics-text", "");
    stand.wait_until("the lyrics are gone", |stand| {
        stand.click("tags-save");
        stored(&place).is_none()
    });
    assert_eq!(tags(&path).title, "b");
    stand.stop();
}
