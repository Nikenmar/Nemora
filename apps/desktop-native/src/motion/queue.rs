//! `flyToQueue` (A9): "Play next" and "Add to queue" send a copy of the cover the menu was opened on
//! in an arc to the player's queue button, which bumps when it lands. Nothing flies without a cover
//! or while nothing moves; the queue itself never waits for it.

use std::time::Instant;

use gpui_kit::*;

use super::{Curve, PLAIN, Timing, is_still, ms, share};

/// How the copy flies.
const FLIES: Timing = Timing::new(ms(450), Curve::Flight);
/// How the button bumps once it has landed.
const BUMPS: Timing = Timing::new(ms(300), Curve::Spring).after(ms(450));
/// The copy is at most this large.
const LARGEST: f32 = 64.0;

/// The cover the menu was opened on (`menuSource`), and what flies to the queue.
#[derive(Default)]
struct ToQueue {
    source: Option<Painted>,
    button: Painted,
    fly: Option<Fly>,
}

impl Global for ToQueue {}

enum Fly {
    /// Asked for; it leaves in the next frame, once its picture can be had.
    Asked(Painted),
    Flying {
        picture: Picture,
        from: Bounds<Pixels>,
        to: Bounds<Pixels>,
        since: Instant,
    },
}

/// A menu is opened on this cover; no cover when it is opened elsewhere.
pub fn menu_opened_on(cover: Option<&Painted>, cx: &mut App) {
    cx.default_global::<ToQueue>().source = cover.cloned();
}

/// Songs went into the queue from the menu: the cover it was opened on flies there.
pub fn fly_to_queue(window: &mut Window, cx: &mut App) {
    let is_still = is_still(cx);
    let to_queue = cx.default_global::<ToQueue>();
    let source = to_queue.source.take();
    if let Some(source) = source.filter(|_| !is_still) {
        to_queue.fly = Some(Fly::Asked(source));
        window.refresh();
    }
}

/// The player's queue button, which bumps when a cover lands on it.
pub fn queue_button(child: impl IntoElement, window: &mut Window, cx: &mut App) -> Group {
    let to_queue = cx.default_global::<ToQueue>();
    let button = to_queue.button.clone();
    let since = match &to_queue.fly {
        Some(Fly::Flying { since, .. }) => Some(*since),
        _ => None,
    };
    let bump = since.and_then(|since| share(since, BUMPS, window, cx)).map_or(1.0, bump);
    group(child).effect(GroupEffect { scale: point(bump, bump), ..PLAIN }).keep(&button)
}

/// `scale(1)`, `scale(1.25)` at 40 %, `scale(1)`.
fn bump(share: f32) -> f32 {
    if share < 0.4 { 1.0 + 0.25 * share / 0.4 } else { 1.25 - 0.25 * (share - 0.4) / 0.6 }
}

/// Where the copy flies, above everything: draw it over the view.
pub fn queue_flight(window: &mut Window, cx: &mut App) -> AnyElement {
    // The pictures of the frame before can be had while the view is drawn, not once it is painted.
    let now = cx.background_executor().now();
    let to_queue = cx.default_global::<ToQueue>();
    if let Some(Fly::Asked(source)) = &to_queue.fly {
        let flying = window.picture_of(source).zip(to_queue.button.bounds());
        to_queue.fly = flying.map(|(picture, to)| Fly::Flying { from: picture.bounds(), picture, to, since: now });
    }
    let flight = canvas(|_, _, _| (), |_, (), window, cx| paint(window, cx));
    flight.absolute().top_0().left_0().size_full().into_any_element()
}

fn paint(window: &mut Window, cx: &mut App) {
    let Some(ToQueue { fly: Some(Fly::Flying { picture, from, to, since }), .. }) = cx.try_global::<ToQueue>() else {
        return;
    };
    let (picture, from, to, since) = (picture.clone(), *from, *to, *since);
    let Some(share) = share(since, FLIES, window, cx) else { return };
    let side = from.size.width.min(px(LARGEST));
    let copy = Bounds::centered_at(from.center(), size(side, side));
    let shadow =
        BoxShadow::new(px(0.0), px(10.0), Rgba { r: 0.0, g: 0.0, b: 0.0, a: 0.4 }.into()).blur_radius(px(12.0));
    let corner = px(8.0);
    window.paint_group(copy, on_the_way(from, to, share), None, |window| {
        window.paint_outer_shadows(copy, Corners::all(corner), &[shadow]);
        let scale = side / from.size.width;
        let fit = GroupEffect {
            shift: copy.origin - from.origin,
            scale: point(scale, scale),
            origin: point(0.0, 0.0),
            ..PLAIN
        };
        window.with_content_mask(Some(ContentMask { bounds: copy }), |window| window.paint_picture(&picture, fit));
    });
}

/// Where the copy is, as the keyframes of `flyToQueue` say: up and over in an arc, smaller and
/// fainter as it lands.
fn on_the_way(from: Bounds<Pixels>, to: Bounds<Pixels>, share: f32) -> GroupEffect {
    let (dx, dy) = (to.center().x - from.center().x, to.center().y - from.center().y);
    // At 55 %: `translate(dx * 0.55, dy * 0.35 - 60) scale(0.7)`, still whole.
    let (x, y, scale, opacity) = if share < 0.55 {
        let part = share / 0.55;
        (dx * 0.55 * part, (dy * 0.35 - px(60.0)) * part, 1.0 - 0.3 * part, 1.0)
    } else {
        let part = (share - 0.55) / 0.45;
        let (x, y) = (dx * 0.55, dy * 0.35 - px(60.0));
        (x + (dx - x) * part, y + (dy - y) * part, 0.7 - 0.5 * part, 1.0 - 0.8 * part)
    };
    GroupEffect { opacity, shift: point(x, y), scale: point(scale, scale), ..PLAIN }
}

#[cfg(test)]
mod tests {
    use gpui_kit::{Bounds, point, px, size};

    use super::{bump, on_the_way};

    #[test]
    fn the_copy_arcs_over_and_lands_small() {
        let from = Bounds { origin: point(px(100.0), px(100.0)), size: size(px(40.0), px(40.0)) };
        let to = Bounds { origin: point(px(600.0), px(500.0)), size: size(px(40.0), px(40.0)) };
        let top = on_the_way(from, to, 0.55);
        assert_eq!((top.shift, top.scale.x, top.opacity), (point(px(275.0), px(80.0)), 0.7, 1.0));
        let landed = on_the_way(from, to, 1.0);
        assert_eq!(landed.shift, point(px(500.0), px(400.0)));
        assert!((landed.scale.x - 0.2).abs() < 1e-6 && (landed.opacity - 0.2).abs() < 1e-6);
    }

    #[test]
    fn the_button_bumps_and_comes_back() {
        assert_eq!((bump(0.0), bump(0.4), bump(1.0)), (1.0, 1.25, 1.0));
    }
}
