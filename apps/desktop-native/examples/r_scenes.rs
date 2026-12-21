//! Scenes for what the fork of GPUI adds to the renderer (tools/gpui-parity/README.md).
//! Each scene draws one thing
//! the web view needs from the renderer; `tools/gpui-parity/r_scenes/<scene>.html` draws the same in
//! Edge, and `tools/gpui-parity/r_scene.py` photographs both and compares them.
//!
//!     cargo run --features parity --example r_scenes -- --scene r8 --assets <dir> --capture <png>
//!
//! `--assets` is the folder the runner writes the scene's pictures to (`a.png`, `b.png`), so both
//! sides show the same pixels.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use gpui_kit::*;
use nemora_desktop_native::capture;
use nemora_desktop_native::filter::{self, Filter, Filtered};
use nemora_desktop_native::fonts::{self, SANS};
use nemora_desktop_native::gradient::render_image;

const SIZE: (f32, f32) = (800.0, 600.0);

struct Args {
    scene: String,
    assets: PathBuf,
    capture: Option<PathBuf>,
}

fn parse(mut raw: impl Iterator<Item = String>) -> Result<Args, String> {
    let (mut scene, mut assets, mut capture) = (None, None, None);
    while let Some(arg) = raw.next() {
        match arg.as_str() {
            "--scene" => scene = raw.next(),
            "--assets" => assets = raw.next().map(PathBuf::from),
            "--capture" => capture = raw.next().map(PathBuf::from),
            other => return Err(format!("unknown argument {other}")),
        }
    }
    Ok(Args {
        scene: scene.ok_or("--scene takes a scene name")?,
        assets: assets.ok_or("--assets takes the folder of the scene's pictures")?,
        capture,
    })
}

fn picture(assets: &Path, name: &str) -> Result<Arc<RenderImage>, String> {
    Ok(render_image(pixels(assets, name)?))
}

