//! The playing cover over the whole window, behind the mini player and the full screen, through the
//! CSS filters the view gives it.

use std::path::{Path, PathBuf};

use gpui_kit::*;
use image::RgbaImage;

use crate::covers::{CoverCache, Stock};
use crate::css::ZOOM;
use crate::filter::{self, Filter, Picture};

/// The cover's pictures for one size of the window, each made once.
#[derive(Default)]
pub struct Backdrop {
    cover: Option<PathBuf>,
    source: Option<RgbaImage>,
    size: (u32, u32),
    pictures: Vec<(Filter, Picture)>,
}

impl Backdrop {
    /// `cover` filling the window (`object-cover`), filtered, then enlarged `zoom` times about its
    /// middle. The blur is in CSS pixels.
    pub fn draw(
        &mut self,
        cover: Option<&Path>,
        filter: Filter,
        zoom: f32,
        window: &mut Window,
        cx: &mut App,
    ) -> Option<Div> {
        let (viewport, scale) = (window.viewport_size(), window.scale_factor());
        let device = |side: Pixels| ((f32::from(side) * scale).round() as u32).max(1);
        let size = (device(viewport.width), device(viewport.height));
        let is_new = self.source.is_none() || self.cover.as_deref() != cover;
        if is_new || self.size != size {
            for (_, picture) in self.pictures.drain(..) {
                cx.drop_image(picture.image().clone(), Some(window));
            }
            self.size = size;
        }
        if is_new {
            self.cover = cover.map(Path::to_owned);
            self.source = CoverCache::whole(cover, Stock::Song).map(|cover| cover.to_rgba8());
        }
        let source = self.source.as_ref()?;
        let filter = Filter { blur: filter.blur * ZOOM * scale, ..filter };
        let made = self.pictures.iter().position(|(made, _)| *made == filter).unwrap_or_else(|| {
            let cover = filter::cover(source, size.0, size.1);
            self.pictures.push((filter, Picture::new(filter::apply(&cover, filter))));
            self.pictures.len() - 1
        });
        let bounds = Bounds { origin: Point::default(), size: viewport };
        Some(self.pictures[made].1.view(bounds, scale, zoom))
    }
}
