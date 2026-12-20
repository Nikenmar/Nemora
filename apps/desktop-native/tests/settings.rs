//! The settings page over a real player: what is changed on it is seen in the window at once and is
//! there after the next start.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use gpui_kit::{BorrowAppContext, TestAppContext};
use nemora_app::equalizer::PRESETS;
use nemora_app::sound::Correction;
use nemora_app::store::read_texts;
use nemora_desktop_native::data::{self, ViewSource};
use nemora_desktop_native::navigation::Page;
use nemora_desktop_native::player;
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
        // The accent glides to the new one, as the cover's light does.
        stand.wait_until("the accent is on its way", |stand| {
            stand.pass(Duration::from_millis(100));
            tokens(stand).accent != dark.accent
        });
        let on_its_way = tokens(&mut stand).accent;
        stand.pass(Duration::from_millis(600));
        let violet = tokens(&mut stand).accent;
        assert_ne!(violet, on_its_way, "it goes on");
        stand.pass(Duration::from_millis(600));
        assert_eq!(tokens(&mut stand).accent, violet, "and comes to a stop");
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
fn smart_shuffle_is_set_part_by_part_and_at_once(cx: &mut TestAppContext) {
    let (place, over) = (Place::new(), Arc::new(AtomicBool::new(false)));
    let mut stand = stand::open(&place, &over, cx);
    stand.open(settings(Some("playback")));
    stand.wait_for("showSongRemainingTime");
    // It is on until it is turned off, which is kept the other way round.
    stand.click("isSoundInFileDisabled");
    stand.wait("the sound is not written", |bar| bar.settings.is_on("isSoundInFileDisabled"));

    stand.click("classic");
    let is_classic = |bar: &player::Bar| {
        bar.settings.is_on("isFairRotationDisabled") && bar.settings.is_on("isTeachingDuelsDisabled")
    };
    stand.wait("Smart Shuffle is as it was", is_classic);
    stand.click("recommended");
    stand.wait("every part that is on at first is on", move |bar| {
        !is_classic(bar) && !bar.settings.is_on("isNightShuffleEnabled")
    });
    stand.click("isSkipAwareDisabled");
    stand.wait("skips say nothing", |bar| bar.settings.is_on("isSkipAwareDisabled"));
    stand.stop();
    over.store(true, Ordering::Relaxed);
}

#[gpui_kit::test]
fn the_bands_are_set_one_by_one_and_by_a_preset(cx: &mut TestAppContext) {
    let (place, over) = (Place::new(), Arc::new(AtomicBool::new(false)));
    let mut stand = stand::open(&place, &over, cx);
    stand.open(settings(Some("equalizer")));
    stand.wait_for("equalizerPreset");
    stand.click("equalizerPreset");
    stand.click("menu: Bass booster");
    let booster = PRESETS.iter().find(|(name, _)| *name == "bassBooster").unwrap().1;
    stand.wait("the bass is up", move |bar| bar.settings.equalizer == booster);

    stand.click("resetEqualizer");
    stand.wait("every band is flat", |bar| bar.settings.equalizer == [0.0; 10]);
    stand.click("band-3");
    stand.cx.simulate_keystrokes("home");
    stand.wait("one band is all the way down", |bar| bar.settings.equalizer[3] == -12.0);
    stand.cx.simulate_keystrokes("up");
    stand.wait("and a step up", |bar| bar.settings.equalizer[3] == -11.9 && bar.settings.equalizer[2] == 0.0);
    stand.stop();
    over.store(true, Ordering::Relaxed);
}

