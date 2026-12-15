//! `ui/LibraryWelcome.tsx`: what stands where the songs will be, before there are any.

use gpui_kit::*;

use crate::css::{ZOOM, css, tw};
use crate::parts::Parts;
use crate::primitives::balanced::balanced;
use crate::primitives::scrollbar::ROOM;
use crate::primitives::sleeve::sleeve;
use crate::primitives::{Button, Size, Variant, text, tracked};
use crate::prompts::add_folders;
use crate::shell;
use crate::theme::Tokens;
use crate::words::Words;

/// It takes the whole page.
#[derive(IntoElement)]
pub struct Welcome {
    parts: Parts,
}

impl Welcome {
    pub fn new(parts: &Parts) -> Self {
        Self { parts: parts.clone() }
    }
}

/// The waves on the jacket, drawn in a square of 160 by 160.
fn waves() -> impl IntoElement {
    canvas(
        |_, _, _| {},
        |bounds, _, window, _| {
            let unit = bounds.size.width / 160.0;
            let at = |x: f32, y: f32| bounds.origin + point(unit * x, unit * y);
            for line in 0..32 {
                let line = line as f32;
                let mut path = PathBuilder::stroke(unit * 0.8);
                path.move_to(at(-2.0, 48.0 + line * 3.0));
                path.cubic_bezier_to(
                    at(162.0, 14.0 + line * 4.0),
                    at(60.0, -60.0 + line * 7.0),
                    at(90.0, 198.0 - line * 5.0),
                );
                if let Ok(path) = path.build() {
                    window.paint_path(path, rgb(0xe4fdff));
                }
            }
        },
    )
    .size_full()
}

/// The sleeve of no album yet.
fn cover(side: Pixels, t: &Tokens) -> Div {
    let hex = |value: u32| Hsla::from(rgba(value));
    let sky = css_linear_gradient(
        142.0,
        &css_color_stops(&[(hex(0x10183fff), Some(0.08)), (hex(0x2455cfff), Some(0.6)), (hex(0x7aaaffff), None)]),
    );
    let sea = css_radial_gradient(
        RadialShape::Ellipse,
        RadialExtent::FarthestCorner,
        (GradientLength::Fraction(0.86), GradientLength::Fraction(0.94)),
        &css_color_stops(&[(hex(0x55d3dcff), None), (hex(0x55d3dc00), Some(0.63))]),
    );
    let shadow = |right: f32, down: f32, blur: f32, ink: Hsla| {
        BoxShadow::new(css(right), css(down), ink).blur_radius(css(blur) / 2.0)
    };
    let shadows = vec![
        shadow(0.0, 10.0, 24.0, hex(0x00000066)).spread_radius(css(-8.0)),
        shadow(4.0, 0.0, 10.0, hex(0x00000044)),
        shadow(0.0, 0.0, 100.0, Rgba { a: 0.26, ..t.echo }.into()),
    ];
    let layer = || div().absolute().inset_0();
    let inside = layer().child(layer().bg(sky)).child(layer().bg(sea)).child(waves());
    sleeve(side, inside, shadows)
}

impl RenderOnce for Welcome {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let (t, words) = (cx.global::<Tokens>().clone(), cx.global::<Words>().clone());
        let view = window.viewport_size();
        let side = (view.height * 0.19).clamp(css(110.0), css(204.0));
        // 3cqw, in CSS pixels.
        let width = view.width - shell::Size::of(window).sidebar() - css(26.0) - tw(4.0) - px(ROOM);
        let title = (f32::from(width) / ZOOM * 0.03).clamp(26.0, 40.0);
        let hint = balanced(&words.t("homePage.emptyHint"), css(15.0), &window.text_style().font(), css(416.0), window);
        let line = |line: SharedString| text(line, 15.0, 20.0, 400.0, t.ink_dim);
        let add = Button::new("welcome-add")
            .label(words.t("foldersPage.addFolder"))
            .icon("create_new_folder")
            .variant(Variant::Primary)
            .size(Size::Large)
            .on_click(move |_, window, cx| add_folders::show(&self.parts, window, cx));
        div()
            .size_full()
            .pt(tw(4.0))
            .pb(tw(8.0))
            .pl(css(26.0))
            .pr(tw(4.0) + px(ROOM))
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .child(cover(side, &t).mb(tw(8.0)))
            .child(tracked(text(words.t("homePage.empty"), title, title * 1.1, 650.0, t.ink), -0.04))
            .child(div().mt(tw(3.0)).flex().flex_col().items_center().children(hint.lines.into_iter().map(line)))
            .child(div().mt(tw(6.0)).child(add))
    }
}
