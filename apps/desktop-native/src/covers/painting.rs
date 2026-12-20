//! What a cover is made into before it is drawn: shrunk, blurred behind a head of a page, laid in a
//! mosaic or in a fan of sleeves.

use std::path::PathBuf;

use image::{DynamicImage, GenericImageView, Rgba, RgbaImage};

use super::{CoverCache, Stock};
use crate::filter::{Filter, apply_to_cover};

/// Covers laid side by side, turned and cut by their box (`MultipleArtworksCover.tsx`).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(super) struct Mosaic {
    pub files: Vec<Option<PathBuf>>,
    pub size: MosaicSize,
    /// A hundred CSS pixels in device ones.
    pub unit: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum MosaicSize {
    /// Five covers in three columns.
    Small,
    /// Ten in five.
    Large,
}

impl MosaicSize {
    /// Where the covers stand, in columns and rows, and how many of both each takes: what the view's
    /// grid comes to.
    fn places(self) -> &'static [(u32, u32, u32)] {
        match self {
            Self::Small => &[(0, 0, 1), (1, 0, 2), (0, 1, 1), (0, 2, 2), (2, 2, 1)],
            Self::Large => &[
                (0, 0, 2),
                (2, 0, 1),
                (3, 0, 2),
                (2, 1, 1),
                (0, 2, 2),
                (2, 2, 1),
                (3, 2, 2),
                (2, 3, 1),
                (0, 4, 2),
                (2, 4, 1),
            ],
        }
    }

    fn columns(self) -> u32 {
        match self {
            Self::Small => 3,
            Self::Large => 5,
        }
    }

    /// The corners of its small covers, in CSS pixels; a big one has the second.
    fn corners(self) -> (f32, f32) {
        match self {
            Self::Small => (2.0, 6.0),
            Self::Large => (6.0, 6.0),
        }
    }
}

/// The picture filling a wide box as the head of a page has it behind: blurred, its colours stronger,
/// and then a quarter larger (`scale-125 blur-[56px] saturate-[1.2]`), so past its faded edges there
/// is nothing at the corners only.
pub(super) fn backdrop(picture: &RgbaImage, width: u32, height: u32, blur: u32) -> RgbaImage {
    let filter = Filter { blur: blur as f32, saturate: 1.2, ..Filter::default() };
    behind(picture, (width, height), filter, 1.25, |_, _| 1.0)
}

/// The cover's light in the corner of Home where its jacket lies (`.sleeve-reflection`).
pub(super) fn reflection(picture: &RgbaImage, width: u32, height: u32, blur: u32) -> RgbaImage {
    let filter = Filter { blur: blur as f32, saturate: 1.4, ..Filter::default() };
    // `linear-gradient(100deg, black 14%, rgb(0 0 0 / 0.19) 40%, transparent 95%)` over the box.
    let (down, across) = 10.0_f32.to_radians().sin_cos();
    let (wide, tall) = (width as f32, height as f32);
    let length = wide * across + tall * down;
    behind(picture, (width, height), filter, 1.3, |x, y| {
        let at = ((x - wide / 2.0) * across + (y - tall / 2.0) * down) / length + 0.5;
        let seen = if at < 0.14 {
            1.0
        } else if at < 0.4 {
            1.0 - 0.81 * (at - 0.14) / 0.26
        } else {
            (0.19 * (0.95 - at) / 0.55).max(0.0)
        };
        seen * 0.68
    })
}

/// The cover behind the answer of Song Guessr (`scale-150 object-cover blur-3xl`).
pub(super) fn glow(picture: &RgbaImage, width: u32, height: u32, blur: u32) -> RgbaImage {
    behind(picture, (width, height), Filter { blur: blur as f32, ..Filter::default() }, 1.5, |_, _| 1.0)
}

/// The picture filling a box, filtered and then enlarged `zoom` times about the middle of the box;
/// `seen` says how much of it stays at a place.
fn behind(
    picture: &RgbaImage,
    (width, height): (u32, u32),
    filter: Filter,
    zoom: f32,
    seen: impl Fn(f32, f32) -> f32,
) -> RgbaImage {
    let blurred = apply_to_cover(picture, width, height, filter);
    let (scale, pad) = (blurred.scale as f32, blurred.pad as f32);
    let place = |at: f32, side: u32| {
        let middle = side as f32 / 2.0;
        ((at - middle) / zoom + middle + pad) / scale - 0.5
    };
    RgbaImage::from_fn(width, height, |x, y| {
        let [x, y] = [x, y].map(|at| at as f32 + 0.5);
        let mut pixel = between(&blurred.image, place(x, width), place(y, height));
        pixel[3] = (f32::from(pixel[3]) * seen(x, y)).round() as u8;
        pixel
    })
}

