//! `OpenLinkConfirmPrompt.tsx`: a page is about to open in the browser.

use gpui_kit::*;
use nemora_i18n::{Component, Options, Own, Piece};

use super::confirm::buttons;
use crate::css::tw;
use crate::layers::{Prompt, Prompts};
use crate::parts::Parts;
use crate::primitives::{Button, Checkbox, Rich, Variant, icon, text};
use crate::theme::Tokens;
use crate::words::Words;

/// Opens the address in the browser, after a question unless the user wants none.
pub fn open(url: &str, title: impl Into<SharedString>, parts: &Parts, window: &mut Window, cx: &mut App) {
    if parts.deck.read(cx).bar().preferences.opens_links_at_once {
        return browse(url, cx);
    }
    Prompts::show(prompt(url, title, parts, cx), window, cx);
}

/// Addresses come from the internet too: nothing but a page is opened.
fn browse(url: &str, cx: &App) {
    if url.starts_with("https://") || url.starts_with("http://") {
        cx.open_url(url);
    } else {
        log::warn!("not a page's address: {url}");
    }
}

pub fn prompt(url: &str, title: impl Into<SharedString>, parts: &Parts, cx: &mut App) -> Prompt {
    let (url, title) = (url.to_owned(), title.into());
    let view = cx.new(|_| OpenLink { url, title, parts: parts.clone(), is_last: false });
    Prompt::new(move |_, _| view.clone())
}

struct OpenLink {
    url: String,
    title: SharedString,
    parts: Parts,
    /// The user wants no such question again.
    is_last: bool,
}

impl Render for OpenLink {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (t, words) = (cx.global::<Tokens>(), cx.global::<Words>());
        let span = [Component { name: "span", own: Own::Text }, Component { name: "br", own: Own::Nothing }];
        let pieces = words.catalog().trans("openLinkConfirmPrompt.description", &Options::new(), Some(&span));
        let description = pieces.iter().fold(Rich::new("link-text", 13.5, 18.0), |rich, piece| match piece {
            Piece::Text(said) => rich.plain(said),
            Piece::Component { name, .. } if name == "span" => rich.echo(&format!("'{}'", self.url)),
            _ => rich.plain("\n"),
        });
        div()
            .child(
                div()
                    .flex()
                    .items_center()
                    .mb(tw(4.0))
                    .child(div().mr(tw(2.0)).child(icon("link", 36.0, false, t.ink)))
                    .child(text(self.title.clone(), 20.0, 26.0, 600.0, t.ink).whitespace_normal().min_w_0()),
            )
            .child(description)
            .child(
                div().mt(tw(4.0)).ml(tw(2.0)).flex().child(
                    Checkbox::new("link-last", self.is_last)
                        .label(words.t("openLinkConfirmPrompt.doNotVerifyLink"))
                        .on_change(cx.listener(|prompt, is_last, _, cx| {
                            prompt.is_last = *is_last;
                            cx.notify();
                        })),
                ),
            )
            .child(
                buttons()
                    .mt(tw(12.0))
                    .child(
                        Button::new("link-cancel")
                            .label(words.t("common.cancel"))
                            .wide(160.0)
                            .on_click(|_, window, cx| Prompts::dismiss(window, cx)),
                    )
                    .child(
                        Button::new("link-open")
                            .label(words.t("openLinkConfirmPrompt.openLink"))
                            .variant(Variant::Primary)
                            .wide(160.0)
                            .on_click(cx.listener(|prompt, _, window, cx| {
                                if prompt.is_last
                                    && let Some(live) = prompt.parts.live(cx)
                                {
                                    live.prefer("doNotVerifyWhenOpeningLinks", true);
                                }
                                browse(&prompt.url, cx);
                                Prompts::dismiss(window, cx);
                            })),
                    ),
            )
    }
}
