//! What there is to scroll where lengths are laid out in parts of a pixel, as the app does. In a file of
//! its own: the way of the layout is one for the whole process.

use gpui_kit::prelude::*;
use gpui_kit::{
    Context, ScrollHandle, TestAppContext, VisualTestContext, Window, div, px, set_fractional_layout, size,
};
use nemora_desktop_native::css::{css, tw};

/// A window of a game: as long as its content, in the middle, and no longer than there is room for.
struct Dialog(ScrollHandle);

impl Render for Dialog {
    fn render(&mut self, window: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let content = div().flex().flex_col().children([27.0, 211.0, 33.0, 17.0].map(|tall| div().h(css(tall))));
        let body = div().id("body").min_h_0().pt(tw(6.0)).pb(tw(7.0)).overflow_y_scroll().track_scroll(&self.0);
        let dialog = div().flex().flex_col().max_h(window.viewport_size().height - css(48.0)).border(css(1.0));
        let dialog = dialog.child(div().flex_none().h(tw(16.0))).child(body.child(content));
        div().size_full().flex().items_center().justify_center().child(dialog)
    }
}

#[gpui_kit::test]
fn what_fits_has_nothing_to_scroll_wherever_it_stands(cx: &mut TestAppContext) {
    set_fractional_layout(true);
    let handle = ScrollHandle::new();
    let (_, cx) = cx.add_window_view(|_, _| Dialog(handle.clone()));
    let mut over = |tall: f32| {
        let cx: &mut VisualTestContext = cx;
        cx.simulate_resize(size(px(800.0), px(tall)));
        cx.run_until_parked();
        handle.max_offset().y
    };
    // A pixel of the screen is half of one here, and at every other height the middle is between two.
    for half in 1200..1216 {
        let tall = half as f32 / 2.0;
        assert_eq!(over(tall), px(0.0), "in a window {tall} px high");
    }
    // The content and its padding are 340 css px high, and what is around it 48 + 2 + 64.
    let (over, all) = (over(300.0), css(340.0 + 114.0) - px(300.0));
    assert!((over - all).abs() <= px(0.5), "{over:?} of {all:?}");
}
