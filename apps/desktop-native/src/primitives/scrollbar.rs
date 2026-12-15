//! The view's scrollbar (`styles.css`, `::-webkit-scrollbar`): always there, 10 px wide, with a
//! thumb in the line colour. The behaviour is the kit's.

use gpui_kit::base::{Scrollbar, ScrollbarHandle, ScrollbarMode};
use gpui_kit::*;

use crate::css::css;
use crate::theme::Tokens;

/// What the scrollbar takes of the width of what it scrolls.
pub const WIDTH: f32 = 10.0;

/// What sticks out by less than this is nothing to scroll to: the layout snaps every length to the
/// pixels by itself, so a content that fits can come out a pixel longer than its box.
pub const LEAST: Pixels = px(1.5);

/// A handle whose content fits when only a rounding sticks out.
#[derive(Clone)]
struct Whole<H>(H);

impl<H: ScrollbarHandle> ScrollbarHandle for Whole<H> {
    fn viewport_bounds(&self) -> Bounds<Pixels> {
        self.0.viewport_bounds()
    }

    fn offset(&self) -> Point<Pixels> {
        self.0.offset()
    }

    fn set_offset(&self, offset: Point<Pixels>) {
        self.0.set_offset(offset);
    }

    fn content_size(&self) -> Size<Pixels> {
        let (content, view) = (self.0.content_size(), self.0.viewport_bounds().size);
        if content.height - view.height < LEAST { size(content.width, view.height) } else { content }
    }

    fn start_drag(&self) {
        self.0.start_drag();
    }

    fn end_drag(&self) {
        self.0.end_drag();
    }
}

/// The vertical scrollbar of `handle`, at the right edge of its parent. Nothing is drawn while all
/// of the content is in view.
pub fn scrollbar(id: &'static str, handle: &(impl ScrollbarHandle + Clone), cx: &App) -> Div {
    let t = cx.global::<Tokens>();
    let (rest, under_mouse) = (Hsla::from(t.line), Hsla::from(t.ink_faint));
    let bar =
        Scrollbar::vertical(&Whole(handle.clone())).id(id).mode(ScrollbarMode::Always).viewport_from_layout().styles(
            |styles| {
                styles
                    .track(|track| track.width(css(WIDTH)))
                    // The CSS says 6 px in a border of 2; at zoom 0.95 Chromium rounds the border down to one
                    // pixel and gives the rest to the thumb.
                    .thumb(|thumb| thumb.width(px(7.0)).inset(px(1.0)).radius(px(3.5)).min_length(px(17.0)).bg(rest))
                    .thumb_hover(|thumb| thumb.bg(under_mouse))
                    .thumb_active(|thumb| thumb.bg(under_mouse))
            },
        );
    // The kit's own element stands after what it scrolls, which may leave it no room.
    div().absolute().inset_0().child(bar)
}
