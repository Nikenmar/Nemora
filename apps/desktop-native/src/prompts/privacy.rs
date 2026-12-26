//! `SettingsPage/PrivacyPrompt.tsx`: what Nemora sends over the internet and when, what stays on this
//! computer and when it changes the music files. A new online feature adds its line here.

use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;

use crate::css::{css, tw};
use crate::layers::Prompt;
use crate::primitives::{icon, text};
use crate::shell::Size;
use crate::theme::Tokens;
use crate::words::Words;

/// The groups of `privacySettings`: the key of the title, of the rows, and the rows.
const GROUPS: [(&str, &str, &[&str]); 3] = [
    (
        "onlineTitle",
        "online",
        &[
            "updates",
            "lyrics",
            "pages",
            "artistPictures",
            "tagSearch",
            "translation",
            "autoEq",
            "agents",
            "spotify",
            "discord",
            "sync",
        ],
    ),
    ("localTitle", "local", &["nothingCounted", "obs", "profile"]),
    ("filesTitle", "files", &["tagEditor", "switchVersion", "delete", "chosen"]),
];

pub fn prompt() -> Prompt {
    Prompt::new(|window, cx| content(Size::of(window).is_small(), cx.global(), cx.global())).width(960.0)
}

fn content(is_small: bool, t: &Tokens, words: &Words) -> Div {
    let say = |key: &str| words.t(&format!("privacySettings.{key}"));
    let small = |words, weight, ink| text(words, 12.0, 16.0, weight, ink).whitespace_normal();
    let title = div()
        .mb(tw(2.0))
        .flex()
        .items_center()
        .child(icon("shield", 20.0, false, t.ink).mr(tw(2.0)))
        .child(text(say("title"), 20.0, 26.0, 600.0, t.ink));
    let groups = GROUPS.iter().enumerate().map(|(at, (title, group, rows))| {
        let rows = rows.iter().map(|row| {
            let name = small(say(&format!("{group}.{row}.name")), 500.0, t.ink);
            let what = small(say(&format!("{group}.{row}.what")), 400.0, t.ink_dim);
            match is_small {
                true => div().child(name).child(what),
                false => div().flex().gap(tw(4.0)).child(name.flex_none().w(css(176.0))).child(what.flex_1().min_w_0()),
            }
        });
        div()
            .when(at + 1 < GROUPS.len(), |group| group.mb(tw(5.0)))
            .child(text(say(title), 13.5, 18.0, 500.0, t.ink).mb(tw(2.0)))
            .child(div().flex().flex_col().gap(tw(2.0)).children(rows))
    });
    div().px(tw(2.0)).pb(tw(2.0)).child(title).child(small(say("intro"), 400.0, t.ink_dim).mb(tw(5.0))).children(groups)
}
