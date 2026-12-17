//! The plane of the map (`mapCanvas.ts`): where a place of the 0..1 square is on the screen, what is
//! under the mouse, and the lines that reach past the edges of the view. Lengths are in CSS pixels
//! of the box the map is drawn in.

use std::f64::consts::PI;

/// Around the map when all of it is shown.
const PAD: f64 = 28.0;
/// How far the map can be taken, over the size at which all of it is shown.
const LEAST_ZOOM: f64 = 0.5;
const MOST_ZOOM: f64 = 40.0;
/// Cells along a side of the grid the dots are found by.
const CELLS: usize = 64;

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Spot {
    pub x: f64,
    pub y: f64,
}

pub fn spot(x: f64, y: f64) -> Spot {
    Spot { x, y }
}

impl Spot {
    pub fn far_from(self, other: Self) -> f64 {
        (self.x - other.x).hypot(self.y - other.y)
    }

    fn towards(self, other: Self, share: f64) -> Self {
        spot(self.x + (other.x - self.x) * share, self.y + (other.y - self.y) * share)
    }
}

/// The width and the height of the box.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct View {
    pub width: f64,
    pub height: f64,
}

impl View {
    pub fn middle(self) -> Spot {
        spot(self.width / 2.0, self.height / 2.0)
    }

    /// Whether this place is in the box or not farther from it than `room`.
    pub fn has(self, at: Spot, room: f64) -> bool {
        at.x > -room && at.y > -room && at.x < self.width + room && at.y < self.height + room
    }
}

/// How the map stands in the box: a place of it is on the screen at `corner` and `k` times itself.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Camera {
    pub k: f64,
    pub corner: Spot,
}

impl Camera {
    /// All of the map in the middle of the box.
    pub fn fitted(view: View) -> Self {
        let k = (view.width.min(view.height) - PAD * 2.0).max(1.0);
        Self { k, corner: spot((view.width - k) / 2.0, (view.height - k) / 2.0) }
    }

    /// This place of the map in the middle of the box.
    pub fn over(place: Spot, k: f64, view: View) -> Self {
        let middle = view.middle();
        Self { k, corner: spot(middle.x - place.x * k, middle.y - place.y * k) }
    }

    pub fn on_screen(self, place: Spot) -> Spot {
        spot(self.corner.x + place.x * self.k, self.corner.y + place.y * self.k)
    }

    pub fn on_map(self, at: Spot) -> Spot {
        spot((at.x - self.corner.x) / self.k, (at.y - self.corner.y) / self.k)
    }

    /// How much larger the map is than when all of it is shown.
    pub fn zoom(self, fitted: Self) -> f64 {
        self.k / fitted.k
    }

    /// Nearer by `factor`, with what is at this place of the screen left there.
    pub fn nearer(self, fitted: Self, at: Spot, factor: f64) -> Self {
        let k = (self.k * factor).clamp(fitted.k * LEAST_ZOOM, fitted.k * MOST_ZOOM);
        let factor = k / self.k;
        let corner = spot(at.x - (at.x - self.corner.x) * factor, at.y - (at.y - self.corner.y) * factor);
        Self { k, corner }
    }

    pub fn moved(self, x: f64, y: f64) -> Self {
        Self { corner: spot(self.corner.x + x, self.corner.y + y), ..self }
    }

    /// On the way to `other`. The map grows evenly, and everything on it goes straight to its place.
    pub fn towards(self, other: Self, share: f64) -> Self {
        let k = self.k * (other.k / self.k).powf(share);
        let grows = other.k - self.k;
        let share = if grows.abs() > self.k * 1e-6 { (k - self.k) / grows } else { share };
        Self { k, corner: self.corner.towards(other.corner, share) }
    }
}

/// The radius of a song's dot: larger for what Smart Shuffle leans to, and a little with the zoom.
pub fn radius(weight: f64, zoom: f64) -> f64 {
    (2.0 + 4.5 * weight) * zoom.sqrt().clamp(1.0, 2.4)
}

/// A song on the plane.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Dot {
    pub at: Spot,
    pub weight: f64,
}