/// How much larger than its box a mosaic is (`scale-150`).
const LARGER: f32 = 1.5;

/// How far down the shadows of a cover in a mosaic fall, the deviation of their blur and how much they
/// are drawn in, in CSS pixels (`shadow-xl`), each a tenth as strong as black.
const FALLING: [(f32, f32, f32); 2] = [(20.0, 12.5, 5.0), (8.0, 5.0, 6.0)];

pub(super) fn laid(mosaic: &Mosaic, width: u32, height: u32) -> RgbaImage {
    let Mosaic { files, size, unit } = mosaic;
    // The covers lie straight at the size they are drawn at, then the whole is turned.
    let css = |length: f32| length * *unit as f32 / 100.0 * LARGER;
    let (gap, columns) = (css(4.0), size.columns());
    let wide = width as f32 * LARGER;
    let side = (wide - gap * (columns + 1) as f32) / columns as f32;
    let places = size.places();
    let rows = places.iter().map(|(_, row, span)| row + span).max().unwrap_or(0);
    let tall = side * rows as f32 + gap * (rows + 1) as f32;
    let (sheet_width, sheet_height) = (wide.ceil() as u32 + 1, tall.ceil() as u32 + 1);
    // Multiplied by its alpha until the end.
    let mut sheet = vec![[0.0f32; 4]; (sheet_width * sheet_height) as usize];
    for ((column, row, span), file) in places.iter().zip(files.iter().cycle()) {
        let whole = side * *span as f32 + gap * (span - 1) as f32;
        let Some(picture) = CoverCache::whole(file.as_deref(), Stock::Song) else { continue };
        let edge = whole.round().max(1.0) as u32;
        let cover = scaled(middle(picture), edge, edge);
        let corner = css(if *span > 1 { size.corners().1 } else { size.corners().0 });
        let at = |place: u32| (gap + (side + gap) * place as f32).round();
        let (left, top, half) = (at(*column), at(*row), edge as f32 / 2.0);
        // It lies over the covers before it, and so does its shadow.
        for (number, under) in sheet.iter_mut().enumerate() {
            let (x, y) = ((number as u32 % sheet_width) as f32 - left, (number as u32 / sheet_width) as f32 - top);
            let (across, down) = (x + 0.5 - half, y + 0.5 - half);
            for (fall, blur, less) in FALLING {
                let half = half - css(less);
                let shadow = 0.1 * lit(across, half, css(blur)) * lit(down - css(fall), half, css(blur));
                put(under, [0.0; 3], shadow);
            }
            if x >= 0.0 && y >= 0.0 && x < edge as f32 && y < edge as f32 {
                let (x, y) = (x as u32, y as u32);
                let [r, g, b, a] = cover.get_pixel(x, y).0.map(f32::from);
                put(under, [r, g, b], a / 255.0 * within(x, y, edge, corner));
            }
        }
    }
    let sheet = unmultiplied(&sheet, sheet_width, sheet_height);
    let (across, down) = (wide / 2.0, tall / 2.0);
    let turn = std::f32::consts::FRAC_1_SQRT_2;
    RgbaImage::from_fn(width, height, |x, y| {
        // The middle of the turn is the grid's, which is taller than the box.
        let (dx, dy) = (x as f32 + 0.5 - across / LARGER, y as f32 + 0.5 - down / LARGER);
        between(&sheet, across + (dx + dy) * turn - 0.5, down + (dy - dx) * turn - 0.5)
    })
}

/// How much of a pixel is inside a square of this side with round corners.
fn within(x: u32, y: u32, side: u32, corner: f32) -> f32 {
    let into = |place: u32| {
        let place = place as f32 + 0.5;
        (corner - place.min(side as f32 - place)).max(0.0)
    };
    (corner - into(x).hypot(into(y)) + 0.5).clamp(0.0, 1.0)
}

