//! The sections that are made of boxes to check and of things to choose from.

use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use nemora_app::json::Json;
use nemora_i18n::Options;

use super::jobs::{Job, aside};
use super::saved::Setting::{Not, Own, User};
use super::{Saved, check, check_if, check_with, description, rows};
use crate::css::tw;
use crate::layers::Tip;
use crate::primitives::{Dropdown, text};
use crate::theme::Tokens;
use crate::words::Words;

/// The languages the strings are there in, by their own names (`i18n.ts`).
const LANGUAGES: [(&str, &str); 13] = [
    ("English", "en"),
    ("Русский", "ru"),
    ("Українська", "uk"),
    ("Deutsch", "de"),
    ("Español", "es"),
    ("Português", "pt"),
    ("Italiano", "it"),
    ("Français", "fr"),
    ("日本語", "ja"),
    ("简体中文", "zh-CN"),
    ("한국어", "ko"),
    ("العربية", "ar"),
    ("हिन्दी", "hi"),
];

/// The pages the window can open on.
const PAGES: [(&str, &str); 7] = [
    ("sideBar.home", "Home"),
    ("sideBar.search", "Search"),
    ("common.song_other", "Songs"),
    ("common.playlist_other", "Playlists"),
    ("common.artist_other", "Artists"),
    ("common.album_other", "Albums"),
    ("common.genre_other", "Genres"),
];

/// How often duels are offered.
const DUELS: [(&str, &str); 4] = [
    ("eloDuels.frequency_off", "off"),
    ("eloDuels.frequency_rare", "rare"),
    ("eloDuels.frequency_normal", "normal"),
    ("eloDuels.frequency_frequent", "frequent"),
];

