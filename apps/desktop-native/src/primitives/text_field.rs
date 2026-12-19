//! A one-line text input as the view's dialogs draw it: `h-9 rounded-lg bg-surface-2 px-3`. Its
//! owner keeps the [`InputState`] and hears of its changes.

use gpui_kit::base::input::{Input, InputEditorStyle, InputState};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;

use crate::css::{css, css_line, tw};
use crate::theme::Tokens;

#[derive(IntoElement)]
pub struct TextField {
    id: ElementId,
    input: Entity<InputState>,
    look: Look,
}

#[derive(Clone, Copy, PartialEq)]
enum Look {
    /// Of a dialog.
    Plain,
    /// On the page's own colour, taller, its text in the middle.
    Inset,
    /// Of a form: a tall pill whose edge lights up with the keyboard in it.
    Form,
    /// The same, lower, in the words of a dialog.
    Number,
    /// The same, lower and less round, for what a form looks for.
    Search,
    /// Of a dialog that looks for something.
    Query,
    /// What something new is called: larger and rounder, its words in the middle.
    Name,
    /// The same with its words at the left.
    Rename,
    /// Of a page: as of a dialog, in larger words.
    Page,
    /// Of the taste map, in small words: the pill that looks for a song, and an island's name.
    Pill,
    Small,
    /// Of the import from Spotify: the pill for a link, and a title that is changed in its place.
    Link,
    Title,
}

impl TextField {
    pub fn new(id: impl Into<ElementId>, input: &Entity<InputState>) -> Self {
        Self { id: id.into(), input: input.clone(), look: Look::Plain }
    }

    /// `rounded-xl bg-canvas py-4 text-center`, for a field on a panel.
    pub fn inset(mut self) -> Self {
        self.look = Look::Inset;
        self
    }

    /// `rounded-3xl border-[.15rem] border-surface-2 bg-surface-2 px-4 py-3 focus:border-echo`.
    pub fn form(mut self) -> Self {
        self.look = Look::Form;
        self
    }

    /// `rounded-xl border-2 border-transparent bg-surface-2 p-2 focus:border-echo`.
    pub fn search(mut self) -> Self {
        self.look = Look::Search;
        self
    }

    /// `rounded-3xl border-[.15rem] border-surface-2 bg-surface-2 px-4 py-2 focus:border-echo`.
    pub fn number(mut self) -> Self {
        self.look = Look::Number;
        self
    }

    /// `h-10 rounded-md bg-surface-2 px-2`.
    pub fn query(mut self) -> Self {
        self.look = Look::Query;
        self
    }

    /// `rounded-2xl bg-surface-2 px-6 py-3 text-center text-lg`.
    pub fn of_name(mut self) -> Self {
        self.look = Look::Name;
        self
    }

    /// `rounded-2xl bg-surface-2 px-6 py-3 text-lg`.
    pub fn of_playlist(mut self) -> Self {
        self.look = Look::Rename;
        self
    }

    /// `rounded-lg bg-surface-2 px-3 py-1.5`.
    pub fn of_page(mut self) -> Self {
        self.look = Look::Page;
        self
    }

    /// `h-8 rounded-full bg-surface-2 px-4 text-small`.
    pub fn pill(mut self) -> Self {
        self.look = Look::Pill;
        self
    }

    /// `rounded-full bg-surface-2 px-5 py-2.5 text-body`.
    pub fn of_link(mut self) -> Self {
        self.look = Look::Link;
        self
    }

    /// `rounded-lg bg-transparent px-1 text-title font-semibold`, filled while it may be written in.
    pub fn of_title(mut self) -> Self {
        self.look = Look::Title;
        self
    }

    /// `h-7 rounded bg-surface-2 px-2 text-small`.
    pub fn small(mut self) -> Self {
        self.look = Look::Small;
        self
    }
}

/// The colours of what is written, for a field of any look.
pub fn colors(t: &Tokens) -> InputEditorStyle {
    InputEditorStyle {
        foreground: t.ink.into(),
        muted_foreground: t.ink_dim.into(),
        caret: t.ink.into(),
        selection: t.accent_soft.into(),
        ..InputEditorStyle::default()
    }
}

impl RenderOnce for TextField {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let t = cx.global::<Tokens>().clone();
        let is_centred = matches!(self.look, Look::Inset | Look::Name);
        self.input.update(cx, |input, cx| {
            input.set_editor_style(colors(&t));
            input.set_text_align(if is_centred { TextAlign::Center } else { TextAlign::Left }, cx);
        });
        let name = self.id.to_string();
        let is_focused = self.input.read(cx).focus_handle(cx).is_focused(window);
        let none = rgba(0x00000000);
        let edge = if is_focused { t.echo } else { t.surface_2 };
        // Height, radius, inner space at the sides, fill, text, its line and the edge.
        let (height, radius, side, fill, size, line, border) = match self.look {
            Look::Plain => (css(36.0), 8.0, 3.0, t.surface_2, 13.5, px(16.0), 0.0),
            Look::Query => (css(40.0), 6.0, 2.0, t.surface_2, 13.5, css_line(18.0), 0.0),
            Look::Page => (css(36.0), 8.0, 3.0, t.surface_2, 16.0, css_line(24.0), 0.0),
            Look::Pill => (css(32.0), 16.0, 4.0, t.surface_2, 12.0, css_line(16.0), 0.0),
            Look::Small => (css(28.0), 4.0, 2.0, t.surface_2, 12.0, css_line(16.0), 0.0),
            Look::Link => (css(38.0), 19.0, 5.0, t.surface_2, 13.5, css_line(18.0), 0.0),
            Look::Title => {
                (css_line(26.0), 8.0, 1.0, if is_focused { t.surface_2 } else { none }, 20.0, css_line(26.0), 0.0)
            }
            Look::Name | Look::Rename => {
                (tw(3.0) * 2.0 + css_line(28.0), 16.0, 6.0, t.surface_2, 18.0, css_line(28.0), 0.0)
            }
            Look::Inset => (css(62.0), 12.0, 3.0, t.canvas, 16.0, px(16.0), 0.0),
            Look::Form => (tw(3.0) * 2.0 + css_line(24.0) + px(4.0), 24.0, 4.0, t.surface_2, 16.0, css_line(24.0), 2.0),
            Look::Number => {
                (tw(2.0) * 2.0 + css_line(18.0) + px(4.0), 24.0, 4.0, t.surface_2, 13.5, css_line(18.0), 2.0)
            }
            Look::Search => {
                (tw(2.0) * 2.0 + css_line(24.0) + px(2.0), 12.0, 2.0, t.surface_2, 16.0, css_line(24.0), 1.0)
            }
        };
        div()
            .id(self.id)
            .debug_selector(|| name)
            .w_full()
            .h(height)
            .flex()
            .items_center()
            .px(tw(side))
            .border(px(border))
            .border_color(edge)
            .rounded(css(radius))
            .bg(fill)
            .cursor(CursorStyle::IBeam)
            .text_size(css(size))
            .line_height(line)
            .text_color(t.ink)
            // The others show the keyboard by the caret alone: `styles.css` takes the outline from all fields.
            .when(is_focused && self.look == Look::Link, |field| {
                let ring = div().absolute().inset(css(-2.0)).rounded(css(radius + 2.0)).border(css(2.0));
                field.relative().child(ring.border_color(t.accent))
            })
            .when(self.look == Look::Title, |field| {
                field.font_weight(FontWeight::SEMIBOLD).hover(move |field| field.bg(t.surface_2))
            })
            .child(Input::new(&self.input))
    }
}
