//! The card of a new version over a real player.

use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use gpui_kit::TestAppContext;
use nemora_desktop_native::layers::update::{Accepted, NewVersion, Stage};

mod stand;

use stand::Place;

fn version() -> NewVersion {
    let notes = "- One\n- Two".to_owned();
    NewVersion { version: "9.9.9".to_owned(), current: "3.0.6".to_owned(), notes, released_at: None }
}

#[gpui_kit::test]
fn a_version_is_taken_or_left_for_later(cx: &mut TestAppContext) {
    let (place, over) = (Place::new(), Arc::new(AtomicBool::new(false)));
    let mut stand = stand::open(&place, &over, cx);
    let card = stand.shell.read_with(stand.cx, |shell, _| shell.update_card().clone());
    let accepted = Rc::new(Cell::new(0));
    let heard = accepted.clone();
    let _hears = stand.cx.update(|_, cx| cx.subscribe(&card, move |_, _: &Accepted, _| heard.set(heard.get() + 1)));
    assert!(!stand.has("update-card"));

    card.update(stand.cx, |card, cx| card.offer(version(), cx));
    stand.wait_for("update-later");
    stand.click("update-later");
    stand.wait_until("the card is gone", |stand| !stand.has("update-card"));
    assert_eq!(accepted.get(), 0);

    card.update(stand.cx, |card, cx| card.offer(version(), cx));
    stand.wait_for("update-now");
    stand.click("update-now");
    stand.wait_until("the download began", |stand| !stand.has("update-now"));
    assert_eq!(accepted.get(), 1);
    let stage = card.read_with(stand.cx, |card, _| card.stage());
    assert_eq!(stage, Some(Stage::Downloading { done: 0, total: None }));

    // It stays until the installer closes the application, or the download failed.
    card.update(stand.cx, |card, cx| card.reach(Stage::Installing, cx));
    assert!(stand.has("update-card"));
    card.update(stand.cx, |card, cx| card.dismiss(cx));
    stand.wait_until("the card is gone", |stand| !stand.has("update-card"));
    card.update(stand.cx, |card, cx| card.reach(Stage::Installing, cx));
    assert!(!stand.has("update-card"));
    stand.stop();
    over.store(true, Ordering::Relaxed);
}
