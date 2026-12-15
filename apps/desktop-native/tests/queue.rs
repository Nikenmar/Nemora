//! The queue page over a real library: the songs are dragged, taken out, mixed and played from it.

mod stand;

use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use gpui_kit::{Modifiers, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, TestAppContext, point, px};
use nemora_desktop_native::navigation::Page;
use stand::*;

/// The songs of the queue by their titles, `ids` being those of `a`, `b` and `c`.
fn order(stand: &mut Stand, ids: &[String]) -> String {
    let letter = |song: &String| ["a", "b", "c"][ids.iter().position(|id| id == song).unwrap()];
    stand.bar().queue.songs.iter().map(letter).collect()
}

#[gpui_kit::test]
fn the_queue_is_put_in_order_and_played(cx: &mut TestAppContext) {
    let place = Place::new();
    let over = Arc::new(AtomicBool::new(false));
    let mut stand = open(&place, &over, cx);
    stand.open(Page::Queue);
    assert!(!stand.has("song-0"));
    stand.open(Page::Songs);
    stand.wait_for("song-2");
    stand.double_click("song-0");
    let ids = stand.wait("the queue", |bar| title(bar) == "a" && bar.is_playing).queue.songs.clone();
    assert_eq!(ids.len(), 3);
    stand.open(Page::Queue);
    stand.wait_for("song-2");

    // The first one is dragged under the last, and it goes on playing.
    let (from, to) = (stand.place("song-0", 0.5), stand.place("song-2", 0.5));
    let (button, modifiers) = (MouseButton::Left, Modifiers::default());
    let drag = |stand: &mut Stand, place, is_held| {
        let pressed_button = if is_held { Some(button) } else { None };
        stand.cx.simulate_event(MouseMoveEvent { position: place, pressed_button, modifiers });
        stand.cx.run_until_parked();
    };
    stand.cx.simulate_event(MouseDownEvent { position: from, button, modifiers, click_count: 1, first_mouse: false });
    drag(&mut stand, from + point(px(0.0), px(10.0)), true);
    drag(&mut stand, to, true);
    stand.cx.simulate_event(MouseUpEvent { position: to, button, modifiers, click_count: 1 });
    stand.wait_until("it moved", |stand| order(stand, &ids) == "bca");
    let bar = stand.bar();
    assert_eq!((title(&bar), bar.queue.current), ("a", Some(2)));

    // Let go outside of the list, it stays where it was.
    let outside = stand.place("queue-shuffle", 0.5);
    stand.cx.simulate_event(MouseDownEvent { position: from, button, modifiers, click_count: 1, first_mouse: false });
    drag(&mut stand, to, true);
    drag(&mut stand, outside, true);
    stand.cx.simulate_event(MouseUpEvent { position: outside, button, modifiers, click_count: 1 });
    assert_eq!(order(&mut stand, &ids), "bca");

    // The same from the keyboard: the row with the focus goes up.
    stand.click("song-2");
    stand.cx.simulate_keystrokes("shift-up");
    stand.wait_until("it went up", |stand| order(stand, &ids) == "bac");

    stand.double_click("song-0");
    stand.wait("the first one plays", |bar| title(bar) == "b" && bar.queue.current == Some(0));

    // A song put there again is a row of its own: the second one plays, and leaves alone.
    stand.right_click("song-0");
    stand.click("menu: Add to queue");
    stand.wait_for("song-3");
    stand.double_click("song-3");
    stand.wait("the second one plays", |bar| title(bar) == "b" && bar.queue.current == Some(3));
    stand.right_click("song-0");
    stand.click("menu: Remove from queue");
    stand.wait_until("the first one is gone", |stand| order(stand, &ids) == "acb");
    assert_eq!(stand.bar().queue.current, Some(2));

    stand.click("queue-shuffle");
    let mixed = stand.wait("it is mixed", |bar| bar.queue.current == Some(0));
    assert_eq!((title(&mixed), mixed.queue.songs.len()), ("b", 3));
    assert!(!stand.notices().is_empty());

    stand.click("title-more");
    stand.click("menu: Clear Queue");
    stand.wait("it is cleared", |bar| bar.queue.songs.len() < 2);
    stand.stop();
}

#[gpui_kit::test]
fn the_mix_of_the_day_is_played_and_saved(cx: &mut TestAppContext) {
    let place = Place::new();
    let over = Arc::new(AtomicBool::new(false));
    let mut stand = open(&place, &over, cx);
    stand.open(Page::SmartList { id: "mix".into() });
    stand.wait_for("song-0");

    stand.click("play-all");
    let bar = stand.wait("the mix plays", |bar| bar.is_playing);
    assert_eq!(bar.queue.kind.as_deref(), Some("songs"));
    let picked = bar.queue.songs.len();

    stand.click("new-mix");
    stand.wait_until("another mix is there", |stand| {
        let parts = stand.shell.read_with(stand.cx, |shell, _| shell.parts().clone());
        parts.picks.read_with(stand.cx, |picks, _| !picks.is_making() && picks.mix().is_some_and(|mix| mix.round == 1))
    });

    stand.click("smart-list-save");
    stand.wait_until("it is saved", |stand| stand.notices().iter().any(|said| said.contains("Mix of the day 20")));
    stand.open(Page::Playlists);
    stand.wait_until("the playlist is there", |stand| stand.has("playlist-3"));

    // A list without songs says so, and what is asked of it does nothing.
    stand.open(Page::SmartList { id: "energetic".into() });
    assert!(!stand.has("song-0"));
    stand.click("play-all");
    assert_eq!(stand.bar().queue.songs.len(), picked);
    stand.stop();
}
