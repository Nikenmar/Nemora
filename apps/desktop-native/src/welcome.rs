//! `ui/LibraryWelcome.tsx`: what stands where the songs will be, before there are any.

use gpui_kit::*;

use crate::css::{css, tw};
use crate::parts::Parts;
use crate::primitives::{Button, Size, Variant, text, tracked};
use crate::prompts::add_folders;
use crate::theme::Tokens;
use crate::words::Words;

#[derive(IntoElement)]
pub struct Welcome {
    parts: Parts,
}

impl Welcome {
    pub fn new(parts: &Parts) -> Self {
        Self { parts: parts.clone() }
    }
}

impl RenderOnce for Welcome {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let (t, words) = (cx.global::<Tokens>(), cx.global::<Words>());
        div()
            .size_full()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .child(tracked(text(words.t("homePage.empty"), 40.0, 44.0, 650.0, t.ink), -0.04))
            .child(text(words.t("homePage.emptyHint"), 15.0, 20.0, 400.0, t.ink_dim).mt(tw(3.0)).max_w(css(416.0)))
            .child(
                div().mt(tw(6.0)).child(
                    Button::new("welcome-add")
                        .label(words.t("foldersPage.addFolder"))
                        .icon("create_new_folder")
                        .variant(Variant::Primary)
                        .size(Size::Large)
                        .on_click(move |_, window, cx| add_folders::show(&self.parts, window, cx)),
                ),
            )
    }
}