fn pixels(assets: &Path, name: &str) -> Result<image::RgbaImage, String> {
    let path = assets.join(name);
    let image = image::open(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    Ok(image.to_rgba8())
}

/// R8: children clipped to a parent's rounded corners (`overflow: hidden` with `border-radius`).
struct RoundedMask {
    a: Arc<RenderImage>,
    b: Arc<RenderImage>,
}

fn stripes(horizontal: bool, size: f32, count: usize, colors: [u32; 2]) -> Div {
    let mut container = if horizontal { div().flex().flex_col() } else { div().flex().flex_row() }.size_full();
    for i in 0..count {
        let stripe = div().bg(rgb(colors[i % 2]));
        container = container.child(if horizontal { stripe.w_full().h(px(size)) } else { stripe.h_full().w(px(size)) });
    }
    container
}

fn card(left: f32, top: f32, width: f32, height: f32) -> Div {
    div().absolute().left(px(left)).top(px(top)).w(px(width)).h(px(height)).overflow_hidden()
}

impl RoundedMask {
    fn view(&self) -> Div {
        div()
            .size_full()
            .relative()
            .bg(rgb(0x101014))
            // Quads and text against a 24 px radius.
            .child(
                card(40.0, 40.0, 320.0, 200.0)
                    .rounded(px(24.0))
                    .bg(rgb(0x20202c))
                    .child(stripes(true, 20.0, 10, [0xe0405a, 0x40a0e0]))
                    .child(
                        div()
                            .absolute()
                            .left(px(-4.0))
                            .top(px(-6.0))
                            .font_family(SANS)
                            .font_weight(FontWeight::BOLD)
                            .text_size(px(64.0))
                            .line_height(px(64.0))
                            .text_color(rgb(0xffffff))
                            .child("Rounded"),
                    ),
            )
            // A picture inside a 3 px border: the clip follows the padding box, radius 20 - 3.
            .child(
                card(400.0, 40.0, 320.0, 200.0)
                    .rounded(px(20.0))
                    .border(px(3.0))
                    .border_color(rgb(0x8080ff))
                    .child(img(self.a.clone()).w(px(314.0)).h(px(194.0))),
            )
            // A rounded box inside a rounded box, and a square in the outer corner.
            .child(
                card(40.0, 300.0, 320.0, 240.0)
                    .rounded(px(40.0))
                    .bg(rgb(0x303040))
                    .child(div().absolute().left(px(-20.0)).top(px(-20.0)).size(px(80.0)).bg(rgb(0xffffff)))
                    .child(card(16.0, 16.0, 288.0, 208.0).rounded(px(12.0)).child(stripes(
                        false,
                        24.0,
                        12,
                        [0xf0c040, 0x40c080],
                    ))),
            )
            // Only the top corners rounded, over a picture.
            .child(
                card(400.0, 300.0, 320.0, 240.0)
                    .rounded_t(px(32.0))
                    .child(img(self.b.clone()).w(px(320.0)).h(px(240.0))),
            )
    }
}

/// R2: `backdrop-filter: blur()` at the widths the web view uses, and the menus' `blur(26px)
/// saturate(1.7)`, over stripes, a picture and text.
struct Backdrop {
    b: Arc<RenderImage>,
}

impl Backdrop {
    fn view(&self) -> Div {
        let panel = |left: f32, top: f32, width: f32, height: f32| {
            div().absolute().left(px(left)).top(px(top)).w(px(width)).h(px(height))
        };
        let mut stripes = div().absolute().inset_0().flex();
        for i in 0..25 {
            stripes =
                stripes.child(div().flex_none().w(px(32.0)).h_full().bg(rgb([0xe0405a, 0xf0f0f0, 0x2050c0][i % 3])));
        }
        let glass = rgba(0xffffff26);
        div()
            .size_full()
            .relative()
            .bg(rgb(0x101014))
            .child(stripes)
            .child(img(self.b.clone()).absolute().left(px(440.0)).top(px(300.0)).w(px(320.0)).h(px(240.0)))
            .child(
                div()
                    .absolute()
                    .left(px(60.0))
                    .top(px(330.0))
                    .font_family(SANS)
                    .font_weight(FontWeight::BOLD)
                    .text_size(px(96.0))
                    .line_height(px(96.0))
                    .text_color(rgb(0x101014))
                    .child("Glass"),
            )
            .child(panel(40.0, 40.0, 220.0, 160.0).rounded(px(16.0)).bg(glass).backdrop_blur(px(4.0)))
            .child(panel(290.0, 40.0, 220.0, 160.0).rounded(px(16.0)).bg(glass).backdrop_blur(px(8.0)))
            .child(panel(540.0, 40.0, 220.0, 160.0).rounded(px(16.0)).bg(glass).backdrop_blur(px(12.0)))
            .child(
                panel(40.0, 260.0, 600.0, 300.0)
                    .rounded(px(12.0))
                    .bg(rgba(0x14141c8c))
                    .backdrop_blur(px(26.0))
                    .backdrop_saturate(1.7),
            )
    }
}

/// R4: the CSS gradients the web view uses, with their own stops and geometry.
struct Gradients;

/// A CSS colour from 0-255 channels and a 0-1 alpha.
fn color(r: u8, g: u8, b: u8, a: f32) -> Hsla {
    Rgba { r: r as f32 / 255.0, g: g as f32 / 255.0, b: b as f32 / 255.0, a }.into()
}

/// A CSS hex colour, `#rrggbbaa`.
fn hex(value: u32) -> Hsla {
    rgba(value).into()
}

fn stops(list: &[(Hsla, Option<f32>)]) -> Vec<LinearColorStop> {
    css_color_stops(list)
}

fn layer(left: f32, top: f32, width: f32, height: f32, background: Background) -> Div {
    div().absolute().left(px(left)).top(px(top)).w(px(width)).h(px(height)).bg(background)
}

fn fill(background: Background) -> Div {
    div().absolute().inset_0().bg(background)
}

fn fraction(x: f32, y: f32) -> (GradientLength, GradientLength) {
    (GradientLength::Fraction(x), GradientLength::Fraction(y))
}

impl Gradients {
    fn view(&self) -> Div {
        let clear = hex(0x00000000);
        let degrees = |value: f32| Some(value / 360.0);
        div()
            .size_full()
            .relative()
            .bg(rgb(0x181c24))
            // home.css: the gradient of the hero's mask-image (R10), drawn here as a fill over a flat colour.
            .child(layer(20.0, 20.0, 240.0, 170.0, rgb(0x3a7bd5).into()))
            .child(layer(
                20.0,
                20.0,
                240.0,
                170.0,
                css_linear_gradient(
                    100.0,
                    &stops(&[(hex(0x000000ff), Some(0.14)), (color(0, 0, 0, 0.19), Some(0.40)), (clear, Some(0.95))]),
                ),
            ))
            // LibraryWelcome.css: a radial glow over a three-stop linear gradient.
            .child(
                layer(
                    280.0,
                    20.0,
                    240.0,
                    170.0,
                    css_linear_gradient(
                        142.0,
                        &stops(&[
                            (hex(0x10183fff), Some(0.08)),
                            (hex(0x2455cfff), Some(0.60)),
                            (hex(0x7aaaffff), None),
                        ]),
                    ),
                )
                .rounded(px(16.0))
                .child(
                    fill(css_radial_gradient(
                        RadialShape::Ellipse,
                        RadialExtent::FarthestCorner,
                        fraction(0.86, 0.94),
                        &stops(&[(hex(0x55d3dcff), None), (clear, Some(0.63))]),
                    ))
                    .rounded(px(16.0)),
                ),
            )
            // Genre.tsx: a colour to 55% of it mixed with black.
            .child(
                layer(
                    540.0,
                    20.0,
                    240.0,
                    170.0,
                    css_linear_gradient(135.0, &stops(&[(hex(0xd0508aff), None), (hex(0x722c4cff), None)])),
                )
                .rounded(px(12.0)),
            )
            // CoverGlow.tsx: two offset ellipses, the first on top.
            .child(
                layer(
                    20.0,
                    210.0,
                    360.0,
                    170.0,
                    css_radial_gradient(
                        RadialShape::Ellipse,
                        RadialExtent::Size(GradientLength::Fraction(0.45), GradientLength::Fraction(0.80)),
                        fraction(1.0, -0.20),
                        &stops(&[(color(64, 160, 224, 0.36), None), (clear, Some(0.70))]),
                    ),
                )
                .child(fill(css_radial_gradient(
                    RadialShape::Ellipse,
                    RadialExtent::Size(GradientLength::Fraction(0.70), GradientLength::Fraction(1.0)),
                    fraction(0.18, -0.12),
                    &stops(&[(color(224, 112, 64, 0.6), None), (clear, Some(0.72))]),
                ))),
            )
            // AmbientLayer.tsx: closest-side.
            .child(layer(
                400.0,
                210.0,
                180.0,
                170.0,
                css_radial_gradient(
                    RadialShape::Ellipse,
                    RadialExtent::ClosestSide,
                    fraction(0.5, 0.5),
                    &stops(&[(hex(0xe0a030ff), None), (clear, None)]),
                ),
            ))
            // MomentCard.tsx: radii in pixels.
            .child(
                layer(
                    600.0,
                    210.0,
                    180.0,
                    170.0,
                    css_radial_gradient(
                        RadialShape::Ellipse,
                        RadialExtent::Size(GradientLength::Pixels(px(208.0)), GradientLength::Pixels(px(128.0))),
                        fraction(0.15, 0.0),
                        &stops(&[(color(160, 96, 240, 0.7), None), (clear, Some(0.75))]),
                    ),
                )
                .rounded(px(12.0)),
            )
            // SongControlsContainer.tsx: a colour fading out by 46%.
            .child(layer(
                20.0,
                400.0,
                240.0,
                180.0,
                css_linear_gradient(90.0, &stops(&[(color(80, 200, 120, 0.5), None), (clear, Some(0.46))])),
            ))
            // albumSleeve.css: the sleeve's edge highlight.
            .child(layer(280.0, 400.0, 240.0, 180.0, rgb(0x6a5a8c).into()))
            .child(layer(
                280.0,
                400.0,
                240.0,
                180.0,
                css_linear_gradient(
                    90.0,
                    &stops(&[
                        (hex(0xffffff22), None),
                        (clear, Some(0.01)),
                        (hex(0x00000022), Some(0.024)),
                        (hex(0xffffff22), Some(0.03)),
                        (clear, Some(0.04)),
                    ]),
                ),
            ))
            // albumSleeve.css: the compact disc, rings over a conic sheen.
            .child(
                layer(
                    560.0,
                    400.0,
                    180.0,
                    180.0,
                    css_conic_gradient(
                        8.0,
                        fraction(0.5, 0.5),
                        &stops(&[
                            (hex(0x9da6bdff), None),
                            (hex(0xeef4ffff), degrees(33.0)),
                            (hex(0xa4a8beff), degrees(48.0)),
                            (hex(0xb6eddcff), degrees(57.0)),
                            (hex(0xe1e6acff), degrees(62.0)),
                            (hex(0xf9bda9ff), degrees(66.0)),
                            (hex(0xd593c8ff), degrees(70.0)),
                            (hex(0x9d97eaff), degrees(75.0)),
                            (hex(0x75c9faff), degrees(81.0)),
                            (hex(0xb5c9ccff), degrees(90.0)),
                            (hex(0xf4f9ffff), degrees(115.0)),
                            (hex(0x9098afff), degrees(140.0)),
                            (hex(0x8b94acff), degrees(158.0)),
                            (hex(0xb6cdd9ff), degrees(164.0)),
                            (hex(0xeef1ffff), degrees(177.0)),
                            (hex(0x9da6bdff), None),
                        ]),
                    ),
                )
                .rounded_full()
                .child(
                    fill(css_radial_gradient(
                        RadialShape::Circle,
                        RadialExtent::FarthestCorner,
                        fraction(0.5, 0.5),
                        &stops(&[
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
                    ))
                    .rounded_full(),
                ),
            )
    }
}

/// R3: CSS `filter` on pictures and a shape, filtered once on the CPU.
struct Filters {
    hero: Filtered,
    sleeve: Filtered,
    mini_player: Filtered,
    darker: Filtered,
    grey: Filtered,
    glow: Filtered,
    loose: Filtered,
}

impl Filters {
    fn new(a: &image::RgbaImage, b: &image::RgbaImage) -> Self {
        let blur = |sigma: f32| Filter { blur: sigma, ..Filter::default() };
        Self {
            hero: filter::apply(&filter::cover(b, 360, 200), Filter { saturate: 1.2, ..blur(56.0) }),
            sleeve: filter::apply(&filter::cover(b, 180, 200), Filter { saturate: 1.4, ..blur(34.0) }),
            mini_player: filter::apply(&filter::cover(a, 180, 200), Filter { brightness: 0.25, ..blur(16.0) }),
            darker: filter::apply(&filter::cover(a, 180, 180), Filter { brightness: 0.5, ..Filter::default() }),
            grey: filter::apply(&filter::cover(b, 180, 180), Filter { grayscale: 1.0, ..Filter::default() }),
            glow: filter::apply(&filter::rounded_box(200, 200, 100.0, [90, 220, 200, 128]), blur(40.0)),
            loose: filter::apply(&filter::cover(a, 160, 100), blur(8.0)),
        }
    }

    fn view(&self) -> Div {
        let at = |x: f32, y: f32, w: f32, h: f32| Bounds { origin: point(px(x), px(y)), size: size(px(w), px(h)) };
        let local = |w: f32, h: f32| at(0.0, 0.0, w, h);
        let clip = |x: f32, y: f32, w: f32, h: f32| card(x, y, w, h);
        div()
            .size_full()
            .relative()
            .bg(rgb(0x181c24))
            .child(
                clip(20.0, 20.0, 360.0, 200.0)
                    .bg(rgb(0x2a3140))
                    .child(filter::view(&self.hero, local(360.0, 200.0), 1.0, 1.25).opacity(0.45)),
            )
            .child(
                clip(400.0, 20.0, 180.0, 200.0)
                    .child(filter::view(&self.sleeve, local(180.0, 200.0), 1.0, 1.3).opacity(0.68)),
            )
            .child(clip(600.0, 20.0, 180.0, 200.0).child(filter::view(
                &self.mini_player,
                local(180.0, 200.0),
                1.0,
                1.0,
            )))
            .child(filter::view(&self.darker, at(20.0, 260.0, 180.0, 180.0), 1.0, 1.0))
            .child(filter::view(&self.grey, at(220.0, 260.0, 180.0, 180.0), 1.0, 1.0).opacity(0.45))
            .child(filter::view(&self.glow, at(480.0, 260.0, 200.0, 200.0), 1.0, 1.0))
            .child(filter::view(&self.loose, at(80.0, 470.0, 160.0, 100.0), 1.0, 1.0))
    }
}

/// R7: compositing groups: a part of the window moved, scaled, turned, blurred or let through as one
/// picture.
struct Groups {
    a: Arc<RenderImage>,
    b: Arc<RenderImage>,
}

impl Groups {
    fn view(&self) -> Div {
        let at = |left: f32, top: f32, width: f32, height: f32| {
            div().absolute().left(px(left)).top(px(top)).w(px(width)).h(px(height))
        };
        let mut stripes = at(0.0, 260.0, 800.0, 180.0).flex();
        for i in 0..20 {
            stripes = stripes.child(div().flex_none().w(px(40.0)).h_full().bg(rgb([0x2a3350, 0x39456b][i % 2])));
        }
        let degrees = |value: f32| radians(value.to_radians());
        div()
            .size_full()
            .relative()
            .bg(rgb(0x181c24))
            .child(stripes)
            // Boxes over one another, let through together: no box shows through the next.
            .child(
                group(
                    at(40.0, 40.0, 200.0, 160.0)
                        .child(at(0.0, 0.0, 140.0, 120.0).bg(rgb(0xe0405a)).rounded(px(16.0)))
                        .child(at(60.0, 40.0, 140.0, 120.0).bg(rgb(0x40a0e0)).rounded(px(16.0))),
                )
                .opacity(0.5),
            )
            // albumSleeve.css: a sleeve under rotate and translate.
            .child(
                group(
                    at(310.0, 50.0, 160.0, 160.0)
                        .child(img(self.a.clone()).size(px(160.0)).object_fit(ObjectFit::Fill).rounded(px(8.0))),
                )
                .shift(point(px(12.0), px(-6.0)))
                .turn(degrees(-12.0))
                .scale(1.05),
            )
            // A part of a rounded clip, scaled around its corner.
            .child(
                at(560.0, 30.0, 200.0, 200.0).overflow_hidden().rounded(px(32.0)).bg(rgb(0x2a3140)).child(
                    group(
                        at(20.0, 20.0, 200.0, 200.0)
                            .bg(rgb(0xf0c040))
                            .child(at(20.0, 20.0, 80.0, 80.0).bg(rgb(0x303040)).rounded_full()),
                    )
                    .origin(0.0, 0.0)
                    .scale(1.2),
                ),
            )
            // LyricLine: what is drawn every frame, under a blur.
            .child(
                group(
                    at(40.0, 300.0, 220.0, 60.0)
                        .child(at(0.0, 0.0, 220.0, 60.0).bg(rgb(0x90e0c0)).rounded(px(12.0)))
                        .child(at(20.0, 20.0, 180.0, 20.0).bg(rgb(0x101014))),
                )
                .blur(px(2.0))
                .opacity(0.6),
            )
            // A group in a group.
            .child(
                group(
                    at(330.0, 300.0, 180.0, 110.0).bg(rgb(0x722c4c)).rounded(px(12.0)).child(
                        group(
                            at(20.0, 20.0, 80.0, 70.0)
                                .child(at(0.0, 0.0, 60.0, 50.0).bg(rgb(0xffffff)))
                                .child(at(20.0, 20.0, 60.0, 50.0).bg(rgb(0x7aaaff))),
                        )
                        .opacity(0.6)
                        .scale_xy(0.8, 1.1),
                    ),
                )
                .turn(degrees(8.0)),
            )
            // A popover coming in: a blur behind a box that is scaled and let through.
            .child(
                group(
                    at(580.0, 290.0, 180.0, 140.0)
                        .bg(rgba(0x14141c8c))
                        .rounded(px(12.0))
                        .backdrop_blur(px(26.0))
                        .backdrop_saturate(1.7),
                )
                .scale(0.96)
                .opacity(0.7),
            )
            // A shadow squeezed along one axis.
            .child(
                group(at(60.0, 480.0, 200.0, 80.0).bg(rgb(0x50c878)).rounded(px(20.0)).shadow(vec![BoxShadow {
                    color: hsla(0.0, 0.0, 0.0, 0.5),
                    offset: point(px(0.0), px(8.0)),
                    blur_radius: px(24.0),
                    spread_radius: px(0.0),
                    inset: false,
                }]))
                .scale_xy(0.5, 1.0),
            )
            // Half a pixel aside.
            .child(group(at(330.0, 480.0, 160.0, 80.0).bg(rgb(0xd0508a))).shift(point(px(0.5), px(0.25))))
            // A picture blurred as it leaves.
            .child(
                group(
                    at(560.0, 470.0, 160.0, 100.0)
                        .child(img(self.b.clone()).absolute().size_full().object_fit(ObjectFit::Fill)),
                )
                .blur(px(8.0))
                .opacity(0.8),
            )
    }
}

/// R12: text in other scripts in the view's font, and right-to-left text in left-to-right
/// paragraphs; the last two lines take their direction from their first strong character. In the
/// view's language: `r12-zh` is the scene in Simplified Chinese, which orders the fallbacks otherwise.
struct Texts(&'static str);

const TEXTS: [&str; 12] = [
    "夜に駆ける 君の知らない物語",
    "LiSA 紅蓮華 (TV size)",
    "晴天 周杰伦 稻香 七里香",
    "봄날 방탄소년단 아이유 밤편지",
    "مرحبا بالعالم",
    "Track 7: أغنية الليل (Remix)",
    "שיר השירים",
    "तुम ही हो अरिजीत सिंह",
    "ขอบคุณมาก",
    "Кино: Группа крови, 1988",
    "Ελληνικά τραγούδια",
    "♥ ★ ♪ © ™ € №",
];

/// Paragraphs that take their direction from their first strong character, and whether an
/// alignment is set on them (`text-align: left`, which `start` would not be).
const PLAINTEXT: [(&str, bool); 4] = [
    ("أغنية الليل، الجزء 2.", false),
    ("أغنية Night Song 3", false),
    ("Song 3: أغنية الليل", false),
    ("أغنية الليل، الجزء 2.", true),
];

impl Texts {
    fn view(&self) -> Div {
        let line = |index: usize, text: &'static str| {
            div()
                .absolute()
                .left(px(20.0))
                .top(px(12.0 + 36.0 * index as f32))
                .w(px(760.0))
                .h(px(28.0))
                .whitespace_nowrap()
                .font_family(SANS)
                .text_size(px(18.0))
                .line_height(px(28.0))
                .text_color(rgb(0xe8eaf0))
                .child(text)
        };
        let lines = TEXTS.iter().enumerate().map(|(index, text)| line(index, text));
        let plaintext = PLAINTEXT.iter().enumerate().map(|(index, (text, is_left))| {
            let mut line = line(TEXTS.len() + index, text);
            line.text_style().plaintext = Some(true);
            if *is_left { line.text_left() } else { line }
        });
        // The window's root gives its text the view's fallbacks (`fonts::sans`).
        let mut root = div();
        root.text_style().font_fallbacks = Some(fonts::fallbacks(self.0));
        root.size_full().bg(rgb(0x181c24)).children(lines).children(plaintext)
    }
}

enum Scene {
    R8(RoundedMask),
    R2(Backdrop),
    R4(Gradients),
    R3(Box<Filters>),
    R7(Groups),
    R12(Texts),
}

impl Render for Scene {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        match self {
            Scene::R8(scene) => scene.view(),
            Scene::R2(scene) => scene.view(),
            Scene::R4(scene) => scene.view(),
            Scene::R3(scene) => scene.view(),
            Scene::R7(scene) => scene.view(),
            Scene::R12(scene) => scene.view(),
        }
    }
}

fn main() {
    let args = match parse(std::env::args().skip(1)) {
        Ok(args) => args,
        Err(message) => {
            eprintln!("{message}");
            std::process::exit(2);
        }
    };
    let pictures = || match (picture(&args.assets, "a.png"), picture(&args.assets, "b.png")) {
        (Ok(a), Ok(b)) => (a, b),
        (Err(message), _) | (_, Err(message)) => {
            eprintln!("{message}");
            std::process::exit(1);
        }
    };
    let scene = match args.scene.as_str() {
        "r8" => {
            let (a, b) = pictures();
            Scene::R8(RoundedMask { a, b })
        }
        "r7" => {
            let (a, b) = pictures();
            Scene::R7(Groups { a, b })
        }
        "r2" => Scene::R2(Backdrop { b: pictures().1 }),
        "r4" => Scene::R4(Gradients),
        "r12" => Scene::R12(Texts("en")),
        "r12-zh" => Scene::R12(Texts("zh-CN")),
        "r3" => match (pixels(&args.assets, "a.png"), pixels(&args.assets, "b.png")) {
            (Ok(a), Ok(b)) => Scene::R3(Box::new(Filters::new(&a, &b))),
            (Err(message), _) | (_, Err(message)) => {
                eprintln!("{message}");
                std::process::exit(1);
            }
        },
        other => {
            eprintln!("no scene {other}");
            std::process::exit(2);
        }
    };
    let capture = args.capture;

    gpui_kit::application().run(move |cx| {
        gpui_kit::init(cx);
        gpui_kit::set_fractional_layout(true);
        cx.set_text_rendering_mode(TextRenderingMode::Grayscale);
        if let Err(message) = fonts::load(cx) {
            eprintln!("{message}");
            std::process::exit(1);
        }
        let bounds = Bounds::centered(None, size(px(SIZE.0), px(SIZE.1)), cx);
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            titlebar: Some(TitlebarOptions {
                title: Some("R scene".into()),
                appears_transparent: true,
                ..Default::default()
            }),
            ..Default::default()
        };
        gpui_kit::open_window(options, cx, move |window, cx| {
            capture::arm(window, capture.clone(), Vec::new(), None, cx);
            cx.new(|_| scene)
        })
        .detach_and_log_err(cx);
    });
}