#[gpui_kit::test]
fn headphones_are_found_in_the_list_fetched_before(cx: &mut TestAppContext) {
    let (place, over) = (Place::new(), Arc::new(AtomicBool::new(false)));
    let index = "- [Alpha One](./someone/over-ear/Alpha%20One) by someone\n\
                 - [Beta Two](./someone/over-ear/Beta%20Two) by someone\n";
    std::fs::write(place.profile().join("autoeq-index.md"), index).unwrap();
    let saved = serde_json::json!({
        "isOn": true, "name": "Alpha One", "source": "someone",
        "text": "Preamp: -3 dB\nFilter 1: ON PK Fc 105 Hz Gain 3 dB Q 0.70\n",
    });
    let saved_texts = |place: &Place| {
        let app = nemora_shell::app::App::open(&place.profile()).unwrap();
        read_texts(&app.read()).unwrap()
    };
    {
        let app = nemora_shell::app::App::open(&place.profile()).unwrap();
        let key = "view.local.nemora.correction";
        app.write(|db| nemora_core::settings::set_device(db, key, &saved.to_string().into())).unwrap();
    }
    {
        let mut stand = stand::open(&place, &over, cx);
        stand.open(settings(Some("equalizer")));
        stand.wait_for("headphoneCorrection");
        stand.wheel("equalizerPreset", 400.0);
        stand.click("headphoneCorrection");
        stand.click("correction-list");
        stand.wait_for("correction-query");
        stand.click("correction-query");
        stand.cx.simulate_input("two beta");
        stand.wait_for("headphones-0");
        assert!(!stand.has("headphones-1"));
        stand.stop();
    }
    over.store(true, Ordering::Relaxed);
    let kept = Correction::from_saved(saved_texts(&place).local.get("nemora.correction").map(String::as_str));
    assert_eq!((kept.is_on, kept.name.as_str()), (false, "Alpha One"));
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

#[gpui_kit::test]
fn the_storage_is_measured_when_asked(cx: &mut TestAppContext) {
    let (place, over) = (Place::new(), Arc::new(AtomicBool::new(false)));
    {
        let mut stand = stand::open(&place, &over, cx);
        stand.open(settings(Some("storage")));
        stand.wait_for("measure-storage");
        assert!(!stand.has("storage-bar"));
        stand.click("measure-storage");
        stand.wait_for("storage-bar");
        // It can be measured again from there.
        stand.wait_for("measure-again");
        stand.stop();
    }
    over.store(true, Ordering::Relaxed);
    let app = nemora_shell::app::App::open(&place.profile()).unwrap();
    let user = nemora_shell::commands::user_data_get(&app).unwrap();
    assert!(user["storageMetrics"]["appDataSizes"]["librarySize"].as_f64().unwrap() > 0.0);
}

#[gpui_kit::test]
fn what_agents_may_do_is_chosen_and_their_log_cleared(cx: &mut TestAppContext) {
    let (place, over) = (Place::new(), Arc::new(AtomicBool::new(false)));
    {
        let app = nemora_shell::app::App::open(&place.profile()).unwrap();
        let entry = r#"[{"at":1765000000000,"agent":"codex","method":"view.pause","detail":"view.pause"}]"#;
        let log = serde_json::from_str(entry).unwrap();
        app.write(|db| nemora_core::settings::set_device(db, "agent.log", &log)).unwrap();
    }
    {
        let mut stand = stand::open(&place, &over, cx);
        stand.open(settings(Some("agents")));
        stand.wait_for("agent-level: Read");
        // Nobody who has no Reever sees its row.
        assert!(!stand.has("reever-level: Read"));
        stand.click("agent-level: Read");
        stand.click("clear-agent-log");
        stand.wait_until("the log is empty", |stand| !stand.has("clear-agent-log"));
        stand.stop();
    }
    over.store(true, Ordering::Relaxed);
    let app = nemora_shell::app::App::open(&place.profile()).unwrap();
    let kept = nemora_shell::agent::agent_settings(&app).unwrap();
    assert_eq!((kept.access.as_str(), kept.log.len()), ("read", 0));
}

#[gpui_kit::test]
fn about_opens_its_dialogs_and_leaves_word_for_the_next_start(cx: &mut TestAppContext) {
    let (place, over) = (Place::new(), Arc::new(AtomicBool::new(false)));
    {
        let mut stand = stand::open(&place, &over, cx);
        stand.prefer("isReducedMotion");
        stand.open(settings(Some("about")));
        stand.wait_for("about-notes");
        for dialog in ["about-notes", "about-privacy", "about-licences", "about-shortcuts"] {
            stand.click(dialog);
            stand.wait_for("prompt-menu");
            stand.cx.simulate_keystrokes("escape");
            stand.wait_until("the dialog is closed", |stand| !stand.has("prompt-menu"));
        }
        stand.click("about-history");
        stand.wait_for("confirm");
        stand.click("confirm");
        stand.wait_until("the history is cleared", |stand| !stand.notices().is_empty());

        stand.click("about-clear");
        stand.click("confirm-clear");
        let staged = place.profile().join("nemora.view.reset");
        stand.wait_until("the next start knows", |_| staged.exists());
        assert!(!place.profile().join("nemora.db.reset").exists());
        stand.stop();
    }
    over.store(true, Ordering::Relaxed);

    let songs = |place: &Place| data::load(&place.profile(), &ViewSource::default(), None, 0.0).unwrap();
    assert!(songs(&place).settings.is_on("isReducedMotion"));
    nemora_shell::appdata::apply_staged(&place.profile()).unwrap();
    assert!(!songs(&place).settings.is_on("isReducedMotion"));
    let app = nemora_shell::app::App::open(&place.profile()).unwrap();
    assert!(app.read().meta("import:nemora-1.x").unwrap().as_deref() != Some("reset"), "the library stays");
}
