//! CSS `filter` on pictures, applied once on the CPU.
//!
//! A picture that does not change while it is shown (a cover behind the player, a hero's glow, a
//! blurred shape) is filtered when it is made and drawn as an image. The functions follow CSS:
//! the blur is a Gaussian whose standard deviation is the CSS length, it works on premultiplied
//! colour, and what lies outside the element counts as transparent, so the result spreads past
//! the element's edges by three standard deviations. Then come `brightness()`, `grayscale()` and
//! `saturate()`, in the order Tailwind writes them into `filter`.
//!
//! A large blur is computed on a smaller copy, as Skia does: the picture is reduced by
//! `⌊σ / 4⌋`, blurred with a standard deviation of 4 to 8 pixels, and GPUI stretches the result
//! back with bilinear sampling. Content filtered live (text under `blur-sm`) needs a compositing
//! group (`third_party/gpui/NEMORA.md`, F23) and is not done here.

use std::sync::Arc;

use gpui_kit::{Bounds, Div, ObjectFit, Pixels, RenderImage, Styled, div, img, prelude::*, px};
use image::RgbaImage;

use crate::gradient::render_image;

/// The CSS filter functions the web view uses. The default changes nothing.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Filter {
    /// `blur()`: the Gaussian's standard deviation, in the picture's pixels.
    pub blur: f32,
    /// `brightness()`: 1 keeps the colours, 0.5 halves them.
    pub brightness: f32,
    /// `grayscale()`: 0 keeps the colours, 1 is fully grey.
    pub grayscale: f32,
    /// `saturate()`: 1 keeps the colours.
    pub saturate: f32,
}

impl Default for Filter {
    fn default() -> Self {
        Self { blur: 0.0, brightness: 1.0, grayscale: 0.0, saturate: 1.0 }
    }
}

/// A filtered picture: `image` covers the element and `pad` more pixels on every side, each of
/// its pixels standing for `scale` × `scale` of the element's.
#[derive(Debug, Clone)]
pub struct Filtered {
    /// Straight-alpha RGBA.
    pub image: RgbaImage,
    /// How many of the element's pixels one pixel of `image` covers along each axis.
    pub scale: u32,
    /// How far, in the element's pixels, `image` reaches past each edge of the element.
    pub pad: u32,
}

/// Applies `filter` to `source`, a picture already at the element's size in device pixels.
pub fn apply(source: &RgbaImage, filter: Filter) -> Filtered {
    let sigma = filter.blur.max(0.0);
    let scale = reduction(sigma);
    let reach = (3.0 * sigma).ceil() as u32;
    let pad = reach.div_ceil(scale) * scale;
    let (width, height) = source.dimensions();
    let small_width = (width + 2 * pad).div_ceil(scale) as usize;
    let small_height = (height + 2 * pad).div_ceil(scale) as usize;

    // Premultiplied, reduced by averaging every `scale` × `scale` block.
    let mut pixels = vec![[0.0f32; 4]; small_width * small_height];
    let area = (scale * scale) as f32;
    for (x, y, pixel) in source.enumerate_pixels() {
        let [r, g, b, a] = pixel.0.map(|channel| channel as f32 / 255.0);
        let index = ((y + pad) / scale) as usize * small_width + ((x + pad) / scale) as usize;
        let cell = &mut pixels[index];
        cell[0] += r * a / area;
        cell[1] += g * a / area;
        cell[2] += b * a / area;
        cell[3] += a / area;
    }

    if sigma > 0.0 {
        let small_sigma = sigma / scale as f32;
        let kernel = gaussian_kernel(small_sigma);
        pixels = blur_pass(&pixels, small_width, small_height, &kernel, true);
        pixels = blur_pass(&pixels, small_width, small_height, &kernel, false);
    }

    let mut image = RgbaImage::new(small_width as u32, small_height as u32);
    for (pixel, out) in pixels.iter().zip(image.pixels_mut()) {
        let alpha = pixel[3].clamp(0.0, 1.0);
        let mut rgb = if alpha > 0.0 { [pixel[0] / alpha, pixel[1] / alpha, pixel[2] / alpha] } else { [0.0; 3] };
        rgb = rgb.map(|channel| (channel * filter.brightness).clamp(0.0, 1.0));
        if filter.grayscale > 0.0 {
            rgb = color_matrix(rgb, grayscale_matrix(filter.grayscale.min(1.0)));
        }
        if filter.saturate != 1.0 {
            rgb = color_matrix(rgb, saturate_matrix(filter.saturate));
        }
        let [r, g, b] = rgb.map(|channel| (channel * 255.0).round() as u8);
        *out = image::Rgba([r, g, b, (alpha * 255.0).round() as u8]);
    }
    Filtered { image, scale, pad }
}

/// By how much a picture is reduced before a blur of `sigma`.
fn reduction(sigma: f32) -> u32 {
    ((sigma / 4.0).floor() as u32).max(1)
}

