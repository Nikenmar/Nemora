//! `ThemePreview.tsx`: the picture of a theme, a miniature of the window in that theme's own colours;
//! for "as Windows has it" the two halves of a light and a dark one.

use std::f32::consts::FRAC_PI_2;

use gpui_kit::*;

use crate::css::css;
use crate::theme::Tokens;

/// The radius of the picture's corners inside its border, in CSS pixels.
const CORNER: f32 = 7.0;

/// A piece of the miniature, in parts of its width and height.
struct Piece {
    at: (f32, f32),
    size: (f32, f32),
    color: Hsla,
    radii: Radii,
}

/// How the corners of a piece are rounded.
enum Radii {
    /// Like a pill.
    Full,
    /// Only where it meets the corners of the picture: top left, top right, bottom right, bottom left.
    Frame([bool; 4]),
    /// By so many CSS pixels.
    All(f32),
}

fn faded(color: Rgba, alpha: f32) -> Hsla {
    Rgba { a: color.a * alpha, ..color }.into()
}

/// The window drawn with the colours of a theme. Its parts stand as the grid and the gaps of the
/// view's markup put them in a picture of 150 by 89 pixels.
fn pieces(t: &Tokens) -> Vec<Piece> {
    let chrome: Hsla = t.chrome.into();
    let frame = |at, size, color, corners| Piece { at, size, color, radii: Radii::Frame(corners) };
    let pill = |at, size, color| Piece { at, size, color, radii: Radii::Full };
    let mut pieces = vec![
        frame((0.0, 0.0), (1.0, 1.0), t.canvas.into(), [true; 4]),
        frame((0.0, 0.0), (1.0, 0.1), chrome, [true, true, false, false]),
        frame((0.0, 0.1), (0.26, 0.74), chrome, [false; 4]),
        frame((0.0, 0.84), (1.0, 0.16), chrome, [false, false, true, true]),
        frame((0.0, 0.84), (1.0, 0.0112), t.line.into(), [false; 4]),
        pill((0.026, 0.1525), (0.208, 0.0619), t.accent.into()),
        pill((0.026, 0.2554), (0.156, 0.0412), t.line.into()),
        pill((0.026, 0.3378), (0.1387, 0.0412), t.line.into()),
        pill((0.026, 0.4201), (0.156, 0.0412), t.line.into()),
        pill((0.3192, 0.1996), (0.2072, 0.0639), faded(t.ink, 0.8)),
        pill((0.4803, 0.8920), (0.0398, 0.0669), t.ink.into()),
    ];
    for row in 0..3 {
        let top = 0.3081 + 0.1214 * row as f32;
        pieces.push(Piece {
            at: (0.3192, top),
            size: (0.0456, 0.0767),
            color: faded(t.echo, 0.6),
            radii: Radii::All(2.0),
        });
        pieces.push(pill((0.4021, top + 0.0211), (0.5387, 0.0345), t.line.into()));
    }
    pieces
}

/// The outline of a box with rounded corners, the corners as short lines.
fn outline(bounds: Bounds<Pixels>, radii: [f32; 4]) -> Vec<Point<f32>> {
    const STEPS: usize = 6;
    let (left, top) = (f32::from(bounds.left()), f32::from(bounds.top()));
    let (right, bottom) = (f32::from(bounds.right()), f32::from(bounds.bottom()));
    let [tl, tr, br, bl] = radii;
    let corners = [
        (left + tl, top + tl, tl, 2.0),
        (right - tr, top + tr, tr, 3.0),
        (right - br, bottom - br, br, 0.0),
        (left + bl, bottom - bl, bl, 1.0),
    ];
    let mut points = Vec::new();
    for (x, y, radius, quarter) in corners {
        for step in 0..=STEPS {
            let angle = (quarter + step as f32 / STEPS as f32) * FRAC_PI_2;
            points.push(point(x + radius * angle.cos(), y + radius * angle.sin()));
            if radius == 0.0 {
                break;
            }
        }
    }
    points
}

