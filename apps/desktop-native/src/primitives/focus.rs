//! Keyboard focus as the view draws it: `focus-visible:outline-2 focus-visible:outline-offset-<n>
//! focus-visible:outline-echo`, a 2 px echo outline outside the box.
//!
//! A focusable primitive keeps a focus handle under its own id from frame to frame and joins the
//! Tab order. The outline shows while it has the focus and the last input came from the keyboard,
//! as `:focus-visible` does after Tab.

use gpui_kit::*;

use crate::css::css;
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
pub fn outline(offset: f32, radius: Option<f32>, border: f32, cx: &App) -> Div {
    let t = cx.global::<Tokens>();
    let out = -css(offset + OUTLINE + border);
    let ring = div().absolute().top(out).left(out).right(out).bottom(out).border(css(OUTLINE)).border_color(t.echo);
    match radius {
        Some(radius) => ring.rounded(css(radius + offset + OUTLINE)),
        None => ring.rounded_full(),
    }
}
