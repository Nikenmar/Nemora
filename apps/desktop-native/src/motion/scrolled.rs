//! A16: what follows the scrolling of a page instead of time. A page's header settles as the list
//! under it moves its first 120 px; a hero header fades and its cover drifts as it goes out of the
//! top. With motion off nothing follows (3.0.5 leaves the animations out rather than at their end).

use gpui_kit::*;

use crate::css::css;

/// How far the content of `scroll` moves while a header settles.
const SETTLES: f32 = 120.0;

/// How far a page's header has settled as the content of `scroll` moved, 0 to 1.
pub fn settled(scroll: &ScrollHandle, cx: &App) -> f32 {
    if cx.reduce_motion() {
        return 0.0;
    }
    (-scroll.offset().y / css(SETTLES)).clamp(0.0, 1.0)
}

/// Where a part is in the content of `scroll`: its top, and how tall it is.
pub type Spot = (Pixels, Pixels);

/// Where the part with these bounds is in the content of `scroll`, measured as it is laid out.
pub fn place_in(scroll: &ScrollHandle, bounds: Bounds<Pixels>) -> Spot {
    (bounds.top() - scroll.bounds().top() - scroll.offset().y, bounds.size.height)
}

/// How far the part at `place` has gone out of the top of `scroll`, 0 to 1 (`animation-range: exit`:
/// from its top at the top of the box to its bottom there).
pub fn gone(scroll: &ScrollHandle, place: Option<Spot>, cx: &App) -> f32 {
    match place {
        Some(place) if !cx.reduce_motion() => gone_by(-scroll.offset().y, place),
        _ => 0.0,
    }
}

fn gone_by(scrolled: Pixels, (top, tall): Spot) -> f32 {
    if tall <= Pixels::ZERO {
        return 0.0;
    }
    ((scrolled - top) / tall).clamp(0.0, 1.0)
}

#[cfg(test)]
mod tests {
    use gpui_kit::px;

    use super::gone_by;

    #[test]
    fn a_part_goes_from_its_top_at_the_edge_to_its_bottom_there() {
        let place = (px(20.0), px(300.0));
        assert_eq!(gone_by(px(10.0), place), 0.0);
        assert_eq!(gone_by(px(170.0), place), 0.5);
        assert_eq!(gone_by(px(400.0), place), 1.0);
        assert_eq!(gone_by(px(400.0), (px(0.0), px(0.0))), 0.0);
    }
}
