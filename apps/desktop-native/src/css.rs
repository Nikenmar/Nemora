//! CSS pixels to GPUI logical pixels.
//!
//! The web view draws every page at zoom 0.95 (`renderer/src/index.tsx`,
//! `setZoom(0.95)`), so one CSS pixel of the stylesheet or of a Tailwind class
//! is 0.95 logical pixels here. Sizes taken from the web code are written in
//! CSS pixels and pass through [`css`], so a number can be checked against the
//! stylesheet without arithmetic (docs/gpui/02-renderer.md, R1).
//!
//! Chromium keeps layout lengths in 1/64 px units and converts a zoomed length
//! by dropping the remainder, so a 52 CSS px row is 3161/64 = 49.390625 px, not
//! 49.4; over a list of rows the difference reaches a pixel. Line heights are
//! rounded to the nearest unit instead. Both were fitted to the reference
//! layout dumps (row pitch 49.39, sidebar pitch 34.19, a 16 px line height
//! 15.20).

use gpui_kit::{Pixels, px};

/// The web view's page zoom.
pub const ZOOM: f32 = 0.95;

/// Chromium's layout unit: 1/64 px.
const UNIT: f32 = 64.0;

/// A length in CSS pixels as GPUI logical pixels, truncated to Chromium's layout unit.
pub fn css(length: f32) -> Pixels {
    scaled(length, ZOOM)
}

/// The same at another zoom: of a picture that is drawn larger than it is on the page.
pub fn scaled(length: f32, zoom: f32) -> Pixels {
    px((length * zoom * UNIT).trunc() / UNIT)
}

/// A line height in CSS pixels as GPUI logical pixels, rounded to Chromium's layout unit.
pub fn css_line(length: f32) -> Pixels {
    px((length * ZOOM * UNIT).round() / UNIT)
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
        // A song row: 52 CSS pixels, 3161/64 in Chromium.
        assert_eq!(f32::from(css(52.0)), 3161.0 / 64.0);
        assert_eq!(tw(4.0), css(16.0));
        // A 16 px line height: 15.2 px, rounded up to 973/64.
        assert_eq!(f32::from(css_line(16.0)), 973.0 / 64.0);
    }
}
