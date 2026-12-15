//! `TitleBar/TitleBar.tsx`: the mark and the version over the sidebar, back, forward and the search
//! in the middle, the window's buttons on the right. The window is dragged by it.

use std::rc::Rc;

use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;

use crate::covers::{CoverCache, Stock};
use crate::css::{css, tw};
use crate::navigation::Navigation;
use crate::primitives::{Button, Size, glyph, icon, text};
use crate::theme::Tokens;
use crate::words::Words;

/// `2.1.0-stable` reads as `v2.1.0`: the build, not its channel.
fn version() -> String {
    let version = env!("CARGO_PKG_VERSION");
    format!("v{}", version.split('-').next().unwrap_or(version))
}

pub struct TitleBar {
    navigation: Entity<Navigation>,
    covers: Rc<CoverCache>,
}

impl TitleBar {
    pub fn new(navigation: Entity<Navigation>, covers: Rc<CoverCache>, cx: &mut Context<Self>) -> Self {
        cx.observe(&navigation, |_, _, cx| cx.notify()).detach();
        Self { navigation, covers }
    }

    /// `NavigationControlsContainer`: each button shows only while it leads somewhere, and keeps its
    /// place while it does not.
    fn steps(&self, cx: &mut Context<Self>) -> Div {
        let navigation = self.navigation.read(cx);
        let (can_back, can_forward) = (navigation.can_go_back(), navigation.can_go_forward());
        let step = |id: &'static str, icon: &'static str, words: &str| {
            Button::new(id).icon(icon).size(Size::Medium).square(28.0).tooltip(cx.global::<Words>().t(words))
        };
        // The buttons take the mouse from the drag area under them.
        let place =
            |button: Option<Button>| div().size(tw(7.0)).when_some(button, |d, button| d.occlude().child(button));
        let back = step("title-back", "arrow_back", "titleBar.goBack")
            .on_click(cx.listener(|bar, _, _, cx| bar.navigation.update(cx, Navigation::back)));
        let forward = step("title-forward", "arrow_forward", "titleBar.goForward")
            .on_click(cx.listener(|bar, _, _, cx| bar.navigation.update(cx, Navigation::forward)));
        div()
            .flex_none()
            .flex()
            .items_center()
            .gap(tw(0.5))
            .child(place(can_back.then_some(back)))
            .child(place(can_forward.then_some(forward)))
    }

    /// `TitleBarSearch`.
    fn search(&self, cx: &App) -> Stateful<Div> {
        let t = cx.global::<Tokens>();
        div()
            .id("title-search")
            .occlude()
            .w_full()
            .max_w(css(512.0))
            .mx_auto()
            .h(tw(9.0))
            .rounded_full()
            .bg(t.surface_2)
            .flex()
            .items_center()
            .gap(tw(2.5))
            .pl(css(14.0))
            .pr(tw(2.0))
            .child(icon("search", 18.0, false, t.ink_dim))
            // Measured: Chromium centres an input's placeholder as a line of height `normal`, the
            // font's rounded ascent plus descent (12 + 4 px here), whatever `line-height` says.
            .child(
                text(cx.global::<Words>().t("titleBar.searchPlaceholder"), 13.5, 18.0, 400.0, t.ink_dim)
                    .line_height(px(16.0))
                    .flex_1()
                    .min_w_0()
                    .overflow_hidden()
                    .text_ellipsis(),
            )
            .child(
                div()
                    .flex_none()
                    .h(px(18.8))
                    .px(tw(1.5))
                    .rounded(css(5.0))
                    .border_1()
                    .border_color(t.line)
                    .flex()
                    .items_center()
                    .child(text("Ctrl K", 10.5, 15.75, 400.0, t.ink_faint)),
            )
    }
}

/// `WindowControlsContainer`: 46 px zones as Windows draws its caption buttons. Windows handles them
/// as its own (`WindowControlArea`), so the maximize zone opens Snap Layouts.
fn window_button(t: &Tokens, name: &'static str, size: f32, area: WindowControlArea) -> Stateful<Div> {
    let (hover_fill, hover_ink) =
        if area == WindowControlArea::Close { (t.danger, t.on_accent) } else { (t.surface_2, t.ink) };
    div()
        .id(name)
        .flex_none()
        .w(css(46.0))
        .h_full()
        .flex()
        .items_center()
        .justify_center()
        .text_color(t.ink_dim)
        .window_control_area(area)
        // Takes the mouse from the title bar's drag area, which GPUI would answer first.
        .occlude()
        .hover(move |s| s.bg(hover_fill).text_color(hover_ink))
        .child(glyph(name, size, false))
}

impl Render for TitleBar {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = cx.global::<Tokens>().clone();
        let mark = self.covers.stock(Stock::Logo, css(22.0), window);
        let left = div()
            .flex_none()
            .w(css(216.0))
            .h_full()
            .flex()
            .items_center()
            .pl(tw(4.0))
            .gap(tw(2.5))
            .children(mark.map(|mark| img(mark).flex_none().size(css(22.0))))
            .child(
                div().flex().items_start().gap(tw(1.0)).child(text("Nemora", 15.0, 20.0, 600.0, t.ink)).child(text(
                    version(),
                    10.0,
                    10.0,
                    600.0,
                    t.ink_faint,
                )),
            );
        div()
            .id("title-bar")
            .flex_none()
            .h(tw(12.0))
            .w_full()
            .flex()
            .bg(t.chrome)
            .window_control_area(WindowControlArea::Drag)
            .child(left)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .flex()
                    .items_center()
                    .gap(tw(3.0))
                    .pl(tw(3.0))
                    .child(self.steps(cx))
                    .child(self.search(cx)),
            )
            .child(
                div()
                    .flex_none()
                    .flex()
                    .h_full()
                    // The empty indicators: `gap-1` and `mr-1`.
                    .pl(tw(1.0) + tw(1.0))
                    .child(window_button(&t, "remove", 18.0, WindowControlArea::Min))
                    .child(window_button(&t, "crop_square", 16.0, WindowControlArea::Max))
                    .child(window_button(&t, "close", 18.0, WindowControlArea::Close)),
            )
    }
}
