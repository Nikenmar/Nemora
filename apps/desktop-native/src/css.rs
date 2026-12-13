//! CSS pixels to GPUI logical pixels.
//!
//! The web view draws every page at zoom 0.95 (`renderer/src/index.tsx`,
//! `setZoom(0.95)`), so one CSS pixel of the stylesheet or of a Tailwind class
//! is 0.95 logical pixels here. Sizes taken from the web code are written in
//! CSS pixels and pass through [`css`], so a number can be checked against the
//! stylesheet without arithmetic (docs/gpui/02-renderer.md, R1).

use gpui_kit::{Pixels, px};

/// The web view's page zoom.
pub const ZOOM: f32 = 0.95;

/// A length in CSS pixels as GPUI logical pixels.
pub fn css(length: f32) -> Pixels {
    px(length * ZOOM)
}

/// A Tailwind spacing step (`p-4`, `gap-2`): four CSS pixels each.
pub fn tw(steps: f32) -> Pixels {
    css(steps * 4.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scales_by_the_page_zoom() {
        // A song row: 52 CSS pixels.
        assert!((f32::from(css(52.0)) - 49.4).abs() < 1e-4);
        assert_eq!(tw(4.0), css(16.0));
    }
}