/// The colour between four pixels, each as strong as it is opaque; nothing past the edges.
fn between(sheet: &RgbaImage, x: f32, y: f32) -> Rgba<u8> {
    let (left, top) = (x.floor(), y.floor());
    let mut sum = [0.0f32; 4];
    for (column, row) in [(0.0, 0.0), (1.0, 0.0), (0.0, 1.0), (1.0, 1.0)] {
        let share = (1.0 - (x - left - column).abs()) * (1.0 - (y - top - row).abs());
        let (column, row) = (left + column, top + row);
        if column < 0.0 || row < 0.0 {
            continue;
        }
        let Some(pixel) = sheet.get_pixel_checked(column as u32, row as u32) else { continue };
        let alpha = f32::from(pixel[3]) * share;
        for channel in 0..3 {
            sum[channel] += f32::from(pixel[channel]) * alpha;
        }
        sum[3] += alpha;
    }
    let alpha = sum[3].max(f32::EPSILON);
    Rgba([sum[0] / alpha, sum[1] / alpha, sum[2] / alpha, sum[3]].map(|channel| channel.round() as u8))
}

/// How much larger than a sleeve the picture of its fan is: every card of it fits, with its shadow.
pub const FAN: f32 = 2.2;

/// The covers of the mix as a fan of sleeves (`.mix-sleeves`), the first one the deepest.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(super) struct Fan {
    pub files: Vec<Option<PathBuf>>,
    /// The side of a sleeve and the middle of the fan in the picture, in eighths of a device pixel.
    pub sleeve: u32,
    pub middle: [u32; 2],
    /// A hundred CSS pixels in device ones.
    pub unit: u32,
}

impl Fan {
    /// A square picture of this side.
    pub fn painted(&self, side: u32) -> RgbaImage {
        /// How high each of the last four stands, in sleeves, and how it is turned; one alone stands
        /// straight.
        const PLACES: [(f32, f32); 4] = [(-0.43, -23.0), (-0.29, -16.0), (-0.15, -8.0), (0.0, 0.0)];
        const TURN: f32 = 12.0;
        let files = &self.files;
        let sleeve = self.sleeve as f32 / 8.0;
        let css = |length: f32| length * self.unit as f32 / 100.0;
        let [middle_x, middle_y] = self.middle.map(|at| at as f32 / 8.0);
        let places = if files.len() == 1 { &[(-0.14, 0.0)][..] } else { &PLACES[PLACES.len() - files.len().min(4)..] };
        // Multiplied by its alpha until the end.
        let mut sheet = vec![[0.0f32; 4]; (side * side) as usize];
        for (file, (up, turn)) in files.iter().zip(places) {
            let Some(picture) = CoverCache::whole(file.as_deref(), Stock::Song) else { continue };
            let cover = Halves::of(middle(picture), sleeve);
            let (lean, upright) = TURN.to_radians().sin_cos();
            let (x, y) = (middle_x - up * sleeve * lean, middle_y + up * sleeve * upright);
            let (sin, cos) = (TURN + turn).to_radians().sin_cos();
            let (half, corner) = (sleeve / 2.0, sleeve * 0.05);
            for (at, pixel) in sheet.iter_mut().enumerate() {
                let (dx, dy) = ((at as u32 % side) as f32 + 0.5 - x, (at as u32 / side) as f32 + 0.5 - y);
                let (across, down) = (dx * cos + dy * sin, dy * cos - dx * sin);
                // `0 -4px 16px rgb(0 0 0 / 0.35)`.
                let shadow = 0.35 * lit(across, half, css(8.0)) * lit(down + css(4.0), half, css(8.0));
                put(pixel, [0.0, 0.0, 0.0], shadow);
                let (past_x, past_y) = (across.abs() - half + corner, down.abs() - half + corner);
                let away = past_x.max(0.0).hypot(past_y.max(0.0)) + past_x.max(past_y).min(0.0) - corner;
                let covered = (0.5 - away).clamp(0.0, 1.0);
                if covered > 0.0 {
                    let [r, g, b, a] = cover.at(across / sleeve + 0.5, down / sleeve + 0.5);
                    put(pixel, [r, g, b], covered * a / 255.0);
                }
            }
        }
        unmultiplied(&sheet, side, side)
    }
}

/// The picture of pixels multiplied by their alpha.
fn unmultiplied(sheet: &[[f32; 4]], width: u32, height: u32) -> RgbaImage {
    RgbaImage::from_fn(width, height, |x, y| {
        let [r, g, b, a] = sheet[(y * width + x) as usize];
        let whole = a.max(f32::EPSILON);
        Rgba([r / whole, g / whole, b / whole, a * 255.0].map(|channel| channel.round() as u8))
    })
}

