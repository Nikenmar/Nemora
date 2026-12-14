//! Scenes for the renderer items (docs/gpui/02-renderer.md, section 7). Each scene draws one thing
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
    let path = assets.join(name);
    let image = image::open(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    Ok(render_image(image.to_rgba8()))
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

impl Render for RoundedMask {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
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

fn main() {
    let args = match parse(std::env::args().skip(1)) {
        Ok(args) => args,
        Err(message) => {
            eprintln!("{message}");
            std::process::exit(2);
        }
    };
    let scene = match args.scene.as_str() {
        "r8" => match (picture(&args.assets, "a.png"), picture(&args.assets, "b.png")) {
            (Ok(a), Ok(b)) => RoundedMask { a, b },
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
            capture::arm(window, capture.clone());
            cx.new(|_| scene)
        })
        .detach_and_log_err(cx);
    });
}
