//! The dialogs of the lyrics editor: how it is used (`LyricsEditorHelpPrompt.tsx`), the text it
//! keeps (`LyricsEditorSavePrompt.tsx`) and how it writes times (`LyricsEditorSettingsPrompt.tsx`).

use std::path::PathBuf;

use gpui_kit::base::input::{InputEvent, InputState};

use gpui_kit::*;
use nemora_app::json::{Json, number_to_string};
use nemora_i18n::{Component, Options, Own, Piece};

use super::{open_link, shortcuts};
use crate::css::{css, css_line, tw};
use crate::data::LyricsTiming;
use crate::layers::{Prompt, Prompts};
use crate::parts::Parts;
use crate::playlists::notice;
use crate::primitives::scrollbar::scrollbar;
use crate::primitives::{Button, Checkbox, Rich, TextField, icon, tabular, text};
use crate::theme::Tokens;
use crate::words::Words;

/// The heading of a dialog, after its icon.
fn title(name: &'static str, words: SharedString, t: &Tokens) -> Div {
    div()
        .mb(tw(4.0))
        .flex()
        .items_center()
        .child(div().mr(tw(2.0)).child(icon(name, 36.0, false, t.ink)))
        .child(text(words, 20.0, 26.0, 600.0, t.ink).whitespace_normal().min_w_0())
}

/// How the editor is used. `is_first`: it opened by itself, and can be told not to.
pub fn help(is_first: bool, parts: &Parts) -> Prompt {
    let parts = parts.clone();
    Prompt::new(move |_, cx| {
        let (t, words) = (cx.global::<Tokens>(), cx.global::<Words>());
        let word = |key: &str| words.t(&format!("lyricsEditorHelpPrompt.{key}"));
        let hide = is_first.then(|| {
            let parts = parts.clone();
            Checkbox::new("editor-help-hide", parts.deck.read(cx).bar().preferences.skips_editor_help)
                .label(words.t("common.doNotShowThisMessageAgain"))
                .on_change(move |is_on, _, cx| {
                    if let Some(live) = parts.live(cx) {
                        live.prefer("doNotShowHelpPageOnLyricsEditorStartUp", *is_on);
                    }
                })
        });
        let head = div()
            .mb(tw(4.0))
            .flex()
            .items_center()
            .justify_between()
            .child(
                div()
                    .min_w_0()
                    .flex()
                    .items_center()
                    .child(div().mr(tw(2.0)).child(icon("help", 24.0, false, t.ink_dim)))
                    .child(text(word("title"), 20.0, 26.0, 600.0, t.ink).whitespace_normal()),
            )
            .children(hide.map(|hide| div().mt(tw(4.0)).mb(tw(8.0)).child(hide)));
        let part = |heading: &str, body: Vec<Div>| {
            div()
                .relative()
                .flex()
                .flex_col()
                .child(bullet(t))
                .child(text(word(heading), 20.0, 28.0, 500.0, t.ink).whitespace_normal())
                .child(div().mb(tw(6.0)).py(tw(2.0)).pl(tw(4.0)).children(body))
        };
        let steps = |key: &str| {
            let marks = ["ol", "li", "ShortcutButton"].map(|name| Component { name, own: Own::Nothing });
            let pieces = words.catalog().trans(&format!("lyricsEditorHelpPrompt.{key}"), &Options::new(), Some(&marks));
            items(&pieces).into_iter().enumerate().map(|(at, step)| numbered(at + 1, step, t)).collect::<Vec<_>>()
        };
        let shortcuts = {
            let marks = [Component { name: "Button", own: Own::Nothing }];
            let pieces =
                words.catalog().trans("lyricsEditorHelpPrompt.subTitle2Message", &Options::new(), Some(&marks));
            let line = pieces.iter().fold(div().flex().flex_wrap().items_center(), |line, piece| match piece {
                // On the line of the bigger words beside it.
                Piece::Text(said) => {
                    line.children(words_of(said, t).into_iter().map(|word| word.relative().top(css(0.65))))
                }
                piece => line.child(
                    div()
                        .id("editor-help-shortcuts")
                        .debug_selector(|| "editor-help-shortcuts".into())
                        .h(tw(8.0))
                        .flex()
                        .items_center()
                        .rounded_full()
                        .bg(t.surface_2)
                        .cursor_pointer()
                        .on_click(|_, window, cx| Prompts::show(shortcuts::prompt(), window, cx))
                        .child(text(said_by(piece), 16.0, 20.0, 500.0, t.echo)),
                ),
            });
            vec![line]
        };
        div().child(head).child(
            div()
                .pl(tw(8.0))
                .child(part("subTitle1", steps("subTitle1Message")))
                .child(part("subTitle2", shortcuts))
                .child(part("subTitle3", steps("subTitle3Message")))
                .child(part("subTitle4", steps("subTitle3Message"))),
        )
    })
}

/// The mark of a list without numbers, beside the first line of what it stands at.
fn bullet(t: &Tokens) -> Div {
    div().absolute().left(css(-15.6)).top(css(13.6)).size(css(5.0)).rounded_full().bg(t.ink)
}