/// A chip that opens the choices; the first of them shows for a value that is not among them.
pub fn choices(
    id: &'static str,
    choices: Vec<(SharedString, &'static str)>,
    chosen: &str,
    saved: &Entity<Saved>,
    on_pick: impl Fn(&mut Saved, &'static str, &mut Context<Saved>) + 'static,
) -> Div {
    let shown = choices.iter().find(|(_, choice)| *choice == chosen).or(choices.first());
    let (words, chosen) = shown.cloned().unwrap_or_default();
    let saved = saved.clone();
    let chip = Dropdown::new(id, "tune", words)
        .choices(choices, chosen, move |choice, _, cx| saved.update(cx, |saved, cx| on_pick(saved, choice, cx)));
    div().flex().ml(tw(2.0)).child(chip)
}

fn named(all: &[(&'static str, &'static str)], words: &Words) -> Vec<(SharedString, &'static str)> {
    all.iter().map(|(name, id)| (words.t(name), *id)).collect()
}

pub fn language(saved: &Entity<Saved>, _: &mut Window, cx: &mut App) -> Div {
    let (t, words) = (cx.global::<Tokens>().clone(), cx.global::<Words>().clone());
    let mut all = vec![(words.t("settingsPage.systemLanguage"), "system")];
    all.extend(LANGUAGES.map(|(name, code)| (name.into(), code)));
    let chip = choices("supportedLanguagesDropdown", all, saved.read(cx).language(), saved, |saved, code, cx| {
        saved.speak(code, cx);
    });
    rows(&t, [description(words.t("settingsPage.languageDescription"), &t).child(chip.mt(tw(4.0)))])
}

/// A setting that is on or off: what it does, and the box.
pub fn one(setting: super::Setting, about: &str, words: &str, saved: &Entity<Saved>, cx: &App) -> Div {
    let t = cx.global::<Tokens>();
    div().child(description(cx.global::<Words>().t(about), t)).child(check(saved, setting, words, cx))
}

pub fn accounts(saved: &Entity<Saved>, _: &mut Window, cx: &mut App) -> Div {
    let t = cx.global::<Tokens>().clone();
    let discord = ("settingsPage.enableDiscordRpcDescription", "settingsPage.enableDiscordRpc");
    let obs = ("settingsPage.enableObsWidgetDescription", "settingsPage.enableObsWidget");
    rows(
        &t,
        [
            one(User("enableDiscordRPC"), discord.0, discord.1, saved, cx),
            one(User("enableObsWidget"), obs.0, obs.1, saved, cx),
        ],
    )
}

pub fn lyrics(saved: &Entity<Saved>, _: &mut Window, cx: &mut App) -> Div {
    let t = cx.global::<Tokens>().clone();
    let translate = ("settingsPage.autoTranslateLyricsDescription", "settingsPage.autoTranslateLyrics");
    let convert = ("settingsPage.autoConvertLyricsDescription", "settingsPage.autoConvertLyrics");
    rows(
        &t,
        [
            one(Own("autoTranslateLyrics"), translate.0, translate.1, saved, cx),
            library(saved, &t, cx),
            one(Own("autoConvertLyrics"), convert.0, convert.1, saved, cx),
        ],
    )
}

/// Lyrics for the whole library, found one after another in the background; it is off until the user
/// turns it on, as the names of the songs go to LRCLIB.
fn library(saved: &Entity<Saved>, t: &Tokens, cx: &App) -> Div {
    const SETTING: super::Setting = Own("isLyricsLibraryEnabled");
    let words = cx.global::<Words>();
    let check = check_with(saved, SETTING, "lyricsLibrary.label", cx, |saved, is_on, cx| {
        saved.turn(SETTING, is_on, cx);
        saved.run_job(Job::Lyrics, is_on, cx);
    });
    let status = saved.read(cx).job(Job::Lyrics).map(|progress| {
        let options = Options::new().text("done", progress.done.to_string()).text("total", progress.total.to_string());
        let mut told = words.with("lyricsLibrary.progress", &options).to_string();
        if progress.is_running {
            told = format!("{told} · {}", words.t("lyricsLibrary.running"));
        }
        let is_stopped = !progress.is_running && saved.read(cx).is_on(SETTING);
        let stopped = progress.error.as_ref().filter(|_| is_stopped).map(|error| {
            let why = words.with("lyricsLibrary.stopped", &Options::new().text("error", error.as_str()));
            div().text_color(t.danger).child(format!(" · {why}"))
        });
        aside(t).flex().flex_wrap().child(told).children(stopped)
    });
    div().child(description(words.t("lyricsLibrary.description"), t)).child(check).children(status)
}

pub fn default_page(saved: &Entity<Saved>, _: &mut Window, cx: &mut App) -> Div {
    let (t, words) = (cx.global::<Tokens>().clone(), cx.global::<Words>().clone());
    let chosen = saved.read(cx).settings().text("defaultPageOnStartUp").unwrap_or("Home").to_owned();
    let chip = choices("defaultPageDropdown", named(&PAGES, &words), &chosen, saved, |saved, page, cx| {
        saved.choose("defaultPageOnStartUp", Json::String(page.to_owned()), cx);
    });
    rows(&t, [description(words.t("settingsPage.changeDefaultPageDescription"), &t).child(chip.mt(tw(4.0)))])
}

pub fn preferences(saved: &Entity<Saved>, _: &mut Window, cx: &mut App) -> Div {
    let (t, words) = (cx.global::<Tokens>().clone(), cx.global::<Words>().clone());
    let plain = [
        (Own("isSongIndexingEnabled"), "settingsPage.songIndexingDescription", "settingsPage.enableSongIndexing"),
        (
            Own("showTrackNumberAsSongIndex"),
            "settingsPage.showTrackNumberAsSongIndexDescription",
            "settingsPage.showTrackNumberAsSongIndex",
        ),
        (
            Own("showArtistArtworkNearSongControls"),
            "settingsPage.showArtistArtworkNearSongControlsDescription",
            "settingsPage.showArtistArtworkNearSongControls",
        ),
        (
            Not("isSpotifyArtistPageDisabled"),
            "settingsPage.readSpotifyArtistPagesDescription",
            "settingsPage.readSpotifyArtistPages",
        ),
        (
            Own("disableBackgroundArtworks"),
            "settingsPage.disableBackgroundArtworksDescription",
            "settingsPage.disableBackgroundArtworks",
        ),
    ];
    // Each has a margin under it inside its row, as in the view.
    let plain = plain.map(|(setting, about, words)| one(setting, about, words, saved, cx).child(div().h(tw(4.0))));

    let mosaics = Own("enableArtworkFromSongCovers");
    let has_mosaics = saved.read(cx).is_on(mosaics);
    let artworks =
        one(mosaics, "settingsPage.playlistArtworksDescription", "settingsPage.enablePlaylistArtworks", saved, cx)
            .child(
                check_if(
                    saved,
                    Own("shuffleArtworkFromSongCovers"),
                    "settingsPage.shuffleArtworkFromSongCovers",
                    has_mosaics,
                    cx,
                )
                .mt(tw(6.0)),
            )
            .child(div().h(tw(4.0)));

    let chosen = saved.read(cx).settings().duels.clone();
    let chip = choices("duelInvitesFrequency", named(&DUELS, &words), &chosen, saved, |saved, often, cx| {
        saved.offer_duels(often, cx);
    });
    let duels = div()
        .child(text(words.t("eloDuels.settingsLabel"), 16.0, 24.0, 500.0, t.ink))
        .child(description(words.t("eloDuels.settingsDescription"), &t))
        .child(chip.mt(tw(4.0)));
    rows(&t, plain.into_iter().chain([artworks, duels]))
}

pub fn accessibility(saved: &Entity<Saved>, _: &mut Window, cx: &mut App) -> Div {
    let t = cx.global::<Tokens>().clone();
    let about = ("settingsPage.reducedMotionDescription", "settingsPage.enableReducedMotion");
    rows(&t, [one(Own("isReducedMotion"), about.0, about.1, saved, cx)])
}

pub fn performance(saved: &Entity<Saved>, _: &mut Window, cx: &mut App) -> Div {
    let t = cx.global::<Tokens>().clone();
    let battery = ("settingsPage.removeAnimationOnBatteryDescription", "settingsPage.removeAnimationOnBattery");
    let screen = ("settingsPage.allowToPreventScreenSleepingDescription", "settingsPage.allowToPreventScreenSleeping");
    rows(
        &t,
        [
            one(Own("removeAnimationsOnBatteryPower"), battery.0, battery.1, saved, cx),
            one(Own("allowToPreventScreenSleeping"), screen.0, screen.1, saved, cx),
        ],
    )
}

pub fn startup(saved: &Entity<Saved>, _: &mut Window, cx: &mut App) -> Div {
    let (t, words) = (cx.global::<Tokens>().clone(), cx.global::<Words>().clone());
    let launches = User("autoLaunchApp");
    let is_open = saved.read(cx).is_on(launches);
    let about = ("settingsPage.autoLaunchAtStartDescription", "settingsPage.autoLaunchAtStart");
    let hidden = div()
        .relative()
        .child(description(words.t("settingsPage.hideWindowAtStartDescription"), &t))
        .child(check_if(saved, User("openWindowAsHiddenOnSystemStart"), "settingsPage.hideWindowAtStart", is_open, cx))
        .when(!is_open, |d| d.opacity(0.5).child(Tip::new("hidden-start", words.t("common.optionDisabled"))));
    let close = ("settingsPage.hideWindowOnCloseDescription", "settingsPage.hideWindowOnClose");
    rows(
        &t,
        [
            one(launches, about.0, about.1, saved, cx),
            hidden,
            one(User("hideWindowOnClose"), close.0, close.1, saved, cx),
        ],
    )
}

pub fn advanced(saved: &Entity<Saved>, _: &mut Window, cx: &mut App) -> Div {
    let t = cx.global::<Tokens>().clone();
    let about = ("settingsPage.saveVerboseLogsDescription", "settingsPage.saveVerboseLogs");
    rows(&t, [one(User("saveVerboseLogs"), about.0, about.1, saved, cx)])
}
