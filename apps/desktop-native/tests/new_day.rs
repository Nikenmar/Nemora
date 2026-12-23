//! What Home shows as the days go by. Its own test binary: the clock is moved a day on here, and
//! stays there for the whole process.

mod stand;

use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::Duration;

use gpui_kit::TestAppContext;
use nemora_core::time::{freeze_now, now_ms};
use nemora_desktop_native::navigation::Page;
use nemora_shell::app::App;
use nemora_shell::clock::local_day;
use stand::*;

/// Waits for Rediscover on Home, which may not have had more songs than one at any time.
fn wait_for_one(stand: &mut Stand) {
    stand.wait_until("the only song of Rediscover", |stand| {
        assert!(!stand.has("for-you-song-1"), "the list of another day was shown");
        stand.has("for-you-song-0")
    });
}

#[gpui_kit::test]
fn a_new_day_has_its_own_rediscover_and_the_last_one_is_never_seen(cx: &mut TestAppContext) {
    let place = Place::new();
    // Only `b` is loved and long unheard, so it is all any day can draw.
    let app = App::open(&place.profile()).unwrap();
    let [a, b, c] = ids(&app);
    keep_rediscover(&app, &[&a, &c], "2020-01-01");
    drop(app);
    let over = Arc::new(AtomicBool::new(false));
    let mut stand = open(&place, &over, cx);

    // The application starts with the list of another day.
    stand.open(Page::Home);
    wait_for_one(&mut stand);
    assert_eq!(rediscover(&mut stand), std::slice::from_ref(&b));
    stand.double_click("for-you-song-0");
    stand.wait("today's song", |bar| title(bar) == "b");

    // Today's list stays today's, whatever it has.
    stand.open(Page::Songs);
    stand.with_app(|app| keep_rediscover(app, &[&a, &c], &local_day()));
    stand.open(Page::Home);
    stand.wait_for("for-you-song-1");

    // Midnight changes nothing in sight.
    assert!(freeze_now(now_ms() + 86_400_000));
    stand.move_on(Duration::from_secs(1));
    assert!(stand.has("for-you-song-1"));
    assert_eq!(rediscover(&mut stand), [a.clone(), c.clone()]);

    // The user comes back to the window: Home opens anew, with the list of the new day.
    stand.cx.deactivate_window();
    stand.cx.update(|window, _| window.activate_window());
    wait_for_one(&mut stand);
    assert_eq!((stand.page(), rediscover(&mut stand)), (Page::Home, vec![b.clone()]));

    // Nor does the page of Rediscover show the list of another day.
    stand.with_app(|app| keep_rediscover(app, &[&a, &c], "2020-01-01"));
    stand.open(Page::Playlist { id: "Rediscover".into() });
    stand.wait_for("song-0");
    assert!(!stand.has("song-1"));
    assert_eq!(rediscover(&mut stand), [b]);
    stand.stop();
}