/// [`apply`] to `picture` drawn as CSS `object-fit: cover` into `width` × `height` pixels. What a
/// large blur loses is never drawn, so a whole screen costs no more than a small window.
pub fn apply_to_cover(picture: &RgbaImage, width: u32, height: u32, filter: Filter) -> Filtered {
    let scale = reduction(filter.blur);
    let small = cover(picture, width.div_ceil(scale), height.div_ceil(scale));
    let filtered = apply(&small, Filter { blur: filter.blur / scale as f32, ..filter });
    Filtered { scale: filtered.scale * scale, pad: filtered.pad * scale, ..filtered }
}

fn gaussian_kernel(sigma: f32) -> Vec<f32> {
    let radius = (3.0 * sigma).ceil() as i32;
    let weights: Vec<f32> = (-radius..=radius).map(|k| (-(k * k) as f32 / (2.0 * sigma * sigma)).exp()).collect();
    let total: f32 = weights.iter().sum();
    weights.into_iter().map(|weight| weight / total).collect()
}

/// One direction of a separable blur; outside the picture is transparent.
fn blur_pass(pixels: &[[f32; 4]], width: usize, height: usize, kernel: &[f32], horizontal: bool) -> Vec<[f32; 4]> {
    let radius = (kernel.len() / 2) as isize;
    let mut out = vec![[0.0f32; 4]; pixels.len()];
    for y in 0..height {
        for x in 0..width {
            let mut sum = [0.0f32; 4];
            for (offset, weight) in kernel.iter().enumerate() {
                let k = offset as isize - radius;
                let (sx, sy) = if horizontal { (x as isize + k, y as isize) } else { (x as isize, y as isize + k) };
                if sx < 0 || sy < 0 || sx >= width as isize || sy >= height as isize {
                    continue;
                }
                let source = pixels[sy as usize * width + sx as usize];
                for channel in 0..4 {
                    sum[channel] += source[channel] * weight;
                }
            }
            out[y * width + x] = sum;
        }
    }
    out
}

fn color_matrix(rgb: [f32; 3], matrix: [[f32; 3]; 3]) -> [f32; 3] {
    matrix.map(|row| (row[0] * rgb[0] + row[1] * rgb[1] + row[2] * rgb[2]).clamp(0.0, 1.0))
}

/// Filter Effects `grayscale(amount)`.
fn grayscale_matrix(amount: f32) -> [[f32; 3]; 3] {
    let keep = 1.0 - amount;
    [
        [0.2126 + 0.7874 * keep, 0.7152 - 0.7152 * keep, 0.0722 - 0.0722 * keep],
        [0.2126 - 0.2126 * keep, 0.7152 + 0.2848 * keep, 0.0722 - 0.0722 * keep],
        [0.2126 - 0.2126 * keep, 0.7152 - 0.7152 * keep, 0.0722 + 0.9278 * keep],
    ]
}

/// Filter Effects `saturate(amount)`.
fn saturate_matrix(amount: f32) -> [[f32; 3]; 3] {
    [
        [0.213 + 0.787 * amount, 0.715 - 0.715 * amount, 0.072 - 0.072 * amount],
        [0.213 - 0.213 * amount, 0.715 + 0.285 * amount, 0.072 - 0.072 * amount],
        [0.213 - 0.213 * amount, 0.715 - 0.715 * amount, 0.072 + 0.928 * amount],
    ]
}

/// `picture` drawn as CSS `object-fit: cover` into `width` × `height` pixels.
pub fn cover(picture: &RgbaImage, width: u32, height: u32) -> RgbaImage {
    let (source_width, source_height) = picture.dimensions();
    let zoom = (width as f32 / source_width as f32).max(height as f32 / source_height as f32);
    let crop_width = ((width as f32 / zoom).round() as u32).clamp(1, source_width);
    let crop_height = ((height as f32 / zoom).round() as u32).clamp(1, source_height);
    let left = (source_width - crop_width) / 2;
    let top = (source_height - crop_height) / 2;
    let cropped = image::imageops::crop_imm(picture, left, top, crop_width, crop_height).to_image();
    image::imageops::resize(&cropped, width, height, image::imageops::FilterType::Triangle)
}

/// A `width` × `height` box of one straight-alpha colour with rounded corners of `radius`,
/// anti-aliased over one pixel: the shape a blurred `rounded-full bg-…` element starts from.
pub fn rounded_box(width: u32, height: u32, radius: f32, color: [u8; 4]) -> RgbaImage {
    let radius = radius.min(width as f32 / 2.0).min(height as f32 / 2.0);
    RgbaImage::from_fn(width, height, |x, y| {
        let px = x as f32 + 0.5;
        let py = y as f32 + 0.5;
        let dx = (radius - px).max(px - (width as f32 - radius)).max(0.0);
        let dy = (radius - py).max(py - (height as f32 - radius)).max(0.0);
        let distance = (dx * dx + dy * dy).sqrt() - radius;
        let coverage = (0.5 - distance).clamp(0.0, 1.0);
        let alpha = (color[3] as f32 * coverage).round() as u8;
        image::Rgba([color[0], color[1], color[2], alpha])
    })
}

