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
}

impl TextField {
    pub fn new(id: impl Into<ElementId>, input: &Entity<InputState>) -> Self {
        Self { id: id.into(), input: input.clone() }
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
        self.input.update(cx, |input, _| input.set_editor_style(colors(&t)));
        let name = self.id.to_string();
        div()
            .id(self.id)
            .debug_selector(|| name)
            .w_full()
            .h(tw(9.0))
            .flex()
            .items_center()
            .px(tw(3.0))
            .rounded(css(8.0))
            .bg(t.surface_2)
            .cursor(CursorStyle::IBeam)
            .text_size(css(13.5))
            .line_height(px(16.0))
            .text_color(t.ink)
            .child(Input::new(&self.input))
    }
}
