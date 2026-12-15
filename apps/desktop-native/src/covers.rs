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
use image::DynamicImage;
use image::imageops::FilterType;

use crate::gradient::render_image;

/// The application's own pictures (`assets/images/webp/` of the view).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Stock {
    Logo,
    /// A song without a cover.
    Song,
    /// A playlist without a picture, and the three the application makes by itself.
    Playlist,
    Favorites,
    History,
    Rediscover,
}

impl Stock {
    fn bytes(self) -> &'static [u8] {
        macro_rules! stock {
            ($name:literal) => {
                include_bytes!(concat!("../../desktop/src/renderer/src/assets/images/webp/", $name))
            };
        }
        match self {
            Stock::Logo => stock!("logo_light_mode.webp"),
            Stock::Song => stock!("song_cover_default.webp"),
            Stock::Playlist => stock!("playlist_cover_default.webp"),
            Stock::Favorites => stock!("favorites-playlist-icon.webp"),
            Stock::History => stock!("history-playlist-icon.webp"),
            Stock::Rediscover => stock!("rediscover-playlist-icon.webp"),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
enum Source {
    File(PathBuf),
    Stock(Stock),
}

impl Source {
    fn open(&self) -> Option<DynamicImage> {
        match self {
            Source::File(path) => image::open(path).ok(),
            Source::Stock(stock) => image::load_from_memory(stock.bytes()).ok(),
        }
    }
}

/// A picture and the side, in device pixels, it is shrunk to.
type Key = (Source, u32);

/// Shrunk pictures by their source and size in device pixels. One that fails to decode is kept as
/// `None`.
#[derive(Default)]
pub struct CoverCache {
    images: RefCell<HashMap<Key, Option<Arc<RenderImage>>>>,
}

impl CoverCache {
    /// The cover in `file`, or the application's picture in its place, shrunk to the whole device
    /// pixels its `side` takes in this window.
    pub fn cover(&self, file: Option<&Path>, or: Stock, side: Pixels, window: &Window) -> Option<Arc<RenderImage>> {
        file.and_then(|file| self.get(Source::File(file.to_owned()), side, window))
            .or_else(|| self.stock(or, side, window))
    }

    /// The cover in `file` as it is, or the application's picture in its place.
    pub fn whole(file: Option<&Path>, or: Stock) -> Option<DynamicImage> {
        file.and_then(|file| Source::File(file.to_owned()).open()).or_else(|| Source::Stock(or).open())
    }

    pub fn stock(&self, stock: Stock, side: Pixels, window: &Window) -> Option<Arc<RenderImage>> {
        self.get(Source::Stock(stock), side, window)
    }

    fn get(&self, source: Source, side: Pixels, window: &Window) -> Option<Arc<RenderImage>> {
        let size = (f32::from(side) * window.scale_factor()).round() as u32;
        let key: Key = (source, size);
        if let Some(image) = self.images.borrow().get(&key) {
            return image.clone();
        }
        let shrink = |picture: DynamicImage| picture.resize_exact(size, size, FilterType::Triangle).to_rgba8();
        let image = key.0.open().map(shrink).map(render_image);
        self.images.borrow_mut().insert(key, image.clone());
        image
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_applications_pictures_decode() {
        for stock in [Stock::Logo, Stock::Song] {
            assert!(Source::Stock(stock).open().is_some(), "{stock:?}");
        }
    }
}
