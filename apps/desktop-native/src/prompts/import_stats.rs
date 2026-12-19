//! `StatsPage/ImportStatsPrompt.tsx`: the statistics of another install are read in, and what came of
//! it is told. There is no choice between adding the numbers and taking the larger ones, as there was
//! in 1.x: the core knows each device's days apart and never counts one twice.

use std::path::{Path, PathBuf};

use gpui_kit::*;
use nemora_app::json::Json;
use nemora_core::transfer::TransferReport;
use nemora_i18n::{Options, Value};
use nemora_shell::Host;
use nemora_shell::commands::{StatsMerged, stats_merge};
use nemora_shell::native::Native;

use super::confirm::{body, buttons, title};
use crate::css::{css, tw};
use crate::layers::{Prompt, Prompts};
use crate::parts::Parts;
use crate::playlists::{ask_file, notice};
use crate::primitives::{Button, Variant, text};
use crate::shell::Size;
use crate::theme::Tokens;
use crate::words::Words;

const EXPORTS: (&str, &str) = ("Nemora stats export", "*.json");

enum Stage {
    Importing,
    Done(Box<StatsMerged>),
    Failed(String),
}

struct ImportStats(Stage);

/// Asks for the file and reads it in; nothing happens when the user does not say.
pub fn ask(parts: &Parts, window: &mut Window, cx: &mut App) {
    let (asked, parts) = (ask_file(&[EXPORTS], cx), parts.clone());
    window
        .spawn(cx, async move |cx| {
            let Some(file) = asked.await else { return };
            let _ = cx.update(|window, cx| import(file, &parts, window, cx));
        })
        .detach();
}

/// Reads the file in under a dialog that says how it goes. Closing the dialog does not stop it.
pub fn import(file: PathBuf, parts: &Parts, window: &mut Window, cx: &mut App) {
    if parts.live(cx).is_none() {
        return;
    }
    let view = cx.new(|_| ImportStats(Stage::Importing));
    let shown = view.downgrade();
    parts.work(
        "import statistics",
        cx,
        move |host| merge(host, &file),
        move |merged, parts, cx| {
            if let Ok(merged) = &merged {
                follow(merged, parts, cx);
            }
            let _ = shown.update(cx, |prompt, cx| {
                prompt.0 = match merged {
                    Ok(merged) => Stage::Done(Box::new(merged)),
                    Err(why) => Stage::Failed(why),
                };
                cx.notify();
            });
        },
    );
    Prompts::show(Prompt::new(move |_, _| view.clone()), window, cx);
}

fn merge(host: &Native, file: &Path) -> Result<StatsMerged, String> {
    let text = std::fs::read_to_string(file).map_err(|error| error.to_string())?;
    stats_merge(host.clone(), host.app(), &text).map_err(|error| error.to_string())
}

/// Smart Shuffle goes on as strongly as it did there, and the user hears what has come in.
fn follow(merged: &StatsMerged, parts: &Parts, cx: &mut App) {
    let words = cx.global::<Words>();
    let mut said = vec![notice("statsImportSuccess", matched(&merged.report, words)).icon("upload")];
    let preferences = merged.preferences.as_ref();
    if let Some(part) = preferences.and_then(|preferences| preferences["tierShuffleIntensity"].as_f64()) {
        let percent = Options::new().with("value", Value::Number((part * 100.0).round()));
        said.push(
            notice("statsImportPreferences", words.with("statsImport.preferencesApplied", &percent)).icon("auto_fix"),
        );
        if let Some(live) = parts.live(cx) {
            live.set("preferences", "tierShuffleIntensity", Json::Number(part));
        }
    }
    for notice in said {
        parts.tell(notice, cx);
    }
}

fn matched(report: &TransferReport, words: &Words) -> SharedString {
    words.count("statsImport.reportMatched", report.matched)
}

impl Render for ImportStats {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (t, words) = (cx.global::<Tokens>(), cx.global::<Words>());
        let content = div().child(title(words.t("statsImport.title"), t));
        let content =
            match &self.0 {
                Stage::Importing => {
                    let importing = text(words.t("statsImport.importing"), 18.0, 28.0, 400.0, t.ink);
                    return content.child(importing.my(tw(8.0)).text_center());
                }
                Stage::Failed(why) if why.is_empty() => content.child(body(words.t("statsImport.failed"), t)),
                Stage::Failed(why) => content.child(body(why.clone().into(), t)),
                Stage::Done(merged) => content
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .pl(tw(4.0))
                            .children(report(&merged.report, words).map(|line| point(line, t))),
                    )
                    .children(merged.note().map(|note| {
                        text(note, 12.0, 16.0, 400.0, t.ink_dim).whitespace_normal().mt(tw(2.0)).pl(tw(4.0))
                    })),
            };
        let close = Button::new("import-stats-close")
            .label(words.t("eloDuels.close"))
            .label_size(if Size::of(window).is_tight() { 16.0 } else { 14.0 })
            .variant(Variant::Primary)
            .sides(32.0)
            .on_click(|_, window, cx| Prompts::dismiss(window, cx));
        content.child(buttons().mt(tw(6.0)).child(close))
    }
}

fn report(report: &TransferReport, words: &Words) -> impl Iterator<Item = SharedString> {
    let count = |key: &str, count: usize| words.count(&format!("statsImport.{key}"), count);
    [
        Some(matched(report, words)),
        Some(count("reportUnmatched", report.pending)),
        Some(count("reportMerged", report.listening_days)),
        report.elo_merged.then(|| words.t("statsImport.reportElo")),
        Some(count("reportPlaylists", report.playlists)),
        Some(count("reportTierlists", report.tierlists)),
    ]
    .into_iter()
    .flatten()
}

/// A line of a list.
fn point(words: SharedString, t: &Tokens) -> Div {
    div()
        .flex()
        .items_center()
        .gap(tw(2.0))
        .child(div().flex_none().size(css(5.0)).rounded_full().bg(t.echo))
        .child(body(words, t))
}