/// The part of a convex outline below the line from the picture's top right corner to its bottom left.
fn lower_half(points: &[Point<f32>], picture: Bounds<Pixels>) -> Vec<Point<f32>> {
    let (left, top) = (f32::from(picture.left()), f32::from(picture.top()));
    let (width, height) = (f32::from(picture.size.width), f32::from(picture.size.height));
    let side = |p: &Point<f32>| (p.x - left) / width + (p.y - top) / height - 1.0;
    let mut kept = Vec::new();
    for (index, from) in points.iter().enumerate() {
        let to = &points[(index + 1) % points.len()];
        let (a, b) = (side(from), side(to));
        if a >= 0.0 {
            kept.push(*from);
        }
        if (a >= 0.0) != (b >= 0.0) {
            let share = a / (a - b);
            kept.push(point(from.x + (to.x - from.x) * share, from.y + (to.y - from.y) * share));
        }
    }
    kept
}

/// The miniature of a theme over its whole box, or only the half of it below the diagonal.
fn miniature(t: &Tokens, is_half: bool) -> impl IntoElement + use<> {
    let pieces = pieces(t);
    canvas(
        |_, _, _| (),
        move |picture, (), window, _| {
            for piece in pieces {
                let at = point(picture.size.width * piece.at.0, picture.size.height * piece.at.1);
                let bounds = Bounds::new(
                    picture.origin + at,
                    size(picture.size.width * piece.size.0, picture.size.height * piece.size.1),
                );
                let corner = f32::from(css(CORNER));
                let radii = match piece.radii {
                    Radii::Full => [f32::from(bounds.size.width.min(bounds.size.height)) / 2.0; 4],
                    Radii::Frame(corners) => corners.map(|is_round| if is_round { corner } else { 0.0 }),
                    Radii::All(radius) => [f32::from(css(radius)); 4],
                };
                let points = outline(bounds, radii);
                let kept = if is_half { lower_half(&points, picture) } else { points.clone() };
                if !is_half || kept == points {
                    let [top_left, top_right, bottom_right, bottom_left] = radii.map(px);
                    let corners = Corners { top_left, top_right, bottom_right, bottom_left };
                    window.paint_quad(fill(bounds, piece.color).corner_radii(corners));
                } else if let [first, rest @ ..] = kept.as_slice()
                    && rest.len() > 1
                {
                    let mut path = PathBuilder::fill();
                    path.move_to(first.map(px));
                    rest.iter().for_each(|to| path.line_to(to.map(px)));
                    path.close();
                    if let Ok(path) = path.build() {
                        window.paint_path(path, piece.color);
                    }
                }
            }
        },
    )
    .absolute()
    .inset_0()
}

/// One theme, or the light one with the dark one over its lower half.
pub fn theme_preview(whole: &Tokens, half: Option<&Tokens>, t: &Tokens) -> Div {
    let shadow = BoxShadow::new(px(0.0), css(6.0), faded(t.shade, 0.18)).blur_radius(css(16.0) / 2.0);
    div()
        .relative()
        .flex_none()
        .w(css(160.0))
        .h(css(96.0))
        .rounded(css(8.0))
        .border(px(1.0))
        .border_color(t.line)
        .shadow(vec![shadow])
        .child(miniature(whole, false))
        .children(half.map(|half| miniature(half, true)))
}

#[cfg(test)]
mod tests {
    use gpui_kit::{Bounds, point, px, size};

    use super::{lower_half, outline};

    #[test]
    fn the_half_below_the_diagonal_is_a_triangle() {
        let picture = Bounds::new(point(px(0.0), px(0.0)), size(px(100.0), px(50.0)));
        let half = lower_half(&outline(picture, [0.0; 4]), picture);
        assert!(half.contains(&point(100.0, 50.0)) && !half.contains(&point(0.0, 0.0)));
        assert!(half.iter().all(|p| p.x / 100.0 + p.y / 50.0 >= 0.999));

        let above = Bounds::new(point(px(5.0), px(5.0)), size(px(20.0), px(5.0)));
        assert!(lower_half(&outline(above, [0.0; 4]), picture).is_empty());
        let below = outline(Bounds::new(point(px(80.0), px(40.0)), size(px(10.0), px(5.0))), [1.0; 4]);
        assert_eq!(lower_half(&below, picture), below);
    }
}
