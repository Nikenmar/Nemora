//! Content-addressed cover storage (vault plan PLAN/04-covers.md).
//!
//! A picture is stored once, however many tracks carry it, under the BLAKE3 hash of its original
//! bytes. Only thumbnails live on disk; the full-size picture is read back from the audio file when
//! it is needed.

use std::fs;
use std::path::{Path, PathBuf};

use fast_image_resize::images::{Image, ImageRef};
use fast_image_resize::{FilterType, PixelType, ResizeAlg, ResizeOptions, Resizer};
use image::{DynamicImage, GenericImageView, RgbaImage};

use crate::error::{Error, Result};

/// Thumbnail edges in pixels: list rows, and grids / phone player / tierlists / the car.
pub const THUMB_SIZES: [u32; 2] = [128, 512];
const LARGEST: u32 = THUMB_SIZES[1];

const WEBP_QUALITY: f32 = 80.0;

pub fn cover_hash(data: &[u8]) -> String {
    blake3::hash(data).to_hex().to_string()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PictureSize {
    pub width: u32,
    pub height: u32,
}

pub struct CoverStore {
    root: PathBuf,
}

impl CoverStore {
    /// `root` is `<profile>/covers`; it is created on first write.
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }

    pub fn thumbnail_path(&self, hash: &str, size: u32) -> PathBuf {
        self.root.join(&hash[..2]).join(format!("{hash}-{size}.webp"))
    }

    pub fn has_thumbnails(&self, hash: &str) -> bool {
        THUMB_SIZES.iter().all(|&size| self.thumbnail_path(hash, size).is_file())
    }

    /// Writes the missing thumbnails of a picture and returns its original size. Pictures smaller
    /// than a thumbnail are never enlarged.
    pub fn write_thumbnails(&self, hash: &str, data: &[u8]) -> Result<PictureSize> {
        let image = image::load_from_memory(data).map_err(|e| Error::Image(e.to_string()))?;
        let (width, height) = image.dimensions();
        fs::create_dir_all(self.root.join(&hash[..2]))?;
        // Largest first, and each smaller one from the previous: cheaper than resizing the
        // original every time, and Lanczos keeps the small one sharp.
        let mut source = image;
        for &size in THUMB_SIZES.iter().rev() {
            let thumb =
                if source.width() > size || source.height() > size { shrink(&source, size) } else { source.clone() };
            write_atomically(&self.thumbnail_path(hash, size), &encode_webp(&thumb)?)?;
            source = thumb;
        }
        Ok(PictureSize { width, height })
    }

    /// The largest thumbnail as it is, for a device that has not got the picture.
    pub fn largest(&self, hash: &str) -> Option<Vec<u8>> {
        fs::read(self.thumbnail_path(hash, LARGEST)).ok()
    }

    /// Keeps a picture another device gave by its [`largest`](Self::largest) thumbnail.
    pub fn take_in(&self, hash: &str, largest: &[u8]) -> Result<PictureSize> {
        // Looked at before it is unpacked: nothing but what `largest` gives is taken.
        let reader = image::ImageReader::with_format(std::io::Cursor::new(largest), image::ImageFormat::WebP);
        let (width, height) = reader.into_dimensions().map_err(|e| Error::Image(e.to_string()))?;
        if width.max(height) > LARGEST {
            return Err(Error::Image(format!("{width} by {height} is not a thumbnail")));
        }
        let size = self.write_thumbnails(hash, largest)?;
        // The same bytes: encoded once more it would lose a little on every device.
        write_atomically(&self.thumbnail_path(hash, LARGEST), largest)?;
        Ok(size)
    }
}

/// The picture fitted into a square of this edge with the processor's vector instructions: a tenth
/// of the time `DynamicImage::resize` takes for a cover, which was a third of a scan. The two differ
/// by 0.1 of 255 on average, far less than the WebP encoding that follows changes.
fn shrink(image: &DynamicImage, edge: u32) -> DynamicImage {
    let (width, height) = image.dimensions();
    let ratio = f64::from(edge) / f64::from(width.max(height));
    let side = |length: u32| ((f64::from(length) * ratio).round() as u32).max(1);
    let pixels = image.to_rgba8();
    let mut small = Image::new(side(width), side(height), PixelType::U8x4);
    // The colour of see-through pixels is not weighed by their alpha, as `DynamicImage` does it.
    let options = ResizeOptions::new().resize_alg(ResizeAlg::Convolution(FilterType::Lanczos3)).use_alpha(false);
    ImageRef::new(width, height, &pixels, PixelType::U8x4)
        .ok()
        .and_then(|source| Resizer::new().resize(&source, &mut small, &options).ok())
        .and_then(|()| RgbaImage::from_raw(small.width(), small.height(), small.into_vec()))
        .map_or_else(|| image.resize(edge, edge, image::imageops::FilterType::Lanczos3), DynamicImage::ImageRgba8)
}

