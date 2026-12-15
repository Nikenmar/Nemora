//! Pictures the application makes of its own elements, such as the card of a moment: what
//! `html-to-image` is in the web view.
//!
//! The content is drawn anew at the size the picture asks for, so its letters are as sharp as the
//! picture is large. It takes a window of its own, which is never shown and gone right after.

use anyhow::{Context as _, Result};
use gpui_kit::*;
use image::RgbaImage;
use image::imageops::crop_imm;

/// Draws the content with this many logical pixels for each of its own.
type Content = Box<dyn Fn(f32, &mut Window, &mut App) -> AnyElement>;

/// Draws `content`, `size` pixels large, with `ratio` pixels of the picture for each of them.
/// `display` is the screen whose scale the window takes.
///
/// The window draws its first frame while it opens, and that is the picture.
pub async fn draw(
    size: Size<f32>,
    ratio: f32,
    (display_id, scale_factor): (Option<DisplayId>, f32),
    content: impl Fn(f32, &mut Window, &mut App) -> AnyElement + 'static,
    cx: &mut AsyncApp,
) -> Result<RgbaImage> {
    let side = |length: f32| px((length * ratio / scale_factor).ceil());
    let bounds = Bounds::new(Point::default(), gpui_kit::size(side(size.width), side(size.height)));
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        display_id,
        titlebar: None,
        kind: WindowKind::PopUp,
        show: false,
        focus: false,
        window_background: WindowBackgroundAppearance::Transparent,
        ..Default::default()
    };
    let canvas = Canvas { size, ratio, content: Box::new(content) };
    let window = cx.update(|cx| cx.open_window(options, |_, cx| cx.new(|_| canvas))).await?;
    window.update(cx, |canvas, window, _| {
        let frame = window.render_to_image().context("read the picture back");
        let scale = canvas.scale(window) * window.scale_factor();
        window.remove_window();
        let side = |length: f32| (length * scale).round() as u32;
        let mut picture = crop_imm(&frame?, 0, 0, side(size.width), side(size.height)).to_image();
        picture.pixels_mut().for_each(straighten);
        Ok(picture)
    })?
}

/// The renderer's colours are multiplied by their alpha; a picture's are not.
fn straighten(pixel: &mut image::Rgba<u8>) {
    let [channels @ .., alpha] = &mut pixel.0;
    if !matches!(alpha, 0 | 255) {
        let alpha = u32::from(*alpha);
        channels
            .iter_mut()
            .for_each(|channel| *channel = ((u32::from(*channel) * 255 + alpha / 2) / alpha).min(255) as u8);
    }
}

struct Canvas {
    size: Size<f32>,
    ratio: f32,
    content: Content,
}

impl Canvas {
    /// Windows makes no window larger than its screens: a picture that does not fit is smaller.
    fn scale(&self, window: &Window) -> f32 {
        let room = window.viewport_size();
        (self.ratio / window.scale_factor())
            .min(f32::from(room.width) / self.size.width)
            .min(f32::from(room.height) / self.size.height)
    }
}

impl Render for Canvas {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div().size_full().flex().items_start().child((self.content)(self.scale(window), window, cx))
    }
}

#[cfg(test)]
mod tests {
    use super::straighten;

    #[test]
    fn a_see_through_pixel_gets_its_colour_back() {
        for (drawn, told) in [([50, 25, 0, 128], [100, 50, 0, 128]), ([9, 8, 7, 255], [9, 8, 7, 255]), ([0; 4], [0; 4])]
        {
            let mut pixel = image::Rgba(drawn);
            straighten(&mut pixel);
            assert_eq!(pixel.0, told);
        }
    }
}