/// The dots by the cell of a grid over the map they are in.
#[derive(Debug, Clone, Default)]
pub struct Grid(Vec<Vec<u32>>);

impl Grid {
    pub fn new(dots: &[Dot]) -> Self {
        let mut cells = vec![Vec::new(); CELLS * CELLS];
        let cell = |along: f64| ((along * CELLS as f64).floor().max(0.0) as usize).min(CELLS - 1);
        for (at, dot) in dots.iter().enumerate() {
            cells[cell(dot.at.y) * CELLS + cell(dot.at.x)].push(at as u32);
        }
        Self(cells)
    }

    /// The dot whose edge is nearest to this place of the screen and not farther than `reach`.
    pub fn near(&self, dots: &[Dot], camera: Camera, zoom: f64, at: Spot, reach: f64) -> Option<usize> {
        if self.0.is_empty() {
            return None;
        }
        let (place, room) = (camera.on_map(at), (reach + radius(1.0, zoom)) / camera.k);
        let cells = |along: f64| {
            let cell = |along: f64| (along * CELLS as f64).floor().clamp(0.0, CELLS as f64 - 1.0) as usize;
            cell(along - room)..=cell(along + room)
        };
        let mut best = None;
        let mut nearest = reach;
        for row in cells(place.y) {
            for column in cells(place.x) {
                for &found in &self.0[row * CELLS + column] {
                    let dot = dots[found as usize];
                    let far = camera.on_screen(dot.at).far_from(at) - radius(dot.weight, zoom);
                    if far < nearest {
                        (best, nearest) = (Some(found as usize), far);
                    }
                }
            }
        }
        best
    }
}

/// The dots inside a line drawn round them, in places of the map.
pub fn inside(dots: &[Dot], round: &[Spot]) -> Vec<usize> {
    if round.len() < 3 {
        return Vec::new();
    }
    let is_inside = |at: Spot| {
        let mut is_inside = false;
        let mut last = round[round.len() - 1];
        for &corner in round {
            let crosses = (corner.y > at.y) != (last.y > at.y);
            if crosses && at.x < (last.x - corner.x) * (at.y - corner.y) / (last.y - corner.y) + corner.x {
                is_inside = !is_inside;
            }
            last = corner;
        }
        is_inside
    };
    dots.iter().enumerate().filter(|(_, dot)| is_inside(dot.at)).map(|(at, _)| at).collect()
}

/// The part of a straight line that is in the box, with `room` around it, as shares of the line.
fn part(from: Spot, to: Spot, view: View, room: f64) -> Option<(f64, f64)> {
    let (mut first, mut last) = (0.0_f64, 1.0_f64);
    for (at, step, end) in [(from.x, to.x - from.x, view.width), (from.y, to.y - from.y, view.height)] {
        let (low, high) = (-room - at, end + room - at);
        if step == 0.0 {
            if low > 0.0 || high < 0.0 {
                return None;
            }
            continue;
        }
        let (enters, leaves) = if step > 0.0 { (low / step, high / step) } else { (high / step, low / step) };
        (first, last) = (first.max(enters), last.min(leaves));
    }
    (first < last).then_some((first, last))
}

/// What is to be seen of a line through these places: the pieces of it in the box, with `room`
/// around it.
pub fn seen(line: &[Spot], view: View, room: f64) -> Vec<Vec<Spot>> {
    let mut pieces: Vec<Vec<Spot>> = Vec::new();
    let mut goes_on = false;
    for ends in line.windows(2) {
        let (from, to) = (ends[0], ends[1]);
        let Some((first, last)) = part(from, to, view, room) else {
            goes_on = false;
            continue;
        };
        let end = if last < 1.0 { from.towards(to, last) } else { to };
        match pieces.last_mut().filter(|_| goes_on && first <= 0.0) {
            Some(piece) => piece.push(end),
            None => pieces.push(vec![if first > 0.0 { from.towards(to, first) } else { from }, end]),
        }
        goes_on = last >= 1.0;
    }
    pieces
}

