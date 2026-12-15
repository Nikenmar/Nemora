//! The view's scrollbar (`styles.css`, `::-webkit-scrollbar`): always there, 10 px wide, with a
//! thumb in the line colour. The behaviour is the kit's.

use std::cell::Cell;
use std::rc::Rc;

use gpui_kit::base::{Scrollbar, ScrollbarHandle, ScrollbarMode};
use gpui_kit::prelude::FluentBuilder;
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

/// Content that scrolls in the box it stands in, with the scrollbar beside it while there is more
/// than the box holds (`overflow-y-auto`: the bar takes its room from the content only then).
pub struct Scroller {
    handle: ScrollHandle,
    /// The content was longer than the box when last drawn.
    is_long: Rc<Cell<bool>>,
}

/// The room the scrollbar takes.
pub const ROOM: f32 = 9.0;

impl Default for Scroller {
    fn default() -> Self {
        Self { handle: ScrollHandle::new(), is_long: Rc::new(Cell::new(true)) }
    }
}

impl Scroller {
    pub fn handle(&self) -> &ScrollHandle {
        &self.handle
    }

    pub fn to_top(&self) {
        self.handle.set_offset(Point::default());
    }

    pub fn show(&self, id: &'static str, content: impl IntoElement, cx: &App) -> Div {
        let (handle, is_long) = (self.handle.clone(), self.is_long.clone());
        // Stands after the content, which has its place by then. Content that is short beside the bar
        // is short without it too, so this turns once at most.
        let watch = canvas(
            move |_, window, _| {
                let is_longer = handle.max_offset().y >= LEAST;
                if is_long.replace(is_longer) != is_longer {
                    window.request_animation_frame();
                }
            },
            |_, _, _, _| (),
        );
        let area = div()
            .id(id)
            .size_full()
            .overflow_y_scroll()
            .track_scroll(&self.handle)
            .when(self.is_long.get(), |d| d.pr(px(ROOM)))
            .child(content);
        div()
            .relative()
            .size_full()
            .child(area)
            .child(scrollbar("scrollbar", &self.handle, cx))
            .child(watch.absolute().size_0())
    }
}
