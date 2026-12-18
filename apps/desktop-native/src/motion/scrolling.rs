//! What the view scrolls itself (`scrollIntoView` and `scrollTo` with `behavior: 'smooth'`) goes
//! the way Chromium takes it; the wheel's own glide is the fork's (F26).

use std::time::{Duration, Instant};

use gpui_kit::*;

use super::{Curve, Timing, share};

/// Chromium's smooth scroll of a page's own (`cc::ScrollOffsetAnimationCurve`, programmatic): the
/// square root of the way in pixels, in 60ths of a second, at most 1.5 s.
pub fn scroll_time(way: Pixels) -> Duration {
    Duration::from_secs_f32(f32::from(way).abs().sqrt().min(90.0) / 60.0)
}

/// A scroll the view sends somewhere, on its way there.
#[derive(Default)]
pub struct Scrolling {
    way: Option<Way>,
}

struct Way {
    from: Pixels,
    to: Pixels,
    since: Instant,
    lasts: Duration,
    /// What it put down last: anything else there means the scroll was moved another way.
    shown: Pixels,
}

impl Scrolling {
    /// Sends the scroll of `handle` down to `y` (an offset: 0 or less), from where it stands.
    pub fn to(&mut self, handle: &ScrollHandle, y: Pixels, cx: &App) {
        let from = handle.offset().y;
        let since = cx.background_executor().now();
        self.way = Some(Way { from, to: y, since, lasts: scroll_time(y - from), shown: from });
    }

    /// Moves it on; before the scrolled element is laid out. A scroll moved another way since
    /// stops it there.
    pub fn step(&mut self, handle: &ScrollHandle, window: &Window, cx: &App) {
        let Some(way) = self.way.as_mut() else { return };
        let offset = handle.offset();
        if (offset.y - way.shown).abs() > px(0.5) {
            self.way = None;
            return;
        }
        let y = match share(way.since, Timing::new(way.lasts, Curve::Scroll), window, cx) {
            Some(share) => way.from + (way.to - way.from) * share,
            None => way.to,
        };
        handle.set_offset(point(offset.x, y));
        way.shown = y;
        if y == way.to {
            self.way = None;
        }
    }

    /// The user took the scroll: it stays where it is.
    pub fn stop(&mut self) {
        self.way = None;
    }
}

#[cfg(test)]
mod tests {
    use gpui_kit::px;

    use super::scroll_time;

    #[test]
    fn a_longer_way_takes_longer_up_to_a_second_and_a_half() {
        let ms = |way: f32| scroll_time(px(way)).as_millis();
        assert_eq!(ms(0.0), 0);
        assert_eq!(ms(-36.0), 100);
        assert_eq!(ms(900.0), 500);
        assert_eq!(ms(100_000.0), 1500);
    }
}
