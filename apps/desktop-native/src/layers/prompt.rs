//! `PromptMenu.tsx`: the app's one dialog. The page goes under the scrim; the dialog sits in the
//! middle, `min(56rem, 92vw)` wide and as tall as its content, at most 86% of the window.

use gpui_kit::*;

use crate::css::{css, tw};
use crate::primitives::Button;
use crate::theme::Tokens;

/// A dialog with its content.
#[derive(IntoElement)]
pub struct Prompt {
    content: AnyElement,
}

impl Prompt {
    pub fn new(content: impl IntoElement) -> Self {
        Self { content: content.into_any_element() }
    }
}

/// `rounded-dialog`.
const RADIUS: f32 = 14.0;

impl RenderOnce for Prompt {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let t = cx.global::<Tokens>().clone();
        let viewport = window.viewport_size();
        let width = css(896.0).min(viewport.width * 0.92);
        // `--shadow-float`: 0 18px 50px, black at 55% dark and 18% light; CSS blurs by half the
        // radius as a sigma, GPUI takes the sigma.
        let alpha = match t.appearance {
            crate::theme::Appearance::Dark => 0.55,
            crate::theme::Appearance::Light => 0.18,
        };
        let shadow =
            BoxShadow::new(px(0.0), css(18.0), Rgba { a: alpha, ..t.shade }.into()).blur_radius(css(50.0) / 2.0);
        let header = div()
            .flex_none()
            .w_full()
            .flex()
            .items_center()
            .justify_end()
            .px(tw(4.0))
            .pt(tw(3.0))
            .pb(tw(1.0))
            // `showModal()` gives the focus to the dialog's first focusable element: this button.
            .child(Button::new("prompt-close").icon("close").autofocus());
        let dialog = div()
            .id("prompt-menu")
            .occlude()
            .flex()
            .flex_col()
            .w(width)
            .max_h(viewport.height * 0.86)
            .overflow_hidden()
            .rounded(css(RADIUS))
            .border(css(1.0))
            .border_color(t.glass_border)
            .bg(t.surface_1)
            .pb(tw(6.0))
            .text_color(t.ink)
            .shadow(vec![shadow])
            .child(header)
            // The inner block computes `padding-bottom: 32px` in the reference dump (its class says `pb-2`).
            .child(div().pl(tw(7.0)).pr(tw(7.0)).pt(tw(1.0)).pb(tw(8.0)).child(self.content));
        div()
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .bg(t.scrim)
            // Chromium centres the dialog with `translate(-50%, -50%)`, a composited layer at a
            // fractional offset: its boxes snap inside it and its edges fall between pixels.
            .child(snapping_layer(dialog))
    }
}
