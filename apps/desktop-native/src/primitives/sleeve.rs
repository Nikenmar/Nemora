//! `ui/albumSleeve.css`: a disc looking out of its jacket.

use gpui_kit::*;

use crate::css::css;

/// A disc of this height in a jacket with this inside, under the jacket's own shadows. The disc is
/// `out` of the way out of the jacket that the mouse takes it on Home: a tenth of itself to the
/// right, turned by 24°.
pub fn sleeve(side: Pixels, inside: impl IntoElement, shadows: Vec<BoxShadow>, out: f32) -> Div {
    let jacket = div()
        .absolute()
        .top_0()
        .left_0()
        .size(side)
        .overflow_hidden()
        .rounded_tl(side * 0.04)
        .rounded_bl(side * 0.04)
        .rounded_tr(side * 0.03)
        .rounded_br(side * 0.03)
        .shadow(shadows);
    div()
        .relative()
        .flex_none()
        .w(side * 1.36)
        .h(side)
        .child(
            group(disc(side * 0.96).absolute().right_0().top(side * 0.02))
                .shift(point(side * 0.96 * 0.1 * out, Pixels::ZERO))
                .turn(radians((24.0 * out).to_radians())),
        )
        .child(jacket.child(inside).child(spine(side)))
}

fn hex(value: u32) -> Hsla {
    rgba(value).into()
}

fn fraction(x: f32, y: f32) -> (GradientLength, GradientLength) {
    (GradientLength::Fraction(x), GradientLength::Fraction(y))
}

/// The light on the fold of the jacket, and on its edges.
fn spine(side: Pixels) -> Div {
    let light = css_linear_gradient(
        90.0,
        &css_color_stops(&[
            (hex(0xffffff22), None),
            (hex(0x00000000), Some(0.01)),
            (hex(0x00000022), Some(0.024)),
            (hex(0xffffff22), Some(0.03)),
            (hex(0x00000000), Some(0.04)),
        ]),
    );
    let edge = div()
        .absolute()
        .inset_0()
        .rounded_tl(side * 0.04)
        .rounded_bl(side * 0.04)
        .rounded_tr(side * 0.03)
        .rounded_br(side * 0.03)
        .border_1()
        .border_color(hex(0xffffff22));
    div().absolute().inset_0().bg(light).child(edge)
}

/// The disc: its bands of light, its rings and the clear hub.
pub fn disc(side: Pixels) -> Div {
    let turn = |degrees: f32| Some(degrees / 360.0);
    let bands = css_conic_gradient(
        8.0,
        fraction(0.5, 0.5),
        &css_color_stops(&[
            (hex(0x9da6bdff), None),
            (hex(0xeef4ffff), turn(33.0)),
            (hex(0xa4a8beff), turn(48.0)),
            (hex(0xb6eddcff), turn(57.0)),
            (hex(0xe1e6acff), turn(62.0)),
            (hex(0xf9bda9ff), turn(66.0)),
            (hex(0xd593c8ff), turn(70.0)),
            (hex(0x9d97eaff), turn(75.0)),
            (hex(0x75c9faff), turn(81.0)),
            (hex(0xb5c9ccff), turn(90.0)),
            (hex(0xf4f9ffff), turn(115.0)),
            (hex(0x9098afff), turn(140.0)),
            (hex(0x8b94acff), turn(158.0)),
            (hex(0xb6cdd9ff), turn(164.0)),
            (hex(0xeef1ffff), turn(177.0)),
            (hex(0x9da6bdff), None),
        ]),
    );
    let clear = hex(0x00000000);
    let rings = css_radial_gradient(
        RadialShape::Circle,
        RadialExtent::FarthestCorner,
        fraction(0.5, 0.5),
        &css_color_stops(&[
            (hex(0x222736ff), Some(0.08)),
            (hex(0xc6c9d5ff), Some(0.085)),
            (hex(0x565961ff), Some(0.095)),
            (hex(0xc5c6d2ff), Some(0.10)),
            (hex(0x5c6470ff), Some(0.19)),
            (clear, Some(0.20)),
            (clear, Some(0.23)),
            (hex(0x55555566), Some(0.24)),
            (hex(0x55555566), Some(0.248)),
            (clear, Some(0.25)),
            (clear, Some(0.674)),
            (hex(0xffffff88), Some(0.677)),
            (hex(0x383847ff), Some(0.688)),
            (hex(0xffffffaa), Some(0.693)),
            (clear, Some(0.70)),
        ]),
    );
    let shadow = BoxShadow::new(px(0.0), css(7.0), hex(0x0000003d)).blur_radius(css(18.0) / 2.0);
    let layer = || div().absolute().inset_0().rounded_full();
    div()
        .size(side)
        .rounded_full()
        .shadow(vec![shadow])
        .child(layer().bg(bands))
        .child(layer().bg(rings).border_1().border_color(hex(0xffffff99)))
}
