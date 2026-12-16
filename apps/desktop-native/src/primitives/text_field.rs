//! A one-line text input as the view's dialogs draw it: `h-9 rounded-lg bg-surface-2 px-3`. Its
//! owner keeps the [`InputState`] and hears of its changes.

use gpui_kit::base::input::{Input, InputEditorStyle, InputState};
use gpui_kit::*;

use crate::css::{css, tw};
use crate::theme::Tokens;

#[derive(IntoElement)]
pub struct TextField {
    id: ElementId,
    input: Entity<InputState>,
    /// On the page's own colour, taller, its text in the middle.
    is_inset: bool,
}

impl TextField {
    pub fn new(id: impl Into<ElementId>, input: &Entity<InputState>) -> Self {
        Self { id: id.into(), input: input.clone(), is_inset: false }
    }

    /// `rounded-xl bg-canvas py-4 text-center`, for a field on a panel.
    pub fn inset(mut self) -> Self {
        self.is_inset = true;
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
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let t = cx.global::<Tokens>().clone();
        let is_inset = self.is_inset;
        self.input.update(cx, |input, cx| {
            input.set_editor_style(colors(&t));
            input.set_text_align(if is_inset { TextAlign::Center } else { TextAlign::Left }, cx);
        });
        let name = self.id.to_string();
        let (height, radius, fill, size) =
            if is_inset { (62.0, 12.0, t.canvas, 16.0) } else { (36.0, 8.0, t.surface_2, 13.5) };
        div()
            .id(self.id)
            .debug_selector(|| name)
            .w_full()
            .h(css(height))
            .flex()
            .items_center()
            .px(tw(3.0))
            .rounded(css(radius))
            .bg(fill)
            .cursor(CursorStyle::IBeam)
            .text_size(css(size))
            .line_height(px(16.0))
            .text_color(t.ink)
            .child(Input::new(&self.input))
    }
}
