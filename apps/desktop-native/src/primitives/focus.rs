//! Keyboard focus as the view draws it: `focus-visible:outline-2 focus-visible:outline-offset-<n>
//! focus-visible:outline-echo`, a 2 px echo outline outside the box.
//!
//! A focusable primitive keeps a focus handle under its own id from frame to frame and joins the
//! Tab order. The outline shows while it has the focus and the last input came from the keyboard,
//! as `:focus-visible` does after Tab.

use std::time::Instant;

use gpui_kit::*;

use crate::css::{ZOOM, css};
use crate::motion::{Curve, TOUCH, Timing, share};
use crate::theme::Tokens;

/// The `outline-2` width, in CSS pixels.
const OUTLINE: f32 = 2.0;

/// A primitive's place in the focus order.
pub struct Focus {
    pub handle: FocusHandle,
    /// It has the focus.
    pub focused: bool,
    /// It has the focus from the keyboard: `:focus-visible`.
    pub visible: bool,
}

/// The focus of the primitive with this id, kept across frames. Call while rendering it.
pub fn focus(id: &ElementId, window: &mut Window, cx: &mut App) -> Focus {
    let handle = window.with_id(id.clone(), |window| {
        window.use_keyed_state("focus", cx, |_, cx| cx.focus_handle().tab_stop(true)).read(cx).clone()
    });
    held(handle, window, cx)
}

/// The focus of a primitive whose handle its owner keeps, to give it the keyboard before it is drawn.
pub fn held(handle: FocusHandle, window: &mut Window, cx: &mut App) -> Focus {
    let focused = handle.is_focused(window);
    let visible = focused && window.last_input_was_keyboard();
    if visible && cx.try_global::<Landed>().is_none_or(|landed| landed.on != handle) {
        cx.set_global(Landed { on: handle.clone(), since: cx.background_executor().now() });
    }
    Focus { visible, focused, handle }
}

/// What the keyboard has landed on last, and when.
struct Landed {
    on: FocusHandle,
    since: Instant,
}

impl Global for Landed {}

/// The outline around a box: `offset` CSS pixels outside its border box, following its corners
/// (`radius`: the box's own corner radius; `None` for a pill). Chromium draws the outline's inner
/// edge at the corner radius grown by the offset, so the outer one is grown by the width too.
/// `border`: the box's own border width, since an absolute child is placed from inside it.
///
/// Chromium snaps an outline's width and offset to whole device pixels as it does border widths:
/// down, but never below one. At zoom 0.95 and 96 dpi `outline-2 outline-offset-2` and
/// `outline-offset-1` are both a 1 px ring 1 px out; measured on the showcase's focus shots
/// (`00-primitives-focus-*`), the reference rings of the title's Play and of a Segmented option
/// lie in the same pixels as the native ones. The ring is painted from the box's own bounds
/// grown by that amount, so its edges snap like the box's (`snapping_layer`); an absolute child
/// with negative insets lands a pixel out on the right.
pub fn outline(offset: f32, radius: Option<f32>, border: f32, window: &Window, cx: &App) -> Canvas<()> {
    let echo = cx.global::<Tokens>().echo;
    // `focusIn`: it comes out of the box's edge.
    let timing = Timing::new(TOUCH, Curve::Out);
    let come = cx.try_global::<Landed>().and_then(|landed| share(landed.since, timing, window, cx)).unwrap_or(1.0);
    let (color, offset) = (Rgba { a: echo.a * come, ..echo }, offset * come);
    let scale = window.scale_factor();
    let device = |length: f32| px((length * ZOOM * scale).floor().max(1.0) / scale);
    let width = device(OUTLINE);
    let grow = device(offset) + width + css(border);
    let corner = radius.map(|radius| css(radius) + device(offset) + width);
    canvas(
        |_, _, _| (),
        move |bounds, _, window, _| {
            let ring = bounds.dilate(grow);
            let corner = corner.unwrap_or(ring.size.height.min(ring.size.width) / 2.0);
            window.paint_quad(quad(ring, corner, transparent_black(), width, color, BorderStyle::Solid));
        },
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full()
}