/// The steps of a text marked as a list.
fn items(pieces: &[Piece]) -> Vec<&[Piece]> {
    let mut items = Vec::new();
    for piece in pieces {
        if let Piece::Component { name, children: Some(children) } | Piece::Element { name, children: Some(children) } =
            piece
        {
            if name == "li" {
                items.push(children.as_slice());
            } else {
                items.extend(self::items(children));
            }
        }
    }
    items
}

/// What is written in a piece, without its looks.
fn said_by(piece: &Piece) -> String {
    match piece {
        Piece::Text(said) => said.clone(),
        Piece::Component { children, .. } | Piece::Element { children, .. } => {
            children.iter().flatten().map(said_by).collect()
        }
    }
}

/// A step with its number outside; the names of keys and buttons in it are chips.
fn numbered(number: usize, step: &[Piece], t: &Tokens) -> Div {
    let has_chips = step.iter().any(|piece| !matches!(piece, Piece::Text(_)));
    let words = if has_chips {
        // Chips stand among the words, so the line is broken here between pieces of its own.
        step.iter().fold(div().flex().flex_wrap(), |line, piece| match piece {
            Piece::Text(said) => line.children(words_of(said, t)),
            piece => line.child(chip(said_by(piece), t)),
        })
    } else {
        text(step.iter().map(said_by).collect::<String>(), 13.5, 18.0, 400.0, t.ink).whitespace_normal()
    };
    div()
        .relative()
        .ml(tw(4.0))
        .mb(tw(2.0))
        .child(
            tabular(text(format!("{number}."), 13.5, 18.0, 400.0, t.ink)).absolute().top_0().right_full().mr(css(2.85)),
        )
        .child(words)
}

/// `ShortcutButton`, as it stands in a line of text: its fill is taller than the line.
fn chip(words: String, t: &Tokens) -> Div {
    let fill = div()
        .absolute()
        .left_0()
        .w_full()
        .top(css(-4.0))
        .h(css(24.83))
        .rounded(css(6.0))
        .bg(Hsla::from(t.accent).opacity(0.75));
    div().relative().px(tw(2.0)).mr(tw(1.0)).child(fill).child(text(words, 13.5, 18.0, 400.0, t.ink))
}

/// The pieces a text may be broken between: its words with the spaces after them, and every sign of
/// a writing without spaces.
fn breaks(said: &str) -> Vec<String> {
    let mut pieces: Vec<String> = Vec::new();
    let mut is_over = true;
    for sign in said.chars() {
        let is_wide = matches!(sign, '\u{2e80}'..='\u{9fff}' | '\u{f900}'..='\u{faff}' | '\u{ff00}'..='\u{ffef}');
        match pieces.last_mut() {
            // A sign that ends a phrase does not begin a line.
            Some(piece) if !is_over || matches!(sign, '、' | '。' | '」' | '，' | ' ') => piece.push(sign),
            _ => pieces.push(sign.to_string()),
        }
        is_over = sign == ' ' || is_wide;
    }
    pieces
}

fn words_of(said: &str, t: &Tokens) -> Vec<Div> {
    // GPUI keeps a space at the end of a box only as one that does not break.
    breaks(said).into_iter().map(|piece| text(piece.replace(' ', "\u{a0}"), 13.5, 18.0, 400.0, t.ink)).collect()
}

