//! The land under the songs (`buildTerrain`, `terrainBitmap`, `minimapBitmap`): how many of them are
//! near every place of the map, smoothed, with the lines of equal height round it, and its pictures.

use std::collections::HashMap;

use image::{Rgba, RgbaImage};

use super::plane::{Dot, Spot, spot};

/// The land goes on past the map's square by this share of it on every side, so it is not cut
/// straight round the songs at the edge.
pub const MARGIN: f64 = 0.1;
/// The side of the land, in sides of the map.
pub const SPAN: f64 = 1.0 + 2.0 * MARGIN;
/// The heights a line is drawn at; the first is the shore.
const LEVELS: [f32; 3] = [0.07, 0.3, 0.6];
const SHORE: f32 = LEVELS[0];
/// Places along a side of the field, and pixels along a side of its picture: fine enough for a sharp
/// shore when the map is near.
const FIELD: usize = 200;
const PICTURE: u32 = 1024;
/// How far a song raises the land, in places of the field.
const REACH: isize = 6;
const SIGMA: f64 = 2.6;
/// Half of the shore's width, in heights: about a pixel of the picture.
const SOFT: f32 = 0.004;

/// The heights, 0 to 1, and the lines of equal height.
pub struct Land {
    side: usize,
    heights: Vec<f32>,
    pub contours: Vec<Contour>,
}

pub struct Contour {
    pub level: f32,
    /// In places of the map.
    pub lines: Vec<Vec<Spot>>,
}

/// The colours of the land by its height, and how much it covers.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Colors {
    low: [f32; 3],
    high: [f32; 3],
    alpha: f32,
}

impl Colors {
    pub fn of(is_dark: bool) -> Self {
        if is_dark {
            Self { low: [52.0, 63.0, 90.0], high: [92.0, 106.0, 144.0], alpha: 190.0 }
        } else {
            Self { low: [205.0, 214.0, 231.0], high: [166.0, 180.0, 208.0], alpha: 175.0 }
        }
    }

    /// The colour at this height, and 0 to 255 of how much it covers.
    fn at(&self, height: f32) -> ([f32; 3], f32) {
        let up = ((height - SHORE) / (1.0 - SHORE)).clamp(0.0, 1.0);
        let color = std::array::from_fn(|at| self.low[at] + (self.high[at] - self.low[at]) * up);
        let shore = ((height - (SHORE - SOFT)) / (2.0 * SOFT + 1e-6)).clamp(0.0, 1.0);
        (color, shore * self.alpha)
    }
}

impl Land {
    pub fn new(dots: &[Dot]) -> Self {
        let mut heights = raised(dots, FIELD);
        // Against nearly the highest, so one dense cluster does not flatten the rest.
        let mut sorted: Vec<f32> = heights.iter().copied().filter(|height| *height > 0.0).collect();
        sorted.sort_unstable_by(f32::total_cmp);
        let top = sorted.get((sorted.len() as f64 * 0.97) as usize).copied().unwrap_or(1.0);
        heights.iter_mut().for_each(|height| *height = (*height / top).min(1.0));
        let contours =
            LEVELS.into_iter().map(|level| Contour { level, lines: contour(&heights, FIELD, level) }).collect();
        Self { side: FIELD, heights, contours }
    }

    /// The height at a place of the land's own square, between the four nearest of the field.
    fn height(&self, x: f32, y: f32) -> f32 {
        let last = self.side - 1;
        let cell = |along: f32| {
            let along = along.clamp(0.0, 1.0) * last as f32;
            let first = (along as usize).min(last - 1);
            (first, along - first as f32)
        };
        let ((column, right), (row, down)) = (cell(x), cell(y));
        let at = |column: usize, row: usize| self.heights[row * self.side + column];
        let top = at(column, row) * (1.0 - right) + at(column + 1, row) * right;
        let bottom = at(column, row + 1) * (1.0 - right) + at(column + 1, row + 1) * right;
        top * (1.0 - down) + bottom * down
    }

    /// The picture the map is drawn over. Where there is no land it has its colour all the same, at
    /// no strength, so that a stretched shore does not fade into black.
    pub fn picture(&self, colors: Colors) -> RgbaImage {
        let last = (PICTURE - 1) as f32;
        RgbaImage::from_fn(PICTURE, PICTURE, |x, y| {
            let (color, alpha) = colors.at(self.height(x as f32 / last, y as f32 / last));
            let [red, green, blue] = color.map(|part| part.round() as u8);
            Rgba([red, green, blue, alpha.round() as u8])
        })
    }

