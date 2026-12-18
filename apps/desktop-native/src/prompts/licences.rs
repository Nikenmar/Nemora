//! The licences of `AboutSettings.tsx`: Nemora's own, and those of the open source in it.

use std::rc::Rc;

use gpui_kit::*;

use crate::css::{css, tw};
use crate::layers::Prompt;
use crate::primitives::scrollbar::scrollbar;
use crate::primitives::text;
use crate::theme::Tokens;
use crate::words::Words;

/// What the dialog's own frame, its header and the title take of its greatest height.
const FRAME: f32 = 164.0;
/// How many signs fit in a row.
const LONGEST: usize = 88;

/// Nemora's own licence.
pub fn own() -> Prompt {
    Prompt::new(|_, cx| {
        let (t, words) = (cx.global::<Tokens>(), cx.global::<Words>());
        let licence = include_str!("../../../../LICENSE").trim_end().replace('\r', "");
        div()
            .child(title(words.t("settingsPage.appLicense"), t))
            .child(text(licence, 14.0, 20.0, 400.0, t.ink).whitespace_normal().font_family("Consolas").px(tw(4.0)))
    })
    .width(760.0)
}

/// Those of the open source in it, as the native build ships it (`tools/licenses/licenses.mjs
/// --native`): far more than a window shows, so only the rows that are seen are laid out.
pub fn open_source(cx: &mut App) -> Prompt {
    let rows = include_str!("../../open_source_licenses.txt").lines().flat_map(rows).collect();
    let view = cx.new(|_| OpenSource { rows, scroll: UniformListScrollHandle::new() });
    Prompt::new(move |_, _| view.clone())
}

/// A line of the text as rows of no more than [`LONGEST`] signs, cut between its words.
fn rows(line: &str) -> Vec<SharedString> {
    let indent = &line[..line.len() - line.trim_start().len()];
    let mut rows = vec![indent.to_owned()];
    for word in line.split_whitespace() {
        let row = rows.last_mut().expect("there is one from the start");
        if row.trim().is_empty() {
            row.push_str(word);
        } else if row.chars().count() + 1 + word.chars().count() > LONGEST {
            rows.push(format!("{indent}{word}"));
        } else {
            *row += &format!(" {word}");
        }
    }
    rows.into_iter().map(SharedString::from).collect()
}

struct OpenSource {
    rows: Rc<[SharedString]>,
    scroll: UniformListScrollHandle,
}

impl Render for OpenSource {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = cx.global::<Tokens>().clone();
        let (rows, ink) = (self.rows.clone(), t.ink);
        let list = uniform_list("licences", rows.len(), move |seen, _, _| {
            let row = |at: usize| div().h(css(20.0)).child(text(rows[at].clone(), 14.0, 20.0, 400.0, ink));
            seen.map(row).collect()
        });
        div().child(title(cx.global::<Words>().t("settingsPage.openSourceLicenses"), &t)).child(
            div()
                .relative()
                .h(window.viewport_size().height * 0.86 - css(FRAME))
                .pl(tw(4.0))
                .child(list.track_scroll(&self.scroll).size_full())
                .child(scrollbar("licences-scrollbar", &self.scroll, cx)),
        )
    }
}

fn title(words: SharedString, t: &Tokens) -> Div {
    div().mb(tw(4.0)).flex().justify_center().child(text(words, 20.0, 26.0, 600.0, t.ink))
}

#[cfg(test)]
mod tests {
    use super::{LONGEST, rows};

    #[test]
    fn a_long_line_is_cut_between_its_words() {
        assert_eq!(rows(""), [""]);
        assert_eq!(rows("  MIT License"), ["  MIT License"]);
        let long = format!("  {}", "word ".repeat(40));
        let rows = rows(&long);
        assert_eq!(rows.len(), 3);
        assert!(rows.iter().all(|row| row.starts_with("  word") && row.len() <= LONGEST));
    }
}
