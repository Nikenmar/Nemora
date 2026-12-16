//! `ReleaseNotesPrompt.tsx`: what each version brought, read from the notes the application carries.

use std::sync::OnceLock;

use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use nemora_core::time::{now_ms, parse_iso_ms};
use serde::Deserialize;

use crate::css::{css, tw};
use crate::layers::{Prompt, Tip};
use crate::primitives::{text, tracked};
use crate::theme::Tokens;
use crate::words::Words;

/// The version of this build, as the notes name it.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

#[derive(Deserialize)]
struct Changelog {
    versions: Vec<Version>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Version {
    version: String,
    release_date: String,
    notes: Notes,
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct Notes {
    new: Vec<Note>,
    fixed: Vec<Note>,
    removed: Vec<Note>,
    known_issues: Vec<Note>,
    developer_updates: Vec<Note>,
}

#[derive(Deserialize)]
struct Note {
    note: String,
}

impl Version {
    fn released_at(&self) -> Option<i64> {
        parse_iso_ms(&self.release_date)
    }
}

/// Every version, the newest first.
fn versions() -> &'static [Version] {
    static VERSIONS: OnceLock<Vec<Version>> = OnceLock::new();
    VERSIONS.get_or_init(|| {
        let notes: Changelog =
            serde_json::from_str(include_str!("../../../desktop/release-notes.json")).expect("the notes are JSON");
        let mut versions = notes.versions;
        versions.sort_by_key(|version| std::cmp::Reverse(version.released_at()));
        versions
    })
}

/// When this build was released, if the notes tell it.
pub fn released_at() -> Option<i64> {
    versions().iter().find(|version| version.version == VERSION)?.released_at()
}

pub fn prompt() -> Prompt {
    Prompt::new(|_, cx| {
        let (t, words) = (cx.global::<Tokens>(), cx.global::<Words>());
        let versions = versions();
        let newest = versions.first().map(|version| version.version.as_str());
        let last = versions.len().saturating_sub(1);
        let title = text(words.t("releaseNotesPrompt.changelog"), 20.0, 26.0, 600.0, t.ink).mb(tw(2.0));
        div().child(title).children(versions.iter().enumerate().map(|(at, version)| {
            entry(version, newest == Some(&version.version), t, words)
                .pt(tw(6.0))
                .pb(if at == last { tw(2.0) } else { tw(6.0) })
                .when(at != last, |entry| entry.border_b(css(1.0)).border_color(t.line))
        }))
    })
}

fn entry(version: &Version, is_newest: bool, t: &Tokens, words: &Words) -> Div {
    let mark = |key: &str, fill: Rgba, ink: Rgba| {
        div().flex_none().rounded_full().bg(fill).px(tw(2.5)).py(tw(0.5)).child(text(
            words.t(&format!("releaseNotesPrompt.{key}")),
            11.5,
            14.0,
            600.0,
            ink,
        ))
    };
    let mark = match version.version == VERSION {
        true => Some(mark("current", t.accent_soft, t.echo)),
        false => is_newest.then(|| mark("latest", t.surface_2, t.ink_dim)),
    };
    let when = version.released_at().map(|at| {
        let (now, ago) = (now_ms(), |words: SharedString| text(words, 12.0, 16.0, 400.0, t.ink_faint));
        let id = SharedString::from(format!("released-{}", version.version));
        match at <= now {
            true => {
                let day = Tip::new(id.clone(), words.released_on(at));
                div().id(id).relative().ml_auto().child(ago(words.elapsed(at, now))).child(day)
            }
            false => div().id(id).ml_auto().child(ago(words.date(at))),
        }
    });
    let head = div()
        .flex()
        .flex_wrap()
        .items_center()
        .gap_x(tw(3.0))
        .gap_y(tw(1.0))
        .child(text(format!("v{}", version.version), 15.0, 20.0, 600.0, t.ink))
        .children(mark)
        .children(when);
    let notes = &version.notes;
    let parts = [
        ("newFeaturesAndUpdates", &notes.new),
        ("fixesAndImprovements", &notes.fixed),
        ("removed", &notes.removed),
        ("issuesAndBugs", &notes.known_issues),
        ("developerUpdates", &notes.developer_updates),
    ];
    div().child(head).children(
        parts
            .into_iter()
            .filter(|(_, notes)| !notes.is_empty())
            .map(|(title, notes)| part(words.t(&format!("releaseNotesPrompt.{title}")), notes, t)),
    )
}

/// One kind of what a version brought.
fn part(title: SharedString, notes: &[Note], t: &Tokens) -> Div {
    let last = notes.len() - 1;
    let notes = notes.iter().enumerate().map(|(at, note)| {
        div()
            .relative()
            .when(at != last, |line| line.mb(tw(1.0)))
            .child(
                div()
                    .absolute()
                    .top(css(21.94 / 2.0 - 1.9))
                    .left(css(-16.0))
                    .size(css(4.2))
                    .rounded_full()
                    .bg(t.ink_faint),
            )
            .child(text(note.note.clone(), 13.5, 21.94, 400.0, t.ink_dim).whitespace_normal())
    });
    // `tracking-wide` is 0.025em.
    let title = tracked(text(title.to_uppercase(), 12.0, 16.0, 600.0, t.ink_faint), 0.025);
    div().mt(tw(5.0)).child(title.mb(tw(2.0))).child(div().pl(tw(5.0)).children(notes))
}

#[cfg(test)]
mod tests {
    use super::{released_at, versions};

    #[test]
    fn the_notes_are_read_and_know_this_version() {
        let versions = versions();
        assert!(versions.len() > 10);
        assert!(versions.windows(2).all(|pair| pair[0].released_at() >= pair[1].released_at()));
        assert!(versions.iter().all(|version| version.released_at().is_some()));
        assert!(released_at().is_some());
    }
}
