//! `UnsupportedFileMessagePrompt.tsx`: a file Nemora does not read was dropped on the window.

use gpui_kit::*;
use nemora_core::scan::SUPPORTED_EXTENSIONS;
use nemora_i18n::{Component, Options, Own, Piece};

use super::confirm::buttons;
use crate::css::tw;
use crate::layers::{Prompt, Prompts};
use crate::primitives::{Button, Rich, Variant, text};
use crate::theme::Tokens;
use crate::words::Words;

/// The prompt for the file at this path; its type is what follows the last dot, as in the web build.
pub fn prompt(path: &str) -> Prompt {
    let kind = path.rsplit('.').next().unwrap_or(path).to_owned();
    Prompt::new(move |_, cx| {
        let (t, words) = (cx.global::<Tokens>(), cx.global::<Words>());
        let parts = [
            Component { name: "span", own: Own::Nothing },
            Component { name: "div", own: Own::Nothing },
            Component { name: "br", own: Own::Nothing },
        ];
        let pieces = words.catalog().trans("unsupportedFileMessagePrompt.description", &Options::new(), Some(&parts));
        // The words up to the list of formats are one paragraph; the list is a block of its own. A
        // line begins without the space that follows the break, as HTML lays it out.
        let mut is_line_start = false;
        let description = pieces.iter().fold(Rich::new("unsupported-text", 13.5, 18.0), |rich, piece| match piece {
            Piece::Text(said) => {
                let said = if std::mem::take(&mut is_line_start) { said.trim_start() } else { said.as_str() };
                rich.plain(said)
            }
            Piece::Component { name, .. } if name == "span" => rich.underlined(&kind),
            Piece::Component { name, .. } if name == "br" => {
                is_line_start = true;
                rich.plain("\n")
            }
            _ => rich,
        });
        let formats = SUPPORTED_EXTENSIONS
            .iter()
            .map(|extension| text(format!("\u{2022} {extension}"), 13.5, 18.0, 400.0, t.ink).mx(tw(2.0)));
        let ok = Button::new("unsupported-ok")
            .label(words.t("common.ok"))
            .variant(Variant::Primary)
            .wide(160.0)
            .on_click(|_, window, cx| Prompts::dismiss(window, cx));
        div()
            .child(text(words.t("unsupportedFileMessagePrompt.title"), 20.0, 26.0, 600.0, t.ink).mb(tw(4.0)))
            .child(description)
            .child(div().mt(tw(1.0)).flex().flex_wrap().children(formats))
            .child(buttons().mt(tw(12.0)).child(ok))
    })
}