/// The dashes of a line that are to be seen, `dash` long with `gap` between them. A dash goes round
/// a corner, and the pattern is the same whatever part of the line is in the box.
pub fn dashes(line: &[Spot], dash: f64, gap: f64, view: View, room: f64) -> Vec<Vec<Spot>> {
    let pitch = dash + gap;
    let mut pieces: Vec<Vec<Spot>> = Vec::new();
    // How far along the whole line this stretch of it begins.
    let mut begins = 0.0;
    // The number of the dash that the last piece ends with, if it goes round the corner.
    let mut open: Option<i64> = None;
    for ends in line.windows(2) {
        let (from, to) = (ends[0], ends[1]);
        let long = from.far_from(to);
        if long == 0.0 {
            continue;
        }
        let was_open = open.take();
        if let Some((first, last)) = part(from, to, view, room) {
            let (first, last) = (begins + first * long, begins + last * long);
            let at = |along: f64| from.towards(to, (along - begins) / long);
            for number in (first / pitch).floor() as i64..=(last / pitch).floor() as i64 {
                let starts = number as f64 * pitch;
                let (start, end) = (starts.max(first), (starts + dash).min(last));
                if start >= end {
                    continue;
                }
                let is_same = was_open == Some(number) && start <= begins;
                match pieces.last_mut().filter(|_| is_same) {
                    Some(piece) => piece.push(at(end)),
                    None => pieces.push(vec![at(start), at(end)]),
                }
                open = (end >= begins + long && starts + dash > end).then_some(number);
            }
        }
        begins += long;
    }
    pieces
}