/// The element that shows `filtered` over a box at `bounds` (element pixels, at `scale_factor`
/// device pixels each): the picture reaches past the box by its padding, and `zoom` scales it
/// about the box's centre as CSS `scale-*` does after the filter.
pub fn view(filtered: &Filtered, bounds: Bounds<Pixels>, scale_factor: f32, zoom: f32) -> Div {
    Picture::new(filtered.clone()).view(bounds, scale_factor, zoom)
}

/// A filtered picture that is drawn frame after frame: GPUI keeps one copy of it.
#[derive(Debug, Clone)]
pub struct Picture {
    image: Arc<RenderImage>,
    /// Its size, padding included, and the padding, in the element's pixels.
    size: (f32, f32),
    pad: f32,
}

impl Picture {
    pub fn new(filtered: Filtered) -> Self {
        let side = |pixels: u32| (pixels * filtered.scale) as f32;
        Self {
            size: (side(filtered.image.width()), side(filtered.image.height())),
            pad: filtered.pad as f32,
            image: render_image(filtered.image),
        }
    }

    pub fn image(&self) -> &Arc<RenderImage> {
        &self.image
    }

    /// As [`view`].
    pub fn view(&self, bounds: Bounds<Pixels>, scale_factor: f32, zoom: f32) -> Div {
        let unit = zoom / scale_factor;
        let (width, height, pad) = (self.size.0 * unit, self.size.1 * unit, self.pad * unit);
        let center_x = f32::from(bounds.size.width) / 2.0;
        let center_y = f32::from(bounds.size.height) / 2.0;
        let left = center_x - (f32::from(bounds.size.width) / 2.0 * zoom) - pad;
        let top = center_y - (f32::from(bounds.size.height) / 2.0 * zoom) - pad;
        let image = self.image.clone();
        div().absolute().left(bounds.origin.x).top(bounds.origin.y).w(bounds.size.width).h(bounds.size.height).child(
            img(image).absolute().left(px(left)).top(px(top)).w(px(width)).h(px(height)).object_fit(ObjectFit::Fill),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_filter_keeps_the_picture() {
        let picture = RgbaImage::from_fn(6, 4, |x, y| image::Rgba([x as u8 * 40, y as u8 * 60, 90, 255]));
        let filtered = apply(&picture, Filter::default());
        assert_eq!((filtered.scale, filtered.pad), (1, 0));
        assert_eq!(filtered.image, picture);
    }

    #[test]
    fn blur_spreads_three_sigma_and_keeps_the_mass() {
        let picture = RgbaImage::from_pixel(8, 8, image::Rgba([255, 255, 255, 255]));
        let filtered = apply(&picture, Filter { blur: 2.0, ..Filter::default() });
        assert_eq!((filtered.scale, filtered.pad), (1, 6));
        assert_eq!(filtered.image.dimensions(), (20, 20));
        let mass: f32 = filtered.image.pixels().map(|pixel| pixel.0[3] as f32 / 255.0).sum();
        assert!((mass - 64.0).abs() < 0.5, "alpha mass {mass}");
        // The colour stays white wherever anything is left.
        assert!(filtered.image.pixels().filter(|pixel| pixel.0[3] > 8).all(|pixel| pixel.0[0] >= 250));
    }

    #[test]
    fn large_blurs_work_on_a_smaller_copy() {
        let picture = RgbaImage::from_pixel(100, 60, image::Rgba([20, 40, 60, 255]));
        let filtered = apply(&picture, Filter { blur: 20.0, ..Filter::default() });
        assert_eq!(filtered.scale, 5);
        assert_eq!(filtered.pad, 60);
        assert_eq!(filtered.image.dimensions(), (44, 36));
    }

    #[test]
    fn a_blurred_cover_is_the_same_by_the_short_way() {
        let picture = RgbaImage::from_fn(90, 90, |x, y| image::Rgba([(x * 2) as u8, (y * 2) as u8, 90, 255]));
        let filter = Filter { blur: 20.0, ..Filter::default() };
        let (long, short) = (apply(&cover(&picture, 200, 120), filter), apply_to_cover(&picture, 200, 120, filter));
        assert_eq!((long.scale, long.pad, long.image.dimensions()), (short.scale, short.pad, short.image.dimensions()));
        let off = long.image.iter().zip(short.image.iter()).map(|(a, b)| a.abs_diff(*b)).max();
        assert!(off <= Some(3), "{off:?}");
    }

    #[test]
    fn colour_functions_follow_filter_effects() {
        let picture = RgbaImage::from_pixel(1, 1, image::Rgba([200, 100, 50, 255]));
        let darker = apply(&picture, Filter { brightness: 0.5, ..Filter::default() });
        assert_eq!(darker.image.get_pixel(0, 0).0, [100, 50, 25, 255]);
        let grey = apply(&picture, Filter { grayscale: 1.0, ..Filter::default() });
        let [r, g, b, _] = grey.image.get_pixel(0, 0).0;
        assert!(r == g && g == b, "{r} {g} {b}");
    }
}
