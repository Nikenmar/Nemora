//! `TitleBar/TitleBarSearch.tsx`: the search field of the title bar. Typing opens the Search page
//! and drives it through the page's keyword; on that page the field shows the keyword, elsewhere it
//! is empty.

use gpui_kit::base::input::{Input, InputEvent, InputState};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;

use crate::css::{css, tw};
use crate::navigation::{Navigation, Page};
use crate::primitives::{glyph, icon, text, text_field};
use crate::theme::Tokens;
use crate::words::Words;

pub struct SearchField {
    navigation: Entity<Navigation>,
    input: Entity<InputState>,
}

impl SearchField {
    pub fn new(navigation: Entity<Navigation>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let placeholder = cx.global::<Words>().t("titleBar.searchPlaceholder");
        let input = cx.new(|cx| InputState::new(window, cx).placeholder(placeholder));
        cx.subscribe(&input, |field, input, event, cx| match event {
            InputEvent::Change => {
                let keyword = input.read(cx).value().to_string();
                field.search(keyword, cx);
            }
            InputEvent::Focus => {
                if field.keyword(cx).is_none() {
                    field.navigation.update(cx, |pages, cx| pages.open(Page::Search { keyword: String::new() }, cx));
                }
            }
            InputEvent::Blur | InputEvent::PressEnter { .. } => {}
        })
        .detach();
        cx.observe_in(&navigation, window, |field, _, window, cx| {
            let keyword = field.keyword(cx).unwrap_or_default().to_owned();
            // What is being typed is there already, with its own caret.
            if field.input.read(cx).value().as_ref() != keyword {
                field.input.update(cx, |input, cx| input.set_value(keyword, window, cx));
            }
            cx.notify();
        })
        .detach();
        cx.observe(&input, |_, _, cx| cx.notify()).detach();
        Self { navigation, input }
    }

    /// The Search page's keyword, when that page is open.
    fn keyword<'a>(&self, cx: &'a App) -> Option<&'a str> {
        match self.navigation.read(cx).page() {
            Page::Search { keyword } => Some(keyword),
            _ => None,
        }
    }

    fn search(&self, keyword: String, cx: &mut Context<Self>) {
        let is_open = self.keyword(cx).is_some();
        self.navigation.update(cx, |pages, cx| {
            if is_open {
                pages.replace(Page::Search { keyword }, cx);
            } else if !keyword.is_empty() {
                pages.open(Page::Search { keyword }, cx);
            }
        });
    }

    /// Writes these words in and searches for them, as typing them does.
    pub fn write(&mut self, words: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.input.update(cx, |input, cx| input.set_value(words.to_owned(), window, cx));
        self.search(words.to_owned(), cx);
    }

    /// Takes the keyboard, with what is written there selected (Ctrl+K, Ctrl+F).
    pub fn focus(&self, window: &mut Window, cx: &mut App) {
        self.input.update(cx, |input, cx| {
            input.focus(window, cx);
            input.select_all(window, cx);
        });
    }

    /// Text is being typed here.
    pub fn is_focused(&self, window: &Window, cx: &App) -> bool {
        self.input.focus_handle(cx).is_focused(window)
    }

    fn on_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if event.keystroke.key != "escape" {
            return;
        }
        if self.input.read(cx).value().is_empty() {
            window.blur(cx);
        } else {
            self.search(String::new(), cx);
        }
        cx.stop_propagation();
    }
}

impl Render for SearchField {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = cx.global::<Tokens>().clone();
        let is_focused = self.is_focused(window, cx);
        let is_empty = self.input.read(cx).value().is_empty();
        self.input.update(cx, |input, _| {
            input.set_editor_style(text_field::colors(&t));
        });

        let lit = Hsla::from(t.line).opacity(0.6);
        let (line, ink) = (t.line, t.ink);
        let clear = div()
            .id("search-clear")
            .debug_selector(|| "search-clear".into())
            .flex_none()
            .size(tw(5.0))
            .flex()
            .items_center()
            .justify_center()
            .rounded_full()
            .cursor_pointer()
            .text_color(t.ink_dim)
            .hover(move |s| s.bg(line).text_color(ink))
            .child(glyph("close", 14.0, false))
            .on_click(cx.listener(|field, _, window, cx| {
                cx.stop_propagation();
                field.search(String::new(), cx);
                field.focus(window, cx);
            }));
        let hint = div()
            .flex_none()
            .h(px(18.8))
            .px(tw(1.5))
            .rounded(css(5.0))
            .border_1()
            .border_color(t.line)
            .flex()
            .items_center()
            .child(text("Ctrl K", 10.5, 15.75, 400.0, t.ink_faint));
        div()
            .id("title-search")
            .debug_selector(|| "title-search".into())
            // Takes the mouse from the title bar's drag area, which GPUI would answer first.
            .occlude()
            .w_full()
            .max_w(css(512.0))
            .mx_auto()
            .h(tw(9.0))
            .rounded_full()
            .bg(if is_focused { lit } else { t.surface_2.into() })
            .hover(move |s| s.bg(lit))
            .flex()
            .items_center()
            .gap(tw(2.5))
            .pl(css(14.0))
            .pr(tw(2.0))
            .cursor(CursorStyle::IBeam)
            .on_key_down(cx.listener(Self::on_key))
            .on_click(cx.listener(|field, _, window, cx| {
                if !field.is_focused(window, cx) {
                    field.focus(window, cx);
                }
            }))
            .child(icon("search", 18.0, false, if is_focused { t.ink } else { t.ink_dim }))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_size(css(13.5))
                    // Measured: Chromium centres an input's line as one of height `normal`, the font's
                    // rounded ascent plus descent (12 + 4 px here), whatever `line-height` says.
                    .line_height(px(16.0))
                    .text_color(t.ink)
                    .child(Input::new(&self.input)),
            )
            .when(!is_empty, |d| d.child(clear))
            .when(is_empty && !is_focused, |d| d.child(hint))
    }
}
