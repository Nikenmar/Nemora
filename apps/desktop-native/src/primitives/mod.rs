//! The view's small building blocks (`components/ui/`, `Button`, `Checkbox`, `Dropdown`,
//! `TitleContainer`), drawn from the reference's layout dump (docs/gpui/05-ui-port.md, U1).
//!
//! Lengths are CSS pixels through [`css`]; colours come from [`Tokens`](crate::theme::Tokens).

use std::sync::Arc;

use gpui_kit::*;

use crate::css::{css, css_line};
use crate::fonts::{ICONS, ICONS_FILLED};

pub mod balanced;
pub mod blocks;
pub mod button;
pub mod controls;
pub mod focus;
pub mod headline;
mod hero;
pub mod link;
mod rich;
pub mod scrollbar;
pub mod sleeve;
pub mod slider;
pub mod text_field;
pub mod windowed;

pub use blocks::{EmptyState, Pulse, SectionTitle, TitleContainer, fold_head, skeleton_rows, skeleton_tiles};
pub use button::{Button, Size, Variant};
pub use controls::{Checkbox, Dropdown, Field, Segmented, Toggle};
pub use headline::Headline;
pub use hero::Hero;
pub use rich::Rich;
pub use slider::Slider;
pub use text_field::TextField;

/// A Material Symbols glyph in a square box of its font size (`ui/Icon.tsx`).
pub fn icon(name: &'static str, size: f32, filled: bool, color: impl Into<Hsla>) -> Div {
    glyph(name, size, filled).text_color(color)
}

/// [`icon`] in the colour of its parent, as an icon inside a button that changes colour on hover.
pub fn glyph(name: &'static str, size: f32, filled: bool) -> Div {
    div()
        .flex_none()
        .size(css(size))
        .flex()
        .items_center()
        .justify_center()
        .font_family(if filled { ICONS_FILLED } else { ICONS })
        .font_weight(FontWeight::NORMAL)
        // The name becomes one glyph: no spacing of the letters round it.
        .font_features(FontFeatures::default())
        .text_size(css(size))
        .line_height(css_line(size))
        .child(name)
}

/// Text of one font size, line height and weight (the Tailwind `text-*` scale as the view uses it).
pub fn text(content: impl Into<SharedString>, size: f32, line: f32, weight: f32, color: impl Into<Hsla>) -> Div {
    label(content, size, line, weight).text_color(color)
}

/// [`text`] in the colour of its parent.
pub fn label(content: impl Into<SharedString>, size: f32, line: f32, weight: f32) -> Div {
    div()
        .text_size(css(size))
        .line_height(css_line(line))
        .font_weight(FontWeight(weight))
        .whitespace_nowrap()
        .child(content.into())
}

/// CSS `letter-spacing` in em (the `page` and `hero` scales use -0.01em), through the fork's
/// letter spacing (third_party/gpui/NEMORA.md, F6).
pub fn tracked(text: Div, em: f32) -> Div {
    text.font_features(FontFeatures(Arc::new(vec![letter_spacing_feature(em)])))
}

/// Tailwind's `tabular-nums`: digits of one width (`font-variant-numeric: tabular-nums`).
pub fn tabular(text: Div) -> Div {
    text.font_features(FontFeatures(Arc::new(vec![("tnum".into(), 1)])))
}
