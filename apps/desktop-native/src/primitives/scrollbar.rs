//! The view's scrollbar (`styles.css`, `::-webkit-scrollbar`): always there, 10 px wide, with a
//! thumb in the line colour. The behaviour is the kit's.

use std::cell::Cell;
use std::rc::Rc;
use std::time::{Duration, Instant};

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
    // The kit's own element stands after what it scrolls, which may leave it no room.
    div().absolute().inset_0().child(styled(Scrollbar::vertical(&Whole(handle.clone())), id, cx))
}

/// The same for a content that goes on sideways, at the bottom edge of its parent.
pub fn sideways(id: &'static str, handle: &(impl ScrollbarHandle + Clone), cx: &App) -> Div {
    div().absolute().inset_0().child(styled(Scrollbar::horizontal(handle), id, cx))
}

fn styled(bar: Scrollbar, id: &'static str, cx: &App) -> Scrollbar {
    let t = cx.global::<Tokens>();
    let (rest, under_mouse) = (Hsla::from(t.line), Hsla::from(t.ink_faint));
    bar.id(id).mode(ScrollbarMode::Always).viewport_from_layout().styles(|styles| {
        styles
            .track(|track| track.width(css(WIDTH)))
            // The CSS says 6 px in a border of 2; at zoom 0.95 Chromium rounds the border down to one
            // pixel and gives the rest to the thumb.
            .thumb(|thumb| thumb.width(px(7.0)).inset(px(1.0)).radius(px(3.5)).min_length(px(17.0)).bg(rest))
            .thumb_hover(|thumb| thumb.bg(under_mouse))
            .thumb_active(|thumb| thumb.bg(under_mouse))
    })
}

/// Content that scrolls in the box it stands in, with the scrollbar beside it while there is more
/// than the box holds (`overflow-y-auto`: the bar takes its room from the content only then).
pub struct Scroller {
    handle: ScrollHandle,
    /// The content was longer than the box when last drawn.
    is_long: Rc<Cell<bool>>,
    /// The bar has its room also while the content is short (`scrollbar-gutter: stable`).
    is_steady: bool,
    /// When the content was last moved by [`Self::pull`].
    pulled: Cell<Option<Instant>>,
}

/// How fast the content goes up, in pixels a second, with the mouse `at` from the top of a box this
/// tall: still in the middle half of it, and the fastest from a twentieth to the edge.
fn pull_speed(at: Pixels, tall: Pixels) -> f32 {
    const FASTEST: f32 = 1500.0;
    if tall <= px(0.0) {
        return 0.0;
    }
    let from_top = at / tall;
    let near = |share: f32| ((0.25 - share) / 0.2).clamp(0.0, 1.0).powi(2) * FASTEST;
    near(1.0 - from_top) - near(from_top)
}

/// The room the scrollbar takes.
pub const ROOM: f32 = 9.0;

impl Default for Scroller {
    fn default() -> Self {
        Self {
            handle: ScrollHandle::new(),
            is_long: Rc::new(Cell::new(true)),
            is_steady: false,
            pulled: Cell::new(None),
        }
    }
}

impl Scroller {
    /// One that leaves the bar its room whatever the content is.
    pub fn steady() -> Self {
        Self { is_steady: true, ..Self::default() }
    }

    pub fn handle(&self) -> &ScrollHandle {
        &self.handle
    }

    pub fn to_top(&self) {
        self.handle.set_offset(Point::default());
    }

    /// Scrolls so that what is `at` in the content, this tall, stands in the middle of the box. `false`
    /// before the box was drawn.
    pub fn center(&self, at: Pixels, tall: Pixels) -> bool {
        let room = self.handle.bounds().size.height;
        if room <= px(0.0) {
            return false;
        }
        let y = (at - (room - tall) / 2.0).clamp(px(0.0), self.handle.max_offset().y.max(px(0.0)));
        self.handle.set_offset(point(px(0.0), -y));
        true
    }

    /// Scrolls as little as it takes to see this box of the window whole, with some room around it.
    pub fn reveal(&self, thing: Bounds<Pixels>, room: Pixels) {
        let view = self.handle.bounds();
        let over = (view.top() + room - thing.top()).max(px(0.0));
        let under = (thing.bottom() + room - view.bottom()).max(px(0.0));
        let offset = self.handle.offset();
        let y = if over > px(0.0) { offset.y + over } else { offset.y - under };
        self.handle.set_offset(point(offset.x, y.clamp(-self.handle.max_offset().y.max(px(0.0)), px(0.0))));
    }

    /// Scrolls on while the mouse holds something near the top or the bottom of the box, the faster the
    /// nearer. Called while the view that shows this is drawn, and draws it again as long as it moves.
    pub fn pull(&self, window: &mut Window) {
        let now = Instant::now();
        let frame = self.pulled.replace(Some(now)).map_or(Duration::ZERO, |before| now - before);
        let (mouse, bounds) = (window.mouse_position().y, self.handle.bounds());
        let speed = pull_speed(mouse - bounds.top(), bounds.size.height);
        let offset = self.handle.offset();
        // After a pause the first frame is no step.
        let step = speed * frame.min(Duration::from_millis(50)).as_secs_f32();
        let y = (offset.y - px(step)).clamp(-self.handle.max_offset().y.max(px(0.0)), px(0.0));
        if speed != 0.0 {
            self.handle.set_offset(point(offset.x, y));
            window.request_animation_frame();
        }
    }

    pub fn show(&self, id: &'static str, content: impl IntoElement, cx: &App) -> Div {
        let handle = self.handle.clone();
        let watch = watch(move || handle.max_offset().y, &self.is_long);
        let area = div()
            .id(id)
            .size_full()
            .overflow_y_scroll()
            .track_scroll(&self.handle)
            .when(self.is_steady || self.is_long.get(), |d| d.pr(px(ROOM)))
            .child(content);
        div().relative().size_full().child(area).child(scrollbar("scrollbar", &self.handle, cx)).child(watch)
    }
}

/// A line of things that goes on sideways, with the scrollbar under it while it does.
#[derive(Default)]
pub struct Sideways {
    handle: ScrollHandle,
    /// The line was longer than the box when last drawn.
    is_long: Rc<Cell<bool>>,
}

impl Sideways {
    pub fn handle(&self) -> &ScrollHandle {
        &self.handle
    }

    /// Shows the `line` with this much under it.
    pub fn show(&self, id: &'static str, line: Div, under: Pixels, cx: &App) -> Div {
        let handle = self.handle.clone();
        let watch = watch(move || handle.max_offset().x, &self.is_long);
        let room = px(if self.is_long.get() { ROOM } else { 0.0 });
        let line = line.flex().pb(under + room).id(id).overflow_x_scroll().track_scroll(&self.handle);
        div().relative().child(line).child(sideways("scrollbar", &self.handle, cx)).child(watch)
    }
}

/// Draws once more when what sticks out of the box, told by `over`, became something to scroll to or
/// nothing. It stands after the content, which has its place by then. Content that is short beside the
/// bar is short without it too, so this turns once at most.
fn watch(over: impl Fn() -> Pixels + 'static, is_long: &Rc<Cell<bool>>) -> Canvas<()> {
    let is_long = is_long.clone();
    let watch = canvas(
        move |_, window, _| {
            let is_longer = over() >= LEAST;
            if is_long.replace(is_longer) != is_longer {
                window.request_animation_frame();
            }
        },
        |_, _, _, _| (),
    );
    watch.absolute().size_0()
}
