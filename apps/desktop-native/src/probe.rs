//! The G1 probe surface: the window's chrome and canvas in the current theme.
//! It grows into the shell and the Songs list (docs/gpui/05-ui-port.md).

use gpui_kit::*;

use crate::css::css;
use crate::theme::Tokens;

pub struct Probe;

impl Render for Probe {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let tokens = cx.global::<Tokens>();
        div().size_full().bg(tokens.chrome).p(css(8.0)).child(
            div()
                .size_full()
                .rounded(css(12.0))
                .bg(tokens.canvas)
                .p(css(24.0))
                .text_color(tokens.ink)
                .text_size(css(30.0))
                .child("Nemora"),
        )
    }
}
