//! Words that open something, and a line of text put together from them.

use gpui_kit::*;

use super::focus::{focus, outline};

/// Words that open a page: underlined under the mouse, and in the way of Tab.
pub fn link(
    id: impl Into<ElementId>,
    words: Div,
    open: impl Fn(&mut Window, &mut App) + 'static,
    window: &mut Window,
    cx: &mut App,
) -> Stateful<Div> {
    let id = id.into();
    let focus = focus(&id, window, cx);
    let ring = focus.visible.then(|| outline(1.0, Some(4.0), 0.0, window, cx));
    let name = id.to_string();
    div()
        .id(id)
        .debug_selector(|| name)
        .relative()
        .min_w_0()
        .cursor_pointer()
        .hover(|s| s.underline())
        .track_focus(&focus.handle)
        .on_click(move |_, window, cx| open(window, cx))
        .child(words)
        .children(ring)
}

/// Words cut off with an ellipsis where their box ends.
pub fn cut(words: Div) -> Div {
    words.min_w_0().overflow_hidden().text_ellipsis()
}

/// Makes this the piece number `at` of a line. A line without room loses its end, as one text does:
/// each piece is gone before the one on its left is cut.
pub fn piece<E: Styled>(mut words: E, at: usize) -> E {
    words.style().flex_shrink = Some(1000_f32.powi(at.min(8) as i32));
    words.min_w_0()
}
