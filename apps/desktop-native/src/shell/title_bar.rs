//! `TitleBar/TitleBar.tsx`: the mark and the version over the sidebar, back, forward and the search
//! in the middle, the window's buttons on the right. The window is dragged by it.

use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use nemora_app::net::{OnlineWatch, is_connected_to_internet};

use super::search::SearchField;
use crate::covers::Stock;
use crate::css::{css, tw};
use crate::layers::Tip;
use crate::navigation::Navigation;
use crate::parts::Parts;
use crate::primitives::{Button, Size, Variant, glyph, text};
use crate::shapes::Shape;
use crate::theme::Tokens;
use crate::words::Words;

/// `2.1.0-stable` reads as `v2.1.0`: the build, not its channel.
fn version() -> String {
    let version = env!("CARGO_PKG_VERSION");
    format!("v{}", version.split('-').next().unwrap_or(version))
}

pub struct TitleBar {
    parts: Parts,
    search: Entity<SearchField>,
    is_online: bool,
    _watch: Option<OnlineWatch>,
}

impl TitleBar {
    pub fn new(parts: Parts, search: Entity<SearchField>, cx: &mut Context<Self>) -> Self {
        cx.observe(&parts.navigation, |_, _, cx| cx.notify()).detach();
        cx.observe(&parts.shapes, |_, _, cx| cx.notify()).detach();
        // A window that only shows a profile asks nothing of the network.
        if parts.live(cx).is_none() {
            return Self { parts, search, is_online: true, _watch: None };
        }
        let (wake, changed) = async_channel::bounded(1);
        let watch = OnlineWatch::start(move || {
            let _ = wake.try_send(());
        });
        cx.spawn(async move |bar, cx| {
            while changed.recv().await.is_ok() {
                let is_online = is_connected_to_internet();
                let kept = bar.update(cx, |bar, cx| {
                    if std::mem::replace(&mut bar.is_online, is_online) != is_online {
                        cx.notify();
                    }
                });
                if kept.is_err() {
                    return;
                }
            }
        })
        .detach();
        Self { parts, search, is_online: is_connected_to_internet(), _watch: watch }
    }

    /// `NetworkIndicator`: there while there is no network.
    fn offline(&self, t: &Tokens, cx: &App) -> Option<Div> {
        let (ink, hover) = (t.ink_dim, t.echo);
        (!self.is_online).then(|| {
            div().mr(tw(1.0)).child(
                div()
                    .id("offline")
                    .debug_selector(|| "offline".into())
                    .occlude()
                    .flex()
                    .items_center()
                    .justify_center()
                    .px(tw(3.0))
                    .py(tw(1.0))
                    .rounded(css(6.0))
                    .bg(t.surface_2)
                    .text_color(ink)
                    .hover(move |s| s.text_color(hover))
                    .child(glyph("wifi_off", 18.0, false))
                    .child(Tip::new("offline-tip", cx.global::<Words>().t("common.noInternet"))),
            )
        })
    }

    fn leave_full_screen(&self) -> impl Fn(&ClickEvent, &mut Window, &mut App) + 'static {
        let shapes = self.parts.shapes.clone();
        move |_, window, cx| shapes.update(cx, |shapes, cx| shapes.change(Shape::Normal, window, cx))
    }

    /// `NavigationControlsContainer`: each button shows only while it leads somewhere, and keeps its
    /// place while it does not.
    fn steps(&self, cx: &mut Context<Self>) -> Div {
        let navigation = self.parts.navigation.read(cx);
        let (can_back, can_forward) = (navigation.can_go_back(), navigation.can_go_forward());
        let step = |id: &'static str, icon: &'static str, words: &str| {
            Button::new(id).icon(icon).size(Size::Medium).square(28.0).tooltip(cx.global::<Words>().t(words))
        };
        // The buttons take the mouse from the drag area under them.
        let place =
            |button: Option<Button>| div().size(tw(7.0)).when_some(button, |d, button| d.occlude().child(button));
        let back = step("title-back", "arrow_back", "titleBar.goBack")
            .on_click(cx.listener(|bar, _, _, cx| bar.parts.navigation.update(cx, Navigation::back)));
        let forward = step("title-forward", "arrow_forward", "titleBar.goForward")
            .on_click(cx.listener(|bar, _, _, cx| bar.parts.navigation.update(cx, Navigation::forward)));
        div()
            .flex_none()
            .flex()
            .items_center()
            .gap(tw(0.5))
            .child(place(can_back.then_some(back)))
            .child(place(can_forward.then_some(forward)))
    }
}

/// `WindowControlsContainer`: 46 px zones as Windows draws its caption buttons. Windows handles them
/// as its own (`WindowControlArea`), so the maximize zone opens Snap Layouts.
fn window_button(t: &Tokens, name: &'static str, size: f32, area: Option<WindowControlArea>) -> Stateful<Div> {
    let (hover_fill, hover_ink) =
        if area == Some(WindowControlArea::Close) { (t.danger, t.on_accent) } else { (t.surface_2, t.ink) };
    div()
        .id(name)
        .flex_none()
        .w(css(46.0))
        .h_full()
        .flex()
        .items_center()
        .justify_center()
        .text_color(t.ink_dim)
        .when_some(area, |d, area| d.window_control_area(area))
        // Takes the mouse from the title bar's drag area, which GPUI would answer first.
        .occlude()
        .hover(move |s| s.bg(hover_fill).text_color(hover_ink))
        .child(glyph(name, size, false))
}

impl Render for TitleBar {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = cx.global::<Tokens>().clone();
        let mark = self.parts.covers.stock(Stock::Logo, css(22.0), window);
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
        // The full screen has no pages to walk, stays where it is and has nothing to grow to: its
        // middle button gives the window back.
        let is_full = self.parts.shapes.read(cx).shape() == Shape::Full;
        let resize = match is_full {
            true => window_button(&t, "crop_square", 16.0, None).on_click(self.leave_full_screen()),
            false => window_button(&t, "crop_square", 16.0, Some(WindowControlArea::Max)),
        };
        let leave = is_full.then(|| {
            Button::new("leave-full-screen")
                .icon("close_fullscreen")
                .variant(Variant::TitleSquare)
                .tooltip(cx.global::<Words>().t("player.goToMainPlayer"))
                .on_click(self.leave_full_screen())
        });
        let bar = div().id("title-bar").relative().flex_none().h(tw(12.0)).w_full().flex();
        let bar = match is_full {
            true => bar,
            false => bar.bg(t.chrome).window_control_area(WindowControlArea::Drag),
        };
        bar.child(left)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .flex()
                    .items_center()
                    .gap(tw(3.0))
                    .pl(tw(3.0))
                    .when(!is_full, |d| d.child(self.steps(cx)).child(self.search.clone())),
            )
            .child(
                div()
                    .flex_none()
                    .flex()
                    .h_full()
                    .items_center()
                    // The empty indicators: `gap-1` and `mr-1`.
                    .pl(tw(1.0) + tw(1.0))
                    .children(self.offline(&t, cx))
                    .children(leave.map(|leave| div().mr(tw(2.0)).child(leave)))
                    .child(window_button(&t, "remove", 18.0, Some(WindowControlArea::Min)))
                    .child(resize)
                    .child(window_button(&t, "close", 18.0, Some(WindowControlArea::Close))),
            )
    }
}
