//! Files dragged onto the window from Explorer: a music file plays as a file opened with Nemora,
//! another file is refused with its prompt, a folder opens the prompt that adds music folders. Songs
//! that Nemora itself drags out are left alone.

mod stand;

use stand::*;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use gpui_kit::TestAppContext;
use nemora_shell::dragout::Out;

#[gpui_kit::test]
fn what_is_dropped_on_the_window(cx: &mut TestAppContext) {
    let place = Place::new();
    let outside = place.0.join("outside");
    std::fs::create_dir_all(&outside).unwrap();
    let song = outside.join("dropped.wav");
    write_wav(&song, 20, 90, &[(b"INAM", "dropped")]);
    let own = outside.join("own.wav");
    write_wav(&own, 20, 120, &[(b"INAM", "own")]);
    let note = outside.join("notes.txt");
    std::fs::write(&note, "not a song").unwrap();
    let over = Arc::new(AtomicBool::new(false));
    let mut stand = open(&place, &over, cx);

    stand.drop_files(&[song]);
    stand.wait("the dropped file plays", |bar| title(bar) == "dropped" && bar.is_playing);

    stand.drop_files(std::slice::from_ref(&note));
    stand.wait_for("unsupported-ok");
    stand.click("unsupported-ok");
    stand.wait_until("the prompt goes", |stand| !stand.has("unsupported-ok"));

    // Nemora's own files, let go over it on their way out: no prompt, and nothing else plays.
    {
        let _out = Out::begin();
        stand.drop_files(std::slice::from_ref(&note));
        stand.drop_files(std::slice::from_ref(&own));
        assert!(!stand.has("unsupported-ok"));
        assert_eq!(title(&stand.bar()), "dropped");
    }

    // A folder is not added on its own: the prompt shows it, and the user adds it.
    stand.drop_files(std::slice::from_ref(&outside));
    stand.wait_for("add-folders");

    stand.stop();
    over.store(true, Ordering::SeqCst);
}