    /// The whole map on `side` pixels, its songs drawn in `ink`.
    pub fn small_picture(&self, dots: &[Dot], side: u32, colors: Colors, ink: [f32; 3]) -> RgbaImage {
        /// Samples along a side of a pixel.
        const FINE: usize = 3;
        /// What a song takes of the 148 px the map is drawn on, and how strongly.
        const SONG: f64 = 1.5 / 148.0;
        const ROOM: f64 = 2.0 / 148.0;
        const STRENGTH: f32 = 0.55;
        let pixels = side as usize;
        // Premultiplied, 0 to 1.
        let mut drawn = vec![[0.0f32; 4]; pixels * pixels];
        for (at, pixel) in drawn.iter_mut().enumerate() {
            let along = |cell: usize, part: usize| {
                let on_map = (cell as f64 + (part as f64 + 0.5) / FINE as f64) / side as f64;
                ((on_map + MARGIN) / SPAN) as f32
            };
            for part in 0..FINE * FINE {
                let (x, y) = (along(at % pixels, part % FINE), along(at / pixels, part / FINE));
                let (color, alpha) = colors.at(self.height(x, y));
                let alpha = alpha / 255.0 / (FINE * FINE) as f32;
                pixel[3] += alpha;
                (0..3).for_each(|at| pixel[at] += color[at] / 255.0 * alpha);
            }
        }
        let wide = SONG * side as f64;
        // How much of a pixel lies from `start` on for the width of a song.
        let covered = |pixel: usize, start: f64| {
            ((start + wide).min(pixel as f64 + 1.0) - start.max(pixel as f64)).max(0.0) as f32
        };
        for dot in dots {
            let start = |along: f64| along * (1.0 - ROOM) * side as f64;
            let (left, top) = (start(dot.at.x), start(dot.at.y));
            let cells = |start: f64| start.max(0.0) as usize..pixels.min((start + wide).ceil().max(0.0) as usize);
            for row in cells(top) {
                for column in cells(left) {
                    let alpha = STRENGTH * covered(column, left) * covered(row, top);
                    let pixel = &mut drawn[row * pixels + column];
                    (0..3).for_each(|at| pixel[at] = ink[at] * alpha + pixel[at] * (1.0 - alpha));
                    pixel[3] = alpha + pixel[3] * (1.0 - alpha);
                }
            }
        }
        RgbaImage::from_fn(side, side, |x, y| {
            let [red, green, blue, alpha] = drawn[y as usize * pixels + x as usize];
            let part = |part: f32| if alpha > 0.0 { (part / alpha * 255.0).round() as u8 } else { 0 };
            Rgba([part(red), part(green), part(blue), (alpha * 255.0).round() as u8])
        })
    }
}

/// How much every song raises the land round it. A wide hill: land with smooth shores, not a bubble
/// round each of them.
fn raised(dots: &[Dot], side: usize) -> Vec<f32> {
    let hill: Vec<f32> = (-REACH..=REACH)
        .flat_map(|down| (-REACH..=REACH).map(move |right| (right * right + down * down) as f64))
        .map(|far| (-far / (2.0 * SIGMA * SIGMA)).exp() as f32)
        .collect();
    let mut heights = vec![0.0f32; side * side];
    let cell = |along: f64| ((along + MARGIN) / SPAN * (side - 1) as f64 + 0.5).floor() as isize;
    for dot in dots {
        let (column, row) = (cell(dot.at.x), cell(dot.at.y));
        for (at, height) in hill.iter().enumerate() {
            let across = 2 * REACH + 1;
            let (x, y) = (column - REACH + at as isize % across, row - REACH + at as isize / across);
            if x >= 0 && y >= 0 && x < side as isize && y < side as isize {
                heights[y as usize * side + x as usize] += height;
            }
        }
    }
    heights
}

/// An edge between two neighbours of the field: the one at its left or top end, and its direction.
type Edge = (usize, bool);

/// The lines at this height (marching squares), each in one piece.
fn contour(heights: &[f32], side: usize, level: f32) -> Vec<Vec<Spot>> {
    let across = |at: usize| (at, true);
    let down = |at: usize| (at, false);
    let mut pieces: Vec<[Edge; 2]> = Vec::new();
    for at in (0..side * (side - 1)).filter(|at| at % side < side - 1) {
        let is_over = |at: usize| heights[at] >= level;
        let corners = [at, at + 1, at + side + 1, at + side].map(is_over);
        let [top, right, bottom, left] = [across(at), down(at + 1), across(at + side), down(at)];
        match corners.map(u8::from) {
            [0, 0, 0, 0] | [1, 1, 1, 1] => {}
            [0, 0, 0, 1] | [1, 1, 1, 0] => pieces.push([left, bottom]),
            [0, 0, 1, 0] | [1, 1, 0, 1] => pieces.push([bottom, right]),
            [0, 0, 1, 1] | [1, 1, 0, 0] => pieces.push([left, right]),
            [0, 1, 0, 0] | [1, 0, 1, 1] => pieces.push([top, right]),
            [0, 1, 1, 0] | [1, 0, 0, 1] => pieces.push([top, bottom]),
            [0, 1, 1, 1] | [1, 0, 0, 0] => pieces.push([left, top]),
            [0, 1, 0, 1] => pieces.extend([[left, top], [bottom, right]]),
            _ => pieces.extend([[left, bottom], [top, right]]),
        }
    }
    let place = |(at, is_across): Edge| {
        let other = if is_across { at + 1 } else { at + side };
        let (from, to) = (heights[at] as f64, heights[other] as f64);
        let along = if from == to { 0.5 } else { (level as f64 - from) / (to - from) };
        let (right, under) = if is_across { (along, 0.0) } else { (0.0, along) };
        let on_map = |along: f64| along * SPAN / (side - 1) as f64 - MARGIN;
        spot(on_map((at % side) as f64 + right), on_map((at / side) as f64 + under))
    };
    joined(&pieces).into_iter().map(|line| line.into_iter().map(place).collect()).collect()
}

