//! `StorageSettings.tsx`: how much of the drive Nemora takes, once the user has asked for it. Its
//! library is one database, so it is one part here too: 3.0.5 still listed songs, artists and the like,
//! each with nothing in it. The bar is of what Nemora takes: 3.0.5 drew the whole drive, where the files
//! of all other programs, called the application's, left nothing of Nemora to see.

use gpui_kit::*;
use nemora_core::time::{now_ms, parse_iso_ms};
use nemora_i18n::Options;
use nemora_shell::Host;
use nemora_shell::appdata::storage_usage;
use nemora_shell::native::Native;
use serde_json::Value;

use super::Saved;
use crate::css::{css, css_line, tw};
use crate::layers::Tip;
use crate::primitives::link::link;
use crate::primitives::{Button, icon, tabular, text};
use crate::system::journal;
use crate::theme::Tokens;
use crate::words::Words;

/// Whether the drive is being measured, or could not be.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Measure {
    #[default]
    Still,
    Running,
    Failed,
}

/// A part of what Nemora takes: its words, its colour (`oklch(0.7 0.12 h)`) and its size in bytes.
struct Part {
    words: &'static str,
    color: u32,
    size: f64,
}

/// What was measured, as it is kept in the user data.
struct Measured {
    /// Nemora and all it keeps.
    ours: f64,
    drive: f64,
    free: f64,
    /// Together they are all of it; those with nothing in them are left out.
    parts: Vec<Part>,
    at_ms: Option<i64>,
}

impl Measured {
    fn of(kept: &Value) -> Option<Self> {
        let size = |path: &str| kept.pointer(path).and_then(Value::as_f64).unwrap_or_default();
        let part = |words, color, size| Part { words, color, size };
        let ours = size("/totalSize");
        let mut parts = vec![
            part("settingsPage.internalAppFiles", 0x37acd9, size("/appFolderSize")),
            part("settingsPage.artworkCache", 0x9b92e5, size("/appDataSizes/artworkCacheSize")),
            part("privacySettings.online.artistPictures.name", 0xdd8364, size("/appDataSizes/onlinePicturesSize")),
            part("settingsPage.storageUseForLibraryData", 0xd57eac, size("/appDataSizes/librarySize")),
            part("settingsPage.backups", 0xc1983a, size("/appDataSizes/backupsSize")),
            part("settingsPage.appLogs", 0x3fb690, size("/appDataSizes/logSize")),
        ];
        // The browser that reads Spotify, the taste map and the like; and what 3.1.0 did not measure apart.
        let named: f64 = parts.iter().map(|part| part.size).sum();
        parts.push(part("settingsPage.otherAppFiles", 0x6ea0e8, ours - named));
        parts.retain(|part| part.size > 0.0);
        (ours > 0.0).then(|| Self {
            ours,
            drive: size("/rootSizes/size"),
            free: size("/rootSizes/freeSpace"),
            parts,
            at_ms: kept["generatedDate"].as_str().and_then(parse_iso_ms),
        })
    }
}

impl Saved {
    fn measure_storage(&mut self, cx: &mut Context<Self>) {
        let Some(live) = self.parts().live(cx).filter(|_| self.measure != Measure::Running) else { return };
        let measured = live.work("the storage used", cx, |host: &Native| storage_usage(journal::folder(), host.app()));
        self.measure = Measure::Running;
        cx.notify();
        cx.spawn(async move |saved, cx| {
            let measured = measured.await;
            let _ = saved.update(cx, |saved, cx| {
                match measured {
                    Ok(storage) => {
                        saved.measure = Measure::Still;
                        saved.set_user("storageMetrics", storage);
                    }
                    Err(_) => saved.measure = Measure::Failed,
                }
                cx.notify();
            });
        })
        .detach();
    }
}

pub fn body(saved: &Entity<Saved>, window: &mut Window, cx: &mut App) -> Div {
    let (t, words) = (cx.global::<Tokens>().clone(), cx.global::<Words>().clone());
    let about = div()
        .text_size(css(16.0))
        .line_height(css_line(24.0))
        .text_color(t.ink)
        .child(words.t("settingsPage.storageDescription"));
    let measured = Measured::of(saved.read(cx).user("storageMetrics"));
    let shown = match (saved.read(cx).measure, measured) {
        (Measure::Failed, _) => failed(saved, &t, window, cx),
        (_, Some(measured)) => measured_storage(&measured, saved, &t, window, cx),
        (measure, None) => nothing_yet(measure == Measure::Running, saved, &t, cx),
    };
    div().child(about).child(shown)
}