/// Points round a circle, for the outlines that are not drawn as dots.
pub fn round(middle: Spot, radius: f64) -> impl Iterator<Item = Spot> {
    const CORNERS: usize = 12;
    (0..CORNERS).map(move |at| {
        let (sine, cosine) = (2.0 * PI * at as f64 / CORNERS as f64).sin_cos();
        spot(middle.x + radius * cosine, middle.y + radius * sine)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const VIEW: View = View { width: 1000.0, height: 656.0 };

    fn dot(x: f64, y: f64) -> Dot {
        Dot { at: spot(x, y), weight: 0.5 }
    }

    #[test]
    fn all_of_the_map_stands_in_the_middle() {
        let fitted = Camera::fitted(VIEW);
        assert_eq!(fitted.k, 600.0);
        assert_eq!(fitted.on_screen(spot(0.5, 0.5)), VIEW.middle());
        assert_eq!(fitted.zoom(fitted), 1.0);
        assert_eq!(Camera::fitted(View::default()).k, 1.0, "no box yet");
    }

    #[test]
    fn what_is_under_the_mouse_stays_under_it() {
        let fitted = Camera::fitted(VIEW);
        let mouse = spot(700.0, 100.0);
        let place = fitted.on_map(mouse);
        let near = fitted.nearer(fitted, mouse, 5.0);
        assert!((near.zoom(fitted) - 5.0).abs() < 1e-9);
        assert!(near.on_screen(place).far_from(mouse) < 1e-9);
        assert_eq!(near.nearer(fitted, mouse, 1e9).zoom(fitted), MOST_ZOOM);
        assert_eq!(near.nearer(fitted, mouse, 1e-9).zoom(fitted), LEAST_ZOOM);
    }

    #[test]
    fn on_the_way_everything_goes_straight_to_its_place() {
        let from = Camera::fitted(VIEW);
        let to = Camera::over(spot(0.2, 0.9), from.k * 9.0, VIEW);
        for place in [spot(0.2, 0.9), spot(0.7, 0.1)] {
            let (start, end) = (from.on_screen(place), to.on_screen(place));
            let half = from.towards(to, 0.5);
            assert!((half.k - from.k * 3.0).abs() < 1e-6, "it grows as much in each half");
            let on_the_way = half.on_screen(place);
            let long = start.far_from(on_the_way) + on_the_way.far_from(end);
            assert!((long - start.far_from(end)).abs() < 1e-6, "{place:?}");
        }
        let there = from.towards(to, 1.0);
        assert!((there.k - to.k).abs() < 1e-6 && there.corner.far_from(to.corner) < 1e-6);
        let aside = from.moved(100.0, 0.0);
        assert_eq!(from.towards(aside, 0.5), from.moved(50.0, 0.0));
    }

    #[test]
    fn the_nearest_dot_within_reach_is_found() {
        let dots = [dot(0.5, 0.5), dot(0.52, 0.5), dot(0.0, 1.0)];
        let (grid, fitted) = (Grid::new(&dots), Camera::fitted(VIEW));
        let near = |at: Spot, reach: f64| grid.near(&dots, fitted, 1.0, at, reach);
        let middle = VIEW.middle();
        assert_eq!(near(middle, 8.0), Some(0));
        assert_eq!(near(spot(middle.x + 9.0, middle.y), 8.0), Some(1));
        assert_eq!(near(spot(middle.x, middle.y + 13.0), 8.0), None, "its edge is 8.75 away");
        assert_eq!(near(spot(middle.x, middle.y + 13.0), 24.0), Some(0));
        assert_eq!(near(fitted.on_screen(spot(0.0, 1.0)), 8.0), Some(2), "at the very edge of the map");
        assert_eq!(Grid::default().near(&dots, fitted, 1.0, middle, 8.0), None);
    }

    #[test]
    fn a_line_round_dots_picks_them() {
        let dots = [dot(0.5, 0.5), dot(0.9, 0.5), dot(0.45, 0.2)];
        // A U, with the third dot between its arms.
        let round = [(0.4, 0.1), (0.4, 0.8), (0.6, 0.8), (0.6, 0.1), (0.5, 0.1), (0.5, 0.4), (0.42, 0.4), (0.42, 0.1)];
        let round: Vec<Spot> = round.into_iter().map(|(x, y)| spot(x, y)).collect();
        assert_eq!(inside(&dots, &round), [0]);
        assert_eq!(inside(&dots, &round[..2]), [0; 0]);
    }

    #[test]
    fn only_what_is_in_the_box_is_drawn_of_a_line() {
        let whole = [spot(10.0, 10.0), spot(50.0, 10.0), spot(50.0, 60.0)];
        assert_eq!(seen(&whole, VIEW, 0.0), [whole.to_vec()]);
        // It leaves the box, turns outside and comes back.
        let out = [spot(500.0, 100.0), spot(1500.0, 100.0), spot(1500.0, 200.0), spot(500.0, 200.0)];
        let pieces = [vec![spot(500.0, 100.0), spot(1000.0, 100.0)], vec![spot(1000.0, 200.0), spot(500.0, 200.0)]];
        assert_eq!(seen(&out, VIEW, 0.0), pieces);
        assert!(seen(&[spot(-5.0, -5.0), spot(-5.0, 700.0)], VIEW, 0.0).is_empty());
        assert_eq!(seen(&[spot(-5.0, -5.0), spot(-5.0, 700.0)], VIEW, 10.0).len(), 1);
    }

    #[test]
    fn dashes_keep_their_places_whatever_is_seen_of_the_line() {
        let line = [spot(0.0, 10.0), spot(12.0, 10.0), spot(12.0, 30.0)];
        let drawn = dashes(&line, 5.0, 6.0, VIEW, 0.0);
        let corner = vec![spot(11.0, 10.0), spot(12.0, 10.0), spot(12.0, 14.0)];
        assert_eq!(drawn[0], [spot(0.0, 10.0), spot(5.0, 10.0)]);
        assert_eq!(drawn[1], corner, "a dash goes round the corner");
        assert_eq!(drawn[2], [spot(12.0, 20.0), spot(12.0, 25.0)]);
        assert_eq!(drawn.len(), 3);
        // Far out of the box on both sides: only the dashes in it are made, in step with the rest.
        let long = [spot(-1_100_000.0, 10.0), spot(1_100_000.0, 10.0)];
        let drawn = dashes(&long, 5.0, 6.0, VIEW, 0.0);
        assert_eq!(drawn.len(), 91);
        assert_eq!(drawn[0], [spot(0.0, 10.0), spot(5.0, 10.0)]);
    }
}
