//! The settings page over a real player: what is changed on it is seen in the window at once and is
//! there after the next start.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use gpui_kit::{BorrowAppContext, TestAppContext};
use nemora_desktop_native::data::{self, ViewSource};
use nemora_desktop_native::navigation::Page;
use nemora_desktop_native::theme::{Appearance, Tokens};
use nemora_desktop_native::words::Words;

mod stand;

use stand::{Place, Stand};

fn tokens(stand: &mut Stand) -> Tokens {
    stand.cx.update(|_, cx| cx.global::<Tokens>().clone())
}

fn settings(section: Option<&str>) -> Page {
    Page::Settings { section: section.map(str::to_owned) }
}

#[gpui_kit::test]
fn the_look_is_chosen_on_the_page_and_kept(cx: &mut TestAppContext) {
    let (place, over) = (Place::new(), Arc::new(AtomicBool::new(false)));
    {
        let mut stand = stand::open(&place, &over, cx);
        stand.open(settings(None));
        stand.wait_for("lightThemeRadioBtn");
        let dark = tokens(&mut stand);
        assert_eq!(dark.appearance, Appearance::Dark);

        stand.click("accent-violet");
        stand.wait_until("the accent is violet", |stand| tokens(stand).accent != dark.accent);
        stand.click("frame-grey");
        stand.wait_until("the frame is grey", |stand| tokens(stand).chrome != dark.chrome);

        stand.click("lightThemeRadioBtn");
        stand.wait_until("the window is light", |stand| tokens(stand).appearance == Appearance::Light);
        // The light frame has one shade.
        assert!(!stand.has("frame-grey"));
        stand.click("isBreathingCoverLight");
        stand.wait("the visual is on", |bar| bar.settings.is_on("isBreathingCoverLight"));
        stand.stop();
    }
    over.store(true, Ordering::Relaxed);

    assert!(!data::is_dark(&place.profile()).unwrap());
    let kept = data::load(&place.profile(), &ViewSource::default(), None, 0.0).unwrap();
    assert!(kept.settings.is_on("isBreathingCoverLight") && !kept.follows_windows);
    assert_eq!(kept.settings.text("accentColor"), Some("violet"));
    assert_eq!(kept.settings.text("frameShade"), Some("grey"));
}

#[gpui_kit::test]
fn the_window_speaks_the_chosen_language(cx: &mut TestAppContext) {
    let (place, over) = (Place::new(), Arc::new(AtomicBool::new(false)));
    {
        let mut stand = stand::open(&place, &over, cx);
        stand.open(settings(Some("language")));
        stand.wait_for("supportedLanguagesDropdown");
        stand.click("supportedLanguagesDropdown");
        stand.click("menu: Русский");
        let language = |stand: &mut Stand| stand.cx.update(|_, cx| cx.global::<Words>().language().to_owned());
        assert_eq!(language(&mut stand), "ru");
        assert_eq!(stand.notices(), ["Язык приложения изменён."]);
        stand.stop();
        // The other tests speak English.
        stand.cx.update(|_, cx| cx.update_global(|words: &mut Words, _| *words = Words::saved(Some("en"))));
    }
    over.store(true, Ordering::Relaxed);
    assert_eq!(Words::of_profile(&place.profile()).language(), "ru");
}

#[gpui_kit::test]
fn what_the_shell_goes_by_is_kept_in_the_user_data(cx: &mut TestAppContext) {
    let (place, over) = (Place::new(), Arc::new(AtomicBool::new(false)));
    {
        let mut stand = stand::open(&place, &over, cx);
        stand.open(settings(Some("accounts")));
        stand.wait_for("enableObsWidget");
        stand.click("enableDiscordRPC");
        stand.click("enableObsWidget");
        stand.open(settings(Some("startup")));
        stand.wait_for("hideWindowOnClose");
        // It answers only when the application starts with Windows.
        stand.click("openWindowAsHiddenOnSystemStart");
        stand.click("hideWindowOnClose");
        stand.stop();
    }
    over.store(true, Ordering::Relaxed);

    let app = nemora_shell::app::App::open(&place.profile()).unwrap();
    let user = nemora_shell::commands::user_data_get(&app).unwrap();
    let is_on = |key: &str| user["preferences"][key].as_bool().unwrap();
    assert_eq!((is_on("enableDiscordRPC"), is_on("enableObsWidget")), (false, true));
    assert_eq!((is_on("openWindowAsHiddenOnSystemStart"), is_on("hideWindowOnClose")), (false, true));
}