/// Lays a colour of this strength over a pixel multiplied by its alpha.
fn put(pixel: &mut [f32; 4], colour: [f32; 3], alpha: f32) {
    for (channel, colour) in pixel.iter_mut().zip(colour) {
        *channel = *channel * (1.0 - alpha) + colour * alpha;
    }
    pixel[3] = pixel[3] * (1.0 - alpha) + alpha;
}

/// How much of a blurred edge-to-edge strip, `half` wide on each side of its middle, is at a place.
fn lit(at: f32, half: f32, blur: f32) -> f32 {
    /// The share of a Gaussian below `x` of its deviations, near enough for a shadow.
    fn below(x: f32) -> f32 {
        1.0 / (1.0 + (-1.5976 * x - 0.070_565 * x * x * x).exp())
    }
    below((half - at) / blur) - below((-half - at) / blur)
}

/// The square in the middle of a picture (`object-cover`).
pub(super) fn middle(picture: DynamicImage) -> RgbaImage {
    let (width, height) = picture.dimensions();
    let side = width.min(height);
    if width == height {
        return picture.into_rgba8();
    }
    picture.crop_imm((width - side) / 2, (height - side) / 2, side, side).into_rgba8()
}

/// The middle of a picture in the shape of `width` by `height`: as wide as it is and less high, or
/// as high and less wide.
pub(super) fn filled(picture: DynamicImage, width: u32, height: u32) -> RgbaImage {
    let (across, down) = picture.dimensions();
    if [width, height, across, down].contains(&0) {
        return picture.into_rgba8();
    }
    let (wide, high) = (u64::from(width), u64::from(height));
    let (cut_across, cut_down) = if u64::from(across) * high > u64::from(down) * wide {
        ((u64::from(down) * wide / high).max(1) as u32, down)
    } else {
        (across, (u64::from(across) * high / wide).max(1) as u32)
    };
    picture.crop_imm((across - cut_across) / 2, (down - cut_down) / 2, cut_across, cut_down).into_rgba8()
}

/// How far Skia moves from a halved picture towards the sharper one before it.
const SHARPER: f32 = 0.5;

/// The two halved copies of a picture nearest to a size it is drawn at, as Skia's trilinear sampling
/// takes them, and how far from the first to the second.
struct Halves {
    sharp: RgbaImage,
    soft: RgbaImage,
    part: f32,
}

impl Halves {
    fn of(picture: RgbaImage, width: f32) -> Self {
        let halvings = ((picture.width() as f32 / width.max(1.0)).log2() - SHARPER).max(0.0);
        let (whole, part) = (halvings as u32, halvings.fract());
        let mut sharp = picture;
        for _ in 0..whole {
            sharp = halved(&sharp);
        }
        let soft = if part > 0.0 && sharp.width() > 1 { halved(&sharp) } else { sharp.clone() };
        Self { sharp, soft, part }
    }

    /// The colour at a place, in shares of the picture's sides.
    fn at(&self, across: f32, down: f32) -> [f32; 4] {
        let read = |picture: &RgbaImage| {
            let inside = |share: f32, side: u32| (share * side as f32 - 0.5).clamp(0.0, side as f32 - 1.0);
            between(picture, inside(across, picture.width()), inside(down, picture.height())).0.map(f32::from)
        };
        let (near, far) = (read(&self.sharp), read(&self.soft));
        std::array::from_fn(|channel| near[channel] + (far[channel] - near[channel]) * self.part)
    }
}

/// A square picture at another size, as Chromium draws it: from its [`Halves`], each read between
/// its pixels. Measured on covers of 512 px drawn at 84, 129 and 175: no pixel further than 8 from
/// the reference's, where an even shrinking left up to a fifth of them.
pub(super) fn scaled(mut picture: RgbaImage, width: u32, height: u32) -> RgbaImage {
    if picture.dimensions() == (width, height) {
        return picture;
    }
    // What is seen through has no colour to give to its neighbours.
    let is_whole = picture.pixels().all(|pixel| pixel.0[3] == 255);
    if !is_whole {
        picture.pixels_mut().for_each(|Rgba([r, g, b, a])| {
            [r, g, b].into_iter().for_each(|channel| *channel = (u32::from(*channel) * u32::from(*a) / 255) as u8);
        });
    }
    let Halves { sharp, soft, part } = Halves::of(picture, width as f32);
    let (sharp, soft) = (Between::new(&sharp, width, height), Between::new(&soft, width, height));
    RgbaImage::from_fn(width, height, |x, y| {
        let (near, far) = (sharp.at(x, y), soft.at(x, y));
        let mut color: [f32; 4] = std::array::from_fn(|channel| near[channel] + (far[channel] - near[channel]) * part);
        if !is_whole && color[3] > 0.0 {
            let alpha = color[3] / 255.0;
            color[..3].iter_mut().for_each(|channel| *channel /= alpha);
        }
        Rgba(color.map(|channel| channel.round() as u8))
    })
}

