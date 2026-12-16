//! Pictures the application makes of its own elements, such as the card of a moment: what
//! `html-to-image` is in the web view.
//!
//! The content is drawn anew at the size the picture asks for, so its letters are as sharp as the
//! picture is large. It takes a window of its own, which is never shown and gone right after.

use std::rc::Rc;

use anyhow::{Context as _, Result, ensure};
use gpui_kit::*;
use image::RgbaImage;
use image::imageops::{crop_imm, replace};

/// Draws the content with this many logical pixels for each of its own.
type Content = Rc<dyn Fn(f32, &mut Window, &mut App) -> AnyElement>;

/// The screen whose scale a picture is drawn at. No window is larger than it.
#[derive(Clone, Copy)]
pub struct Screen {
    id: Option<DisplayId>,
    scale: f32,
    /// In device pixels.
    size: Size<u32>,
}

impl Screen {
    /// The one this window is on.
    pub fn of(window: &Window, cx: &App) -> Self {
        let (display, scale) = (window.display(cx), window.scale_factor());
        let room = display.as_ref().map_or_else(|| window.viewport_size(), |display| display.bounds().size);
        let size = room.map(|side| ((f32::from(side) * scale) as u32).max(1));
        Self { id: display.map(|display| display.id()), scale, size }
    }
}

/// Draws `content`, `size` pixels large, with `ratio` pixels of the picture for each of them. One
/// larger than the screen is drawn in pieces that are put together.
pub async fn draw(
    size: Size<f32>,
    ratio: f32,
    screen: Screen,
    content: impl Fn(f32, &mut Window, &mut App) -> AnyElement + 'static,
    cx: &mut AsyncApp,
) -> Result<RgbaImage> {
    let whole = size.map(|length| (length * ratio).round() as u32);
    let content: Content = Rc::new(content);
    let mut picture = RgbaImage::new(whole.width, whole.height);
    for y in (0..whole.height).step_by(screen.size.height as usize) {
        for x in (0..whole.width).step_by(screen.size.width as usize) {
            let piece = Bounds {
                origin: point(x, y),
                size: gpui_kit::size(
                    (whole.width - x).min(screen.size.width),
                    (whole.height - y).min(screen.size.height),
                ),
            };
            let drawn = draw_piece(piece, ratio, screen, content.clone(), cx).await?;
            replace(&mut picture, &drawn, x.into(), y.into());
        }
    }
    picture.pixels_mut().for_each(straighten);
    Ok(picture)
}

/// Draws the part of the content with these device pixels. The window draws its first frame while it
/// opens, and that is the picture.
async fn draw_piece(
    piece: Bounds<u32>,
    ratio: f32,
    screen: Screen,
    content: Content,
    cx: &mut AsyncApp,
) -> Result<RgbaImage> {
    let logical = |length: u32| px(length as f32 / screen.scale);
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(Bounds::new(Point::default(), piece.size.map(logical)))),
        display_id: screen.id,
        titlebar: None,
        kind: WindowKind::PopUp,
        show: false,
        focus: false,
        window_background: WindowBackgroundAppearance::Transparent,
        ..Default::default()
    };
    let canvas = Canvas { origin: piece.origin.map(logical), scale: ratio / screen.scale, content };
    let window = cx.update(|cx| cx.open_window(options, |_, cx| cx.new(|_| canvas))).await?;
    window.update(cx, |_, window, _| {
        let frame = window.render_to_image().context("read the picture back");
        window.remove_window();
        let (frame, Size { width, height }) = (frame?, piece.size);
        ensure!(
            frame.width() >= width && frame.height() >= height,
            "the picture's window is {}x{} for {width}x{height}",
            frame.width(),
            frame.height()
        );
        Ok(crop_imm(&frame, 0, 0, width, height).to_image())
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
    /// The place of the content its window begins at.
    origin: Point<Pixels>,
    scale: f32,
    content: Content,
}

impl Render for Canvas {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let content = (self.content)(self.scale, window, cx);
        let content = div().absolute().left(-self.origin.x).top(-self.origin.y).flex().items_start().child(content);
        div().relative().size_full().overflow_hidden().child(content)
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