/// Words of a size a person reads.
pub(super) fn size_words(bytes: f64, words: &Words) -> String {
    const UNITS: [&str; 4] = ["KB", "MB", "GB", "TB"];
    if bytes < 1024.0 {
        return words.count("data.byteWithCount", bytes as usize).to_string();
    }
    let (mut size, mut unit) = (bytes, 0);
    for step in 0..UNITS.len() {
        if size < 1024.0 {
            break;
        }
        size /= 1024.0;
        unit = step;
    }
    let size = (size * 10.0).round() / 10.0;
    format!("{size} {}", UNITS[unit])
}

fn measured_storage(measured: &Measured, saved: &Entity<Saved>, t: &Tokens, window: &mut Window, cx: &mut App) -> Div {
    let words = cx.global::<Words>().clone();
    let size = |bytes| size_words(bytes, &words);
    let head = div()
        .flex()
        .justify_between()
        .child(text(words.t("settingsPage.fullStorageSpace"), 14.0, 20.0, 400.0, t.ink_dim))
        .child(tabular(text(size(measured.ours), 14.0, 20.0, 500.0, t.ink)));
    let free = (measured.drive > 0.0).then(|| {
        let (value, total) = (size(measured.free), size(measured.drive));
        let out_of =
            words.with("settingsPage.fullStorageOutOfUsage", &Options::new().text("value", value).text("total", total));
        let said = format!("{}: {out_of}", words.t("settingsPage.freeSpace"));
        text(said, 12.0, 16.0, 400.0, t.ink_faint).mt(tw(2.0))
    });
    let segments = measured.parts.iter().map(|part| {
        div()
            .id(part.words)
            .relative()
            .flex_none()
            .h_full()
            .w(relative((part.size / measured.ours) as f32))
            .opacity(0.75)
            .hover(|s| s.opacity(1.0))
            .bg(rgb(part.color))
            .child(Tip::new(part.words, format!("{}: {}", words.t(part.words), size(part.size))))
    });
    let bar = div()
        .id("storage-bar")
        .debug_selector(|| "storage-bar".into())
        .relative()
        .mt(tw(2.0))
        .flex()
        .h(tw(4.0))
        .overflow_hidden()
        .rounded(css(6.0))
        .bg(t.surface_2)
        .children(segments);
    let legend = measured.parts.iter().map(|part| {
        div()
            .flex()
            .flex_none()
            .items_center()
            .mb(tw(4.0))
            .mr(tw(8.0))
            .child(div().flex_none().mr(tw(4.0)).size(tw(4.0)).rounded_full().bg(rgb(part.color)))
            .child(text(format!("{}:", words.t(part.words)), 16.0, 24.0, 400.0, t.ink))
            .child(tabular(text(size(part.size), 16.0, 24.0, 500.0, t.ink)).ml(tw(2.0)))
    });
    let when =
        measured.at_ms.map(|at| format!("{} {}", words.t("settingsPage.generated"), words.elapsed(at, now_ms())));
    let footer = div()
        .flex()
        .items_center()
        .justify_center()
        .py(tw(4.0))
        .opacity(0.5)
        .children(when.map(|when| text(when, 12.0, 16.0, 400.0, t.ink)))
        .child(text("\u{2022}", 12.0, 16.0, 400.0, t.ink).mx(tw(2.0)))
        .child(again(saved, t, window, cx));
    div()
        .child(div().mx_auto().mt(tw(6.0)).w(relative(0.8)).child(head).child(bar).children(free))
        .child(div().mt(tw(10.0)).flex().flex_wrap().items_center().justify_center().px(tw(8.0)).children(legend))
        .child(footer)
}