/// The pieces put end to end. An edge is crossed once, so no more than two pieces meet at it.
fn joined(pieces: &[[Edge; 2]]) -> Vec<Vec<Edge>> {
    let mut meeting: HashMap<Edge, Vec<usize>> = HashMap::with_capacity(pieces.len());
    for (at, piece) in pieces.iter().enumerate() {
        piece.iter().for_each(|edge| meeting.entry(*edge).or_default().push(at));
    }
    let mut is_taken = vec![false; pieces.len()];
    // First the lines that end at the edge of the field, from their ends, then the closed ones.
    let ends = (0..pieces.len()).filter(|at| pieces[*at].iter().any(|edge| meeting[edge].len() == 1));
    let order: Vec<usize> = ends.chain(0..pieces.len()).collect();
    let mut lines = Vec::new();
    for first in order {
        if is_taken[first] {
            continue;
        }
        let [from, to] = pieces[first];
        let is_turned = meeting[&to].len() == 1;
        let (from, mut end) = if is_turned { (to, from) } else { (from, to) };
        is_taken[first] = true;
        let mut line = vec![from, end];
        while let Some(&next) = meeting[&end].iter().find(|at| !is_taken[**at]) {
            is_taken[next] = true;
            let [from, to] = pieces[next];
            end = if from == end { to } else { from };
            line.push(end);
        }
        lines.push(line);
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dots(places: &[(f64, f64)]) -> Vec<Dot> {
        places.iter().map(|(x, y)| Dot { at: spot(*x, *y), weight: 0.5 }).collect()
    }

    #[test]
    fn the_land_rises_round_the_songs() {
        let land = Land::new(&dots(&[(0.3, 0.5), (0.7, 0.5)]));
        let at = |x: f64, y: f64| land.height(((x + MARGIN) / SPAN) as f32, ((y + MARGIN) / SPAN) as f32);
        assert!(at(0.3, 0.5) > 0.9 && at(0.7, 0.5) > 0.9, "{}", at(0.3, 0.5));
        assert_eq!(at(0.5, 0.5), 0.0);
        assert!(at(0.32, 0.5) < at(0.31, 0.5));
        let shore = &land.contours[0];
        assert_eq!(shore.lines.len(), 2, "two islands");
        for line in &shore.lines {
            assert_eq!(line.first(), line.last(), "each shore goes all the way round");
            assert!(line.iter().all(|place| (place.y - 0.5).abs() < 0.05));
        }
    }

    #[test]
    fn a_line_that_leaves_the_field_is_one_piece_too() {
        let side = 5;
        // The left half is high.
        let heights: Vec<f32> = (0..side * side).map(|at| if at % side < 2 { 1.0 } else { 0.0 }).collect();
        let lines = contour(&heights, side, 0.5);
        assert_eq!(lines.len(), 1);
        assert_eq!(lines[0].len(), side);
        assert!(lines[0].iter().all(|place| (place.x - (1.5 * SPAN / 4.0 - MARGIN)).abs() < 1e-9));
    }

    #[test]
    fn the_pictures_show_land_and_songs() {
        let songs = dots(&[(0.5, 0.5)]);
        let land = Land::new(&songs);
        let picture = land.picture(Colors::of(true));
        assert_eq!(picture.get_pixel(0, 0).0, [52, 63, 90, 0], "its colour at no strength");
        let Rgba([red, _, _, alpha]) = *picture.get_pixel(PICTURE / 2, PICTURE / 2);
        assert!(red > 80 && alpha == 190, "{red} {alpha}");
        let small = land.small_picture(&songs, 148, Colors::of(true), [1.0; 3]);
        assert_eq!(small.get_pixel(5, 5).0[3], 0);
        let Rgba([red, _, _, alpha]) = *small.get_pixel(73, 73);
        assert!(red > 150 && alpha > 200, "{red} {alpha}");
    }

    #[test]
    fn no_songs_make_no_land() {
        let land = Land::new(&[]);
        assert!(land.contours.iter().all(|contour| contour.lines.is_empty()));
        assert!(land.picture(Colors::of(false)).pixels().all(|pixel| pixel.0[3] == 0));
    }
}
