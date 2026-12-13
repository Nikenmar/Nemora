//! CSS `radial-gradient` layers drawn on the CPU into an image (docs/gpui/02-renderer.md, R4).
//!
//! GPUI's quads have only two-stop linear gradients. A gradient that does not move (the glow at
//! the top of every page) is drawn once into an image the size of its box, over the colour under
//! it, and shown as a picture. Colours are mixed premultiplied, as CSS does, so a stop fading to
//! transparent never turns grey on the way.

use std::sync::Arc;

use gpui_kit::RenderImage;
use image::{Frame, RgbaImage};

/// One `radial-gradient(<rx>% <ry>% at <cx>% <cy>%, <color>, transparent <end>%)` layer.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RadialLayer {
    /// Ellipse radii as fractions of the box's width and height.
    pub radius: (f32, f32),
    /// Centre as fractions of the box's width and height.
    pub center: (f32, f32),
    /// The colour at the centre: straight (not premultiplied) RGB 0..255 and alpha 0..1.
    pub color: ([f32; 3], f32),
    /// Where the colour has faded to transparent, as a fraction of the ellipse's radius.
    pub end: f32,
}

impl RadialLayer {
    /// Premultiplied RGBA of this layer at a point of a `width` × `height` box.
    fn at(&self, x: f32, y: f32, width: f32, height: f32) -> [f32; 4] {
        let dx = (x - self.center.0 * width) / (self.radius.0 * width);
        let dy = (y - self.center.1 * height) / (self.radius.1 * height);
        let t = (dx * dx + dy * dy).sqrt() / self.end;
        let alpha = self.color.1 * (1.0 - t.clamp(0.0, 1.0));
        let [r, g, b] = self.color.0;
        [r * alpha, g * alpha, b * alpha, alpha]
    }
}

/// Draws `layers` (the first on top, as in CSS) over the opaque colour `base` into an opaque
/// image of `width` × `height` device pixels.
pub fn radial_over(width: u32, height: u32, base: [u8; 3], layers: &[RadialLayer]) -> RgbaImage {
    let mut image = RgbaImage::new(width, height);
    for (x, y, pixel) in image.enumerate_pixels_mut() {
        // Sample at the pixel's centre, as a rasteriser does.
        let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
        let mut color = [base[0] as f32, base[1] as f32, base[2] as f32];
        for layer in layers.iter().rev() {
            let [r, g, b, a] = layer.at(px, py, width as f32, height as f32);
            color = [r + color[0] * (1.0 - a), g + color[1] * (1.0 - a), b + color[2] * (1.0 - a)];
        }
        *pixel = image::Rgba([color[0].round() as u8, color[1].round() as u8, color[2].round() as u8, 255]);
    }
    image
}

/// The image as GPUI shows it: BGRA frames.
pub fn render_image(mut image: RgbaImage) -> Arc<RenderImage> {
    for pixel in image.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
    }
    Arc::new(RenderImage::new([Frame::new(image)]))
}

#[cfg(test)]
mod tests {
    use super::{RadialLayer, radial_over};

    const LAYER: RadialLayer =
        RadialLayer { radius: (0.5, 0.5), center: (0.5, 0.5), color: ([200.0, 100.0, 50.0], 0.5), end: 1.0 };

    #[test]
    fn the_centre_carries_the_colour_and_the_edge_only_the_base() {
        let image = radial_over(101, 101, [10, 10, 10], &[LAYER]);
        let centre = image.get_pixel(50, 50).0;
        assert!((centre[0] as i32 - 105).abs() <= 1, "{centre:?}");
        assert_eq!(image.get_pixel(0, 0).0, [10, 10, 10, 255]);
    }
}