/// A picture read at the pixels of another size, between its own (bilinear).
struct Between<'a> {
    picture: &'a RgbaImage,
    columns: Vec<(u32, u32, f32)>,
    rows: Vec<(u32, u32, f32)>,
}

impl<'a> Between<'a> {
    fn new(picture: &'a RgbaImage, width: u32, height: u32) -> Self {
        // Where each new pixel falls among the old ones, and how far past the first of the two.
        let places = |old: u32, new: u32| {
            (0..new)
                .map(|at| {
                    let place = (at as f32 + 0.5) * old as f32 / new as f32 - 0.5;
                    let before = place.floor();
                    (before.max(0.0) as u32, ((before + 1.0) as u32).min(old - 1), place - before)
                })
                .collect()
        };
        Self { picture, columns: places(picture.width(), width), rows: places(picture.height(), height) }
    }

    fn at(&self, x: u32, y: u32) -> [f32; 4] {
        let ((left, right, over), (top, bottom, down)) = (self.columns[x as usize], self.rows[y as usize]);
        let corner = |x, y| self.picture.get_pixel(x, y).0.map(f32::from);
        let (a, b, c, d) = (corner(left, top), corner(right, top), corner(left, bottom), corner(right, bottom));
        std::array::from_fn(|channel| {
            let upper = a[channel] + (b[channel] - a[channel]) * over;
            let lower = c[channel] + (d[channel] - c[channel]) * over;
            upper + (lower - upper) * down
        })
    }
}

/// Every four pixels as one.
fn halved(picture: &RgbaImage) -> RgbaImage {
    RgbaImage::from_fn(picture.width() / 2, picture.height() / 2, |x, y| {
        let four =
            [(0, 0), (1, 0), (0, 1), (1, 1)].map(|(right, down)| picture.get_pixel(x * 2 + right, y * 2 + down).0);
        Rgba(std::array::from_fn(|channel| {
            let sum: u32 = four.iter().map(|pixel| u32::from(pixel[channel])).sum();
            ((sum + 2) / 4) as u8
        }))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pictures_keep_their_middle_and_their_look() {
        let grey = |width, height| RgbaImage::from_pixel(width, height, Rgba([90, 120, 30, 255]));
        let made = scaled(middle(DynamicImage::ImageRgba8(grey(512, 300))), 175, 174);
        assert_eq!(made, grey(175, 174));
        // Larger than it is.
        assert_eq!(scaled(grey(10, 10), 38, 38), grey(38, 38));
        // A wide picture keeps its middle in the shape it is drawn in.
        let cut = filled(DynamicImage::ImageRgba8(grey(2660, 1140)), 1000, 250);
        assert_eq!(cut.dimensions(), (2660, 665));
        assert_eq!(filled(DynamicImage::ImageRgba8(grey(400, 300)), 100, 100).dimensions(), (300, 300));

        // Left half black, right half white: the halves stay where they were.
        let split = RgbaImage::from_fn(128, 128, |x, _| Rgba(if x < 64 { [0, 0, 0, 255] } else { [255; 4] }));
        let made = scaled(split, 38, 38);
        assert_eq!((made.get_pixel(17, 5).0[0], made.get_pixel(20, 5).0[0]), (0, 255));

        // White beside nothing stays white where it thins out.
        let half = RgbaImage::from_fn(100, 100, |x, _| if x < 33 { Rgba([0; 4]) } else { Rgba([255; 4]) });
        let made = scaled(half, 38, 38);
        assert!(made.pixels().any(|pixel| (1..255).contains(&pixel.0[3])));
        assert!(made.pixels().all(|pixel| pixel.0[3] == 0 || pixel.0[0] > 250));
    }
}
