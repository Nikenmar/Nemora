//! Covers drawn the way Chromium draws them.
//!
//! Chromium paints an `<img>` into its box snapped to whole device pixels and shrinks the
//! picture with a smoothing filter. GPUI samples the full thumbnail with one bilinear tap per
//! pixel, which at 128 px into 36 px keeps detail Chromium smooths away. So a cover is shrunk
//! here, once, to the size it is drawn at in device pixels, and GPUI draws it one to one.
//! Measured on the Songs rows of the reference: a triangle filter misses 2749 of 13 429 pixels by
//! more than 8, against 2873 for a box average and 486 of 729 on one cover for GPUI's sampling.

use std::cell::RefCell;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use gpui_kit::{Pixels, RenderImage, Window};
use image::imageops::FilterType;

use crate::gradient::render_image;

/// A cover file and the side, in device pixels, it is shrunk to.
type CoverKey = (PathBuf, u32);

/// Shrunk covers by file and size in device pixels. A cover that fails to decode is kept as
/// `None` and drawn as the placeholder, as the web view does with a broken image.
#[derive(Default)]
pub struct CoverCache {
    images: RefCell<HashMap<CoverKey, Option<Arc<RenderImage>>>>,
}

impl CoverCache {
    /// The cover at `path`, shrunk to the whole device pixels its `side` takes in this window.
    pub fn get(&self, path: &Path, side: Pixels, window: &Window) -> Option<Arc<RenderImage>> {
        let size = (f32::from(side) * window.scale_factor()).round() as u32;
        let key = (path.to_path_buf(), size);
        if let Some(image) = self.images.borrow().get(&key) {
            return image.clone();
        }
        let image = image::open(path)
            .ok()
            .map(|picture| render_image(picture.resize_exact(size, size, FilterType::Triangle).to_rgba8()));
        self.images.borrow_mut().insert(key, image.clone());
        image
    }
}
