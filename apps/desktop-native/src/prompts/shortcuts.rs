//! `SettingsPage/AppShortcutsPrompt.tsx`: the keys of the window. The page's reload and the
//! developer tools are the browser's and have no keys here.

use gpui_kit::*;

use crate::css::{css, tw};
use crate::layers::Prompt;
use crate::primitives::text;
use crate::theme::Tokens;
use crate::words::Words;

/// A key of the list: one the words name (`appShortcutsPrompt.<name>`), or the sign itself.
enum Key {
    Named(&'static str),
    Sign(&'static str),
}

use Key::{Named, Sign};

const CTRL: Key = Named("ctrlKey");
const SHIFT: Key = Named("shiftKey");
const ALT: Key = Named("altKey");
const ENTER: Key = Named("enterKey");
const UP: Key = Named("upArrowKey");
const DOWN: Key = Named("downArrowKey");
const LEFT: Key = Named("leftArrowKey");
const RIGHT: Key = Named("rightArrowKey");

type Shortcut = (&'static str, &'static [Key]);

const CATEGORIES: [(&str, &[Shortcut]); 6] = [
    (
        "mediaPlayback",
        &[
            ("playPause", &[Named("spaceKey")]),
            ("toggleMute", &[CTRL, Sign("M")]),
            ("nextSong", &[CTRL, RIGHT]),
            ("prevSong", &[CTRL, LEFT]),
            ("tenSecondsForward", &[SHIFT, RIGHT]),
            ("tenSecondsBackward", &[SHIFT, LEFT]),
            ("upVolume", &[CTRL, UP]),
            ("downVolume", &[CTRL, DOWN]),
            ("toggleShuffle", &[CTRL, Sign("S")]),
            ("toggleRepeat", &[CTRL, Sign("T")]),
            ("toggleFavorite", &[CTRL, Sign("H")]),
            ("upPlaybackRate", &[CTRL, Sign("]")]),
            ("downPlaybackRate", &[CTRL, Sign("[")]),
            ("resetPlaybackRate", &[CTRL, Sign("\\")]),
        ],
    ),
    (
        "navigation",
        &[
            ("goHome", &[ALT, Named("homeKey")]),
            ("goBack", &[ALT, LEFT]),
            ("goForward", &[ALT, RIGHT]),
            ("openMiniPlayer", &[CTRL, Sign("N")]),
            ("goToLyrics", &[CTRL, Sign("L")]),
            ("goToQueue", &[CTRL, Sign("Q")]),
            ("goToSearch", &[CTRL, Sign("F")]),
        ],
    ),
    ("selections", &[("selectMultipleItems", &[SHIFT, Named("mouseClick")])]),
    ("lyrics", &[("playNextLyricsLine", &[ALT, DOWN]), ("playPrevLyricsLine", &[ALT, UP])]),
    (
        "lyricsEditor",
        &[
            ("selectNextLyricsLine", &[ENTER]),
            ("selectPrevLyricsLine", &[SHIFT, ENTER]),
            ("selectCustomLyricsLine", &[Named("doubleClick")]),
        ],
    ),
    (
        "otherShortcuts",
        &[
            ("toggleTheme", &[CTRL, Sign("Y")]),
            ("toggleMiniPlayerAlwaysOnTop", &[CTRL, Sign("O")]),
            ("openAppShortcutsPrompt", &[CTRL, Sign("/")]),
        ],
    ),
];

pub fn prompt() -> Prompt {
    Prompt::new(|_, cx| {
        let (t, words) = (cx.global::<Tokens>(), cx.global::<Words>());
        let word = |key: &str| words.t(&format!("appShortcutsPrompt.{key}"));
        let categories = CATEGORIES.iter().map(|(title, shortcuts)| {
            let lines = shortcuts.iter().map(|(label, keys)| line(word(label), keys, &word, t));
            div()
                .mt(tw(8.0))
                .child(text(word(title), 15.0, 20.0, 600.0, t.ink))
                .child(div().ml(tw(4.0)).flex().flex_wrap().justify_between().children(lines))
        });
        div()
            .child(text(word("inAppShortcuts"), 20.0, 26.0, 600.0, t.ink).w_full().flex().justify_center())
            .child(div().px(tw(4.0)).children(categories))
    })
}

fn line(label: SharedString, keys: &[Key], word: &impl Fn(&str) -> SharedString, t: &Tokens) -> Div {
    let names = keys.iter().map(|key| match key {
        Named(name) => word(name),
        Sign(sign) => (*sign).into(),
    });
    let names: Vec<SharedString> = names.collect();
    let can_give = names.iter().any(can_break);
    let chips = names.into_iter().enumerate().flat_map(|(i, name)| {
        let plus = (i > 0).then(|| text("+", 13.5, 18.0, 400.0, t.ink_dim).flex_none().mx(tw(2.0)));
        let chip = giving(name, t.ink)
            .text_center()
            .rounded(css(6.0))
            .bg(Hsla::from(t.accent).opacity(0.75))
            .px(tw(2.0))
            .py(tw(1.0));
        plus.into_iter().chain([chip])
    });
    let keys = div().flex().items_center().children(chips);
    div()
        .mb(tw(4.0))
        .w(relative(0.45))
        .flex()
        .items_center()
        .justify_between()
        .p(tw(2.0))
        .child(giving(label, t.ink).opacity(0.75))
        // Keys of one word each leave the label to give way alone.
        .child(if can_give { keys.min_w_0() } else { keys.flex_none() })
}

fn can_break(words: &SharedString) -> bool {
    words.contains(char::is_whitespace)
}

/// Words that go over to a second line where the row is too short for all it holds, as in the longer
/// languages. One word never breaks.
fn giving(words: SharedString, ink: Rgba) -> Div {
    let can_break = can_break(&words);
    let words = text(words, 13.5, 18.0, 400.0, ink);
    if can_break { words.min_w_0().whitespace_normal() } else { words.flex_none() }
}