fn encode_webp(image: &DynamicImage) -> Result<Vec<u8>> {
    let rgba = DynamicImage::ImageRgba8(image.to_rgba8());
    let encoder = webp::Encoder::from_image(&rgba).map_err(|e| Error::Image(e.to_string()))?;
    Ok(encoder.encode(WEBP_QUALITY).to_vec())
}

/// A crash leaves either no thumbnail or a complete one, never a truncated file. The temporary name
/// is unique because a parallel scan can write the same album cover from two tracks at once.
fn write_atomically(path: &Path, bytes: &[u8]) -> Result<()> {
    let tmp = path.with_extension(format!("{}.tmp", &crate::ids::random()[..10]));
    fs::write(&tmp, bytes)?;
    fs::rename(&tmp, path)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn png(width: u32, height: u32) -> Vec<u8> {
        let image = image::RgbImage::from_fn(width, height, |x, y| image::Rgb([x as u8, y as u8, 90]));
        let mut out = std::io::Cursor::new(Vec::new());
        image.write_to(&mut out, image::ImageFormat::Png).unwrap();
        out.into_inner()
    }

    #[test]
    fn a_shrunk_picture_is_the_one_the_image_crate_makes() {
        // Smooth, as a photo is, with one hard edge.
        let level = |x: u32, y: u32| if x > 900 { 255 } else { ((x / 8 + y / 5) % 200) as u8 };
        let rgb = image::RgbImage::from_fn(1200, 777, |x, y| image::Rgb([level(x, y), level(y, x), 90]));
        for picture in [
            DynamicImage::ImageRgb8(rgb.clone()),
            DynamicImage::ImageLuma8(DynamicImage::ImageRgb8(rgb.clone()).to_luma8()),
            DynamicImage::ImageRgba8(DynamicImage::ImageRgb8(rgb.clone()).to_rgba8()),
            DynamicImage::ImageRgb16(DynamicImage::ImageRgb8(rgb).to_rgb16()),
        ] {
            let ours = shrink(&picture, 512);
            let theirs = picture.resize(512, 512, image::imageops::FilterType::Lanczos3);
            assert_eq!(ours.dimensions(), theirs.dimensions());
            let (ours, theirs) = (ours.to_rgba8(), theirs.to_rgba8());
            let sum: u64 = ours.iter().zip(theirs.iter()).map(|(a, b)| u64::from(a.abs_diff(*b))).sum();
            let mean = sum as f64 / ours.len() as f64;
            assert!(mean < 0.5, "{:?}: {mean} of 255 apart on average", picture.color());
        }
        // A strip never loses its last row.
        assert_eq!(shrink(&DynamicImage::new_rgb8(4000, 3), 128).dimensions(), (128, 1));
    }

    #[test]
    fn thumbnails_fit_the_box_and_small_pictures_are_not_enlarged() {
        let dir = std::env::temp_dir().join(format!("nemora-covers-test-{}", std::process::id()));
        let store = CoverStore::new(&dir);

        let big = png(1000, 600);
        let hash = cover_hash(&big);
        assert_eq!(store.write_thumbnails(&hash, &big).unwrap(), PictureSize { width: 1000, height: 600 });
        let t512 = image::open(store.thumbnail_path(&hash, 512)).unwrap();
        let t128 = image::open(store.thumbnail_path(&hash, 128)).unwrap();
        assert_eq!(t512.dimensions(), (512, 307));
        assert_eq!(t128.dimensions(), (128, 77));
        assert!(store.has_thumbnails(&hash));

        let small = png(100, 100);
        let hash = cover_hash(&small);
        store.write_thumbnails(&hash, &small).unwrap();
        assert_eq!(image::open(store.thumbnail_path(&hash, 512)).unwrap().dimensions(), (100, 100));

        let _ = fs::remove_dir_all(&dir);
    }
}
