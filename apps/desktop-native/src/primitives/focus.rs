//! Keyboard focus as the view draws it: `focus-visible:outline-2 focus-visible:outline-offset-<n>
//! focus-visible:outline-echo`, a 2 px echo outline outside the box.
//!
//! A focusable primitive keeps a focus handle under its own id from frame to frame and joins the
//! Tab order. The outline shows while it has the focus and the last input came from the keyboard,
//! as `:focus-visible` does after Tab.

use gpui_kit::*;

use crate::css::{ZOOM, css};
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
/// `autofocus`: it takes the focus when it first appears, as a modal `<dialog>` gives it to its
/// first focusable element (not from the keyboard, so without the outline).
pub fn focus(id: &ElementId, autofocus: bool, window: &mut Window, cx: &mut App) -> Focus {
    let handle = window.with_id(id.clone(), |window| {
        window
            .use_keyed_state("focus", cx, |window, cx| {
                let handle = cx.focus_handle().tab_stop(true);
                if autofocus {
                    window.focus(&handle, cx);
                }
                handle
            })
            .read(cx)
            .clone()
    });
    let focused = handle.is_focused(window);
    Focus { visible: focused && window.last_input_was_keyboard(), focused, handle }
}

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
    let color = cx.global::<Tokens>().echo;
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