/// The text to keep as the lyrics of the song in `path`.
pub fn save(lyrics: String, path: PathBuf, parts: &Parts) -> Prompt {
    let (lyrics, parts) = (SharedString::from(lyrics), parts.clone());
    let scroll = ScrollHandle::new();
    Prompt::new(move |window, cx| {
        let (t, words) = (cx.global::<Tokens>(), cx.global::<Words>());
        let word = |key: &str| words.t(&format!("lyricsEditorSavePrompt.{key}"));
        let copied = lyrics.to_string();
        let copy = move |_: &ClickEvent, _: &mut Window, cx: &mut App| {
            cx.write_to_clipboard(ClipboardItem::new_string(copied.clone()));
        };
        let (kept, file, owner) = (lyrics.to_string(), path.clone(), parts.clone());
        let save = move |_: &ClickEvent, window: &mut Window, cx: &mut App| {
            let Some(live) = owner.live(cx) else { return };
            let saved = live.save_lyrics(kept.clone(), &file, cx);
            let window = window.window_handle();
            owner.after(saved, cx, move |is_saved, parts, cx| {
                if !is_saved {
                    return;
                }
                let words = cx.global::<Words>().t("lyricsEditorSavePrompt.lyricsUpdateSuccess");
                parts.tell(notice("lyricsUpdateSuccessful", words).icon("check"), cx);
                parts.lyrics.update(cx, |lyrics, cx| lyrics.again(cx));
                let _ = window.update(cx, |_, window, cx| Prompts::dismiss(window, cx));
            });
        };
        let format = {
            let marks = [Component { name: "Hyperlink", own: Own::Nothing }];
            let pieces =
                words.catalog().trans("lyricsEditorSavePrompt.saveLyricsFormatInfo", &Options::new(), Some(&marks));
            let (about, parts) = (word("readAboutLrcFormat"), parts.clone());
            pieces.iter().fold(Rich::new("lrc-about", 12.0, 16.0), |rich, piece| match piece {
                Piece::Text(said) => rich.plain(said),
                piece => {
                    let (about, parts) = (about.clone(), parts.clone());
                    rich.link(&said_by(piece), move |window, cx| {
                        let page = "https://wikipedia.org/wiki/LRC_(file_format)";
                        open_link::open(page, about.clone(), &parts, window, cx);
                    })
                }
            })
        };
        div()
            .flex()
            .flex_col()
            .items_center()
            .child(title("save", word("saveEditedLyrics"), t).w_full())
            .child(
                div()
                    .relative()
                    .w_full()
                    .h((window.viewport_size().height * 0.4).max(css(160.0)))
                    .rounded(css(8.0))
                    .bg(t.surface_2)
                    .child(
                        div()
                            .id("edited-text")
                            .size_full()
                            .overflow_y_scroll()
                            .track_scroll(&scroll)
                            .p(tw(4.0))
                            .text_size(css(13.5))
                            .line_height(css_line(18.0))
                            .child(lyrics.clone()),
                    )
                    .child(scrollbar("edited-text-scrollbar", &scroll, cx)),
            )
            .child(
                div()
                    .mt(tw(6.0))
                    .flex()
                    .justify_center()
                    .gap(tw(4.0))
                    .pr(tw(4.0))
                    .child(Button::new("lyrics-copy").icon("content_copy").label(word("copyLyrics")).on_click(copy))
                    .child(Button::new("lyrics-keep").icon("save").label(word("saveLyricsToSong")).on_click(save)),
            )
            .child(div().mt(tw(2.0)).child(format))
    })
}

struct Configure {
    parts: Parts,
    offset: Entity<InputState>,
}

/// How times are written.
pub fn configure(parts: &Parts, window: &mut Window, cx: &mut App) -> Prompt {
    let LyricsTiming { offset, .. } = parts.deck.read(cx).bar().lyrics_timing;
    let placeholder = cx.global::<Words>().t("lyricsEditorSettingsPrompt.lyricOffsetInput");
    let view = cx.new(|cx| {
        let offset = number_to_string(offset);
        let offset = cx.new(|cx| InputState::new(window, cx).placeholder(placeholder).default_value(offset));
        cx.subscribe(&offset, |prompt: &mut Configure, offset, event: &InputEvent, cx| {
            let InputEvent::Change = event else { return };
            let value = offset.read(cx).value().trim().replace(',', ".");
            let seconds = value.parse::<f64>().ok().filter(|seconds| seconds.is_finite()).unwrap_or(0.0);
            prompt.keep(LyricsTiming::OFFSET, Json::Number(seconds), cx);
        })
        .detach();
        Configure { parts: parts.clone(), offset }
    });
    Prompt::new(move |_, _| view.clone())
}

impl Configure {
    fn keep(&self, key: &'static str, value: Json, cx: &App) {
        if let Some(live) = self.parts.live(cx) {
            live.set(LyricsTiming::SLICE, key, value);
        }
    }
}

impl Render for Configure {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (t, words) = (cx.global::<Tokens>(), cx.global::<Words>());
        let word = |key: &str| words.t(&format!("lyricsEditorSettingsPrompt.{key}"));
        let timing = self.parts.deck.read(cx).bar().lyrics_timing;
        let is_on = timing.moves_neighbours;
        let moves = Checkbox::new("editor-neighbours", is_on)
            .label(word("editNextAndCurrentStartAndEndTagsAutomatically"))
            .on_change(cx.listener(|prompt, is_on, _, cx| {
                prompt.keep(LyricsTiming::MOVES_NEIGHBOURS, Json::Bool(*is_on), cx);
            }));
        let item = |about: &str| {
            let about = text(word(about), 13.5, 18.0, 400.0, t.ink).whitespace_normal();
            div().relative().mb(tw(4.0)).flex().flex_col().child(bullet(t).top(css(6.5))).child(about)
        };
        div().child(title("settings", word("lyricsEditorSettings"), t)).child(
            div()
                .pl(tw(6.0))
                .child(
                    item("editNextAndCurrentStartAndEndTagsAutomaticallyDescription")
                        .child(div().mt(tw(4.0)).ml(tw(2.0)).flex().child(moves)),
                )
                .child(
                    item("lyricOffsetInputDescription").child(
                        div()
                            .mt(tw(2.0))
                            .ml(tw(2.0))
                            .w(css(320.0))
                            .max_w_full()
                            .child(TextField::new("editor-offset", &self.offset).number()),
                    ),
                ),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::breaks;

    #[test]
    fn a_text_is_broken_after_words_and_between_signs_without_spaces() {
        assert_eq!(breaks(" to highlight "), [" ", "to ", "highlight "]);
        assert_eq!(breaks("行を、次へ"), ["行", "を、", "次", "へ"]);
    }
}
