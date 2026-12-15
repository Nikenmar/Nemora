//! The view's scrollbar (`styles.css`, `::-webkit-scrollbar`): always there, 10 px wide, with a
//! thumb in the line colour. The behaviour is the kit's.

use gpui_kit::base::{Scrollbar, ScrollbarHandle, ScrollbarMode};
use gpui_kit::*;

use crate::css::css;
use crate::theme::Tokens;

/// What the scrollbar takes of the width of what it scrolls.
pub const WIDTH: f32 = 10.0;

/// The vertical scrollbar of `handle`, at the right edge of its parent. Nothing is drawn while all
/// of the content is in view.
pub fn scrollbar(id: &'static str, handle: &(impl ScrollbarHandle + Clone), cx: &App) -> Scrollbar {
    let t = cx.global::<Tokens>();
    let (rest, under_mouse) = (Hsla::from(t.line), Hsla::from(t.ink_faint));
    Scrollbar::vertical(handle).id(id).mode(ScrollbarMode::Always).viewport_from_layout().styles(|styles| {
        styles
            .track(|track| track.width(css(WIDTH)))
            // The CSS says 6 px in a border of 2; at zoom 0.95 Chromium rounds the border down to one
            // pixel and gives the rest to the thumb.
            .thumb(|thumb| thumb.width(px(7.0)).inset(px(1.0)).radius(px(3.5)).min_length(px(17.0)).bg(rest))
            .thumb_hover(|thumb| thumb.bg(under_mouse))
            .thumb_active(|thumb| thumb.bg(under_mouse))
    })
}