/// The words that measure anew.
fn again(saved: &Entity<Saved>, t: &Tokens, window: &mut Window, cx: &mut App) -> Stateful<Div> {
    let is_running = saved.read(cx).measure == Measure::Running;
    let words = cx.global::<Words>().t(match is_running {
        true => "common.loading",
        false => "settingsPage.generateStorageMetricsAgain",
    });
    let saved = saved.clone();
    let act = move |_: &mut Window, cx: &mut App| saved.update(cx, |saved, cx| saved.measure_storage(cx));
    link("measure-again", text(words, 12.0, 16.0, 500.0, t.ink), act, window, cx)
}

fn nothing_yet(is_running: bool, saved: &Entity<Saved>, t: &Tokens, cx: &App) -> Div {
    let words = cx.global::<Words>();
    let saved = saved.clone();
    let measure = Button::new("measure-storage")
        .label(words.t("settingsPage.generateStorageMetrics"))
        .icon("hourglass_empty")
        .disabled(is_running)
        .pending(is_running)
        .on_click(move |_, _, cx| saved.update(cx, |saved, cx| saved.measure_storage(cx)));
    let warning = text(words.t("settingsPage.storageMetricsGenerationDisclaimer"), 14.0, 20.0, 300.0, t.ink)
        .whitespace_normal()
        .text_center();
    div()
        .flex()
        .flex_col()
        .items_center()
        .pt(tw(12.0))
        .child(icon("hard_drive", 36.0, false, t.ink).mr(tw(2.0)).opacity(0.5))
        .child(
            text(words.t("settingsPage.generateStorageMetricsAgain"), 16.0, 24.0, 400.0, t.ink)
                .mt(tw(4.0))
                .opacity(0.5),
        )
        .child(warning.mt(tw(1.0)).px(tw(8.0)).opacity(0.5))
        .child(div().mt(tw(4.0)).child(measure))
}

fn failed(saved: &Entity<Saved>, t: &Tokens, window: &mut Window, cx: &mut App) -> Div {
    let words = cx.global::<Words>().t("settingsPage.storageMetricsGenerationError");
    div()
        .flex()
        .flex_col()
        .items_center()
        .pt(tw(12.0))
        .opacity(0.5)
        .child(icon("running_with_errors", 36.0, false, t.ink))
        .child(text(words, 16.0, 24.0, 400.0, t.ink).mt(tw(4.0)))
        .child(div().mt(tw(4.0)).child(again(saved, t, window, cx)))
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::{Measured, size_words};
    use crate::words::Words;

    #[test]
    fn the_parts_are_all_that_nemora_takes_and_nothing_else() {
        let mut kept = json!({
            "rootSizes": { "size": 1_000_000.0, "freeSpace": 100_000.0 },
            "appFolderSize": 600.0,
            "appDataSizes": { "artworkCacheSize": 100.0, "logSize": 0.0, "librarySize": 50.0 },
            "totalSize": 1000.0,
        });
        let of = |kept: &Value| {
            let parts = Measured::of(kept).unwrap().parts;
            parts.into_iter().map(|part| (part.words.rsplit('.').next().unwrap(), part.size)).collect::<Vec<_>>()
        };
        // As 3.1.0 measured it.
        let library = ("storageUseForLibraryData", 50.0);
        let (app, covers) = (("internalAppFiles", 600.0), ("artworkCache", 100.0));
        assert_eq!(of(&kept), [app, covers, library, ("otherAppFiles", 250.0)]);
        kept["appDataSizes"]["onlinePicturesSize"] = json!(150.0);
        kept["appDataSizes"]["backupsSize"] = json!(100.0);
        assert_eq!(of(&kept), [app, covers, ("name", 150.0), library, ("backups", 100.0)]);
        assert!(Measured::of(&json!({})).is_none());
    }

    #[test]
    fn a_size_is_worded_as_a_person_reads_it() {
        let words = Words::saved(Some("en"));
        let of = |bytes: f64| size_words(bytes, &words);
        assert_eq!(of(0.0), "0 bytes");
        assert_eq!(of(1536.0), "1.5 KB");
        assert_eq!(of(62.0 * 1024.0 * 1024.0), "62 MB");
        assert_eq!(of(49.139 * 1024.0 * 1024.0), "49.1 MB");
        assert_eq!(of(1.5 * 1024f64.powi(3)), "1.5 GB");
        assert_eq!(of(2.0 * 1024f64.powi(4)), "2 TB");
    }
}
