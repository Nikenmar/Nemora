//! The map as it is drawn (`drawBase`, `drawOverlay`): the land with its lines, the songs as dots and
//! from near as covers, the names of the islands, and over them where the music goes, what the mouse
//! is on and what is being picked.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;

use gpui_kit::*;
use nemora_core::tastemap::{LINK_ARTIST, LINK_SESSION, Point as Song};

use super::chart::Chart;
use super::land::{MARGIN, SPAN};
use super::plane::{Camera, Spot, View, dashes, radius, round, seen, spot};
use crate::covers::{CoverCache, Stock};
use crate::css::ZOOM;
use crate::fonts::SANS;
use crate::theme::{Appearance, Tokens};

/// From this zoom the songs show their covers, unless there are more of them than this in the box.
const COVERS_FROM: f64 = 7.0;
const MOST_COVERS: usize = 500;
/// The largest a cover gets, as a radius.
const COVER: f64 = 26.0;
/// How far out of the box a song still counts as in it.
const ROOM: f64 = 40.0;
/// Smart Shuffle leans to a song of this weight enough for it to glow.
const GLOWS_FROM: f64 = 0.72;
/// The longest title under a cover, in letters.
const TITLE: usize = 22;

type Color = [f32; 3];

const COOL: Color = [86.0, 118.0, 168.0];
const WARM: Color = [236.0, 128.0, 64.0];
const CALM: Color = [70.0, 140.0, 200.0];
const LOUD: Color = [226.0, 72.0, 86.0];

/// What the colour of a dot tells.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Cover,
    Island,
    Shuffle,
    Tier,
    Fresh,
    Energy,
}

impl Mode {
    pub const ALL: [Self; 6] = [Self::Cover, Self::Island, Self::Shuffle, Self::Tier, Self::Fresh, Self::Energy];

    /// The name of the mode and what it tells, as the keys of their words.
    pub fn keys(self) -> (&'static str, &'static str) {
        match self {
            Self::Cover => ("tasteMap.modeCover", "tasteMap.legendCover"),
            Self::Island => ("tasteMap.modeIsland", "tasteMap.legendIsland"),
            Self::Shuffle => ("tasteMap.modeShuffle", "tasteMap.legendShuffle"),
            Self::Tier => ("tasteMap.modeTier", "tasteMap.legendTier"),
            Self::Fresh => ("tasteMap.modeFresh", "tasteMap.legendFresh"),
            Self::Energy => ("tasteMap.modeEnergy", "tasteMap.legendEnergy"),
        }
    }
}

/// What the map is drawn from, for one frame.
pub struct Scene {
    pub chart: Arc<Chart>,
    /// None while it is being painted.
    pub land: Option<Arc<RenderImage>>,
    pub camera: Camera,
    pub zoom: f64,
    pub view: View,
    pub mode: Mode,
    /// The songs picked, by their places; the others step back.
    pub picked: Option<Rc<HashSet<usize>>>,
    pub labels: Vec<Label>,
    /// The files of the covers known so far.
    pub covers: Rc<HashMap<usize, PathBuf>>,
    pub pictures: Rc<CoverCache>,
    /// 0 to 1 while the songs come up.
    pub shown: f64,
    /// The day it is, of the user's.
    pub today: i64,
    pub hovered: Option<usize>,
    /// What was heard in this session, what comes next and a way chosen across the map.
    pub trail: Rc<Vec<usize>>,
    pub route: Rc<Vec<usize>>,
    pub journey: Rc<Vec<usize>>,
    /// The song that plays, and how far its ring has spread, 0 to 1.
    pub current: Option<usize>,
    pub pulse: f64,
    /// Where the middle of the area to pick is on the screen, and its radius.
    pub area: Option<(Spot, f64)>,
    /// The line being drawn round songs, in places of the map.
    pub lasso: Vec<Spot>,
}

/// The name of an island on the map.
#[derive(Debug, Clone, PartialEq)]
pub struct Label {
    pub island: usize,
    words: SharedString,
    /// The middle of its foot on the screen.
    pub at: Spot,
    pub size: f64,
}

/// The hair space between the letters of an island's name, of their size. Browsers without one in
/// the font put this much.
const HAIR: f32 = 1.0 / 16.0;

fn shaped(words: SharedString, size: f64, weight: f32, color: Rgba, window: &Window) -> ShapedLine {
    let font = Font { family: SANS.into(), weight: FontWeight(weight), ..window.text_style().font() };
    shaped_in(font, words, size, color, window)
}

/// The name of an island, set like the names of an atlas: each letter by itself.
fn atlas(words: SharedString, size: f64, color: Rgba, window: &Window) -> ShapedLine {
    let features = FontFeatures(Arc::new(vec![("kern".into(), 0), letter_spacing_feature(HAIR)]));
    let font = Font { family: SANS.into(), weight: FontWeight(600.0), features, ..window.text_style().font() };
    shaped_in(font, words, size, color, window)
}

fn shaped_in(font: Font, words: SharedString, size: f64, color: Rgba, window: &Window) -> ShapedLine {
    let run = TextRun {
        len: words.len(),
        font,
        color: color.into(),
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    window.text_system().shape_line(words, long(size), &[run], None)
}

/// A length of the map's canvas in the window.
pub fn long(length: f64) -> Pixels {
    px((length * ZOOM as f64) as f32)
}

/// The names of the islands that fit, larger islands first; more of them appear as the map grows.
pub fn labels(
    chart: &Chart,
    names: &[SharedString],
    camera: Camera,
    zoom: f64,
    view: View,
    window: &Window,
) -> Vec<Label> {
    let total = chart.songs.len();
    let least = (total as f64 / (40.0 * zoom * zoom)).max(5.0);
    let mut islands: Vec<_> =
        chart.islands.iter().filter(|island| !island.loose && island.size as f64 >= least).collect();
    islands.sort_by_key(|island| std::cmp::Reverse(island.size));
    let mut taken: Vec<[f64; 4]> = Vec::new();
    let mut labels = Vec::new();
    for island in islands {
        let Some(name) = names.get(island.id) else { continue };
        let name = name.to_uppercase();
        let size = (11.0 + 60.0 * island.size as f64 / total as f64).clamp(11.0, 22.0).round();
        let letters = name.encode_utf16().count() as f64;
        let wide = f32::from(shaped(name.clone().into(), size, 600.0, Rgba::default(), window).width()) / ZOOM;
        let wide = wide as f64 + letters * size * 0.12;
        let at = camera.on_screen(spot(island.x, island.y));
        let [left, top, right, bottom] = [at.x - wide / 2.0 - 6.0, at.y - size, at.x + wide / 2.0 + 6.0, at.y + 6.0];
        if right < 0.0 || left > view.width || bottom < 0.0 || top > view.height {
            continue;
        }
        let meets = |other: &[f64; 4]| other[0] < right && left < other[2] && other[1] < bottom && top < other[3];
        if taken.iter().any(meets) {
            continue;
        }
        taken.push([left, top, right, bottom]);
        labels.push(Label { island: island.id, words: name.into(), at, size });
    }
    labels
}

/// Whether the covers are shown, and the songs in the box.
pub fn in_view(chart: &Chart, camera: Camera, zoom: f64, view: View) -> (bool, Vec<usize>) {
    let is_seen = |at: &usize| view.has(camera.on_screen(chart.dots[*at].at), ROOM);
    let seen: Vec<usize> = (0..chart.dots.len()).filter(is_seen).collect();
    (zoom >= COVERS_FROM && seen.len() <= MOST_COVERS, seen)
}

fn mix(from: Color, to: Color, share: f64) -> Color {
    std::array::from_fn(|at| (from[at] + (to[at] - from[at]) * share as f32).round())
}

fn of(color: Color, alpha: f64) -> Rgba {
    let [r, g, b] = color.map(|part| part / 255.0);
    Rgba { r, g, b, a: alpha as f32 }
}

fn parts(color: Rgba) -> Color {
    [color.r, color.g, color.b].map(|part| part * 255.0)
}

/// Spread by the golden angle, so that islands next to each other in the list differ.
fn of_island(island: usize, is_dark: bool) -> Color {
    let hue = (island as f64 * 137.508 % 360.0).round() as f32 / 360.0;
    let (saturation, lightness) = if is_dark { (0.58, 0.62) } else { (0.52, 0.44) };
    parts(hsla(hue, saturation, lightness, 1.0).into())
}

/// `#rrggbb`.
fn written(color: &str) -> Option<Color> {
    let hex = u32::from_str_radix(color.strip_prefix('#').filter(|hex| hex.len() == 6)?, 16).ok()?;
    Some([16, 8, 0].map(|shift| (hex >> shift & 0xff) as f32))
}

/// The colour of a dot, and how strongly it shows.
fn color_of(song: &Song, mode: Mode, today: i64, t: &Tokens) -> (Color, f64) {
    let quiet = parts(t.ink_faint);
    match mode {
        Mode::Cover => (song.tone.as_deref().and_then(written).unwrap_or_else(|| parts(t.ink_dim)), 0.9),
        Mode::Island => (of_island(song.island, t.appearance == Appearance::Dark), 0.9),
        Mode::Tier => song.tier_value.map_or((quiet, 0.5), |value| (mix(COOL, WARM, value), 0.95)),
        Mode::Shuffle => (mix(COOL, WARM, song.weight.powf(0.7)), 0.35 + 0.65 * song.weight),
        Mode::Fresh => song.last_day.map_or((quiet, 0.4), |day| {
            let age = ((today - day) as f64 / 180.0).clamp(0.0, 1.0);
            (parts(t.accent), 1.0 - 0.8 * age)
        }),
        Mode::Energy => song.energy.map_or((quiet, 0.4), |energy| (mix(CALM, LOUD, energy), 0.95)),
    }
}

/// The colour of what links two songs, by the strongest of it: heard together, over an artist, over
/// a tier.
fn of_link(kinds: u8) -> Color {
    match strongest(kinds) {
        LINK_SESSION => [236.0, 128.0, 64.0],
        LINK_ARTIST => [96.0, 160.0, 240.0],
        _ => [160.0, 120.0, 230.0],
    }
}

/// The strongest kind of a link.
pub fn strongest(kinds: u8) -> u8 {
    [LINK_SESSION, LINK_ARTIST].into_iter().find(|kind| kinds & kind != 0).unwrap_or(nemora_core::tastemap::LINK_TIER)
}

/// The canvas a [`Scene`] is drawn on: lengths of the map at their places in the window.
struct Pen<'a> {
    origin: Point<Pixels>,
    view: View,
    window: &'a mut Window,
}

impl Pen<'_> {
    fn place(&self, at: Spot) -> Point<Pixels> {
        self.origin + point(long(at.x), long(at.y))
    }

    /// The square round a circle.
    fn square(&self, middle: Spot, radius: f64) -> Bounds<Pixels> {
        let corner = self.place(spot(middle.x - radius, middle.y - radius));
        Bounds::new(corner, size(long(radius * 2.0), long(radius * 2.0)))
    }

    fn disc(&mut self, middle: Spot, radius: f64, color: Rgba) {
        let square = self.square(middle, radius);
        self.window.paint_quad(fill(square, color).corner_radii(long(radius)));
    }

    fn ring(&mut self, middle: Spot, radius: f64, wide: f64, color: Rgba) {
        let outer = radius + wide / 2.0;
        let (square, nothing) = (self.square(middle, outer), transparent_black());
        self.window.paint_quad(quad(square, long(outer), nothing, long(wide), color, BorderStyle::Solid));
    }

    /// Lines of one colour; where they cross, it is no stronger.
    fn lines(&mut self, lines: &[Vec<Spot>], wide: f64, is_round: bool, color: Rgba) {
        let stroke = if is_round {
            StrokeOptions { line_cap: LineCap::Round, line_join: LineJoin::Round, ..StrokeOptions::default() }
        } else {
            StrokeOptions::default()
        };
        let stroke = StrokeOptions { line_width: f32::from(long(wide)), ..stroke };
        let mut path = PathBuilder::default().with_style(PathStyle::Stroke(stroke));
        for line in lines.iter().filter(|line| line.len() > 1) {
            path.move_to(self.place(line[0]));
            line[1..].iter().for_each(|at| path.line_to(self.place(*at)));
        }
        self.path(path, color);
    }

    fn path(&mut self, path: PathBuilder, color: Rgba) {
        match path.build() {
            Ok(path) => self.window.paint_path(path, color),
            Err(error) => log::warn!("a line of the taste map: {error}"),
        }
    }

    /// Words with the middle of their foot here.
    fn words(&mut self, line: &ShapedLine, foot: Spot, cx: &mut App) {
        let (wide, high) = (line.width(), line.ascent + line.descent);
        let corner = self.place(foot) - point(wide / 2.0, line.ascent);
        if let Err(error) = line.paint(corner, high, TextAlign::Left, None, self.window, cx) {
            log::warn!("a name on the taste map: {error}");
        }
    }
}

impl Scene {
    pub fn paint(&self, origin: Point<Pixels>, t: &Tokens, window: &mut Window, cx: &mut App) {
        let mut pen = Pen { origin, view: self.view, window };
        pen.window.with_free_edges(|window| {
            let mut pen = Pen { origin, view: self.view, window };
            self.paint_land(&mut pen, t);
            let (has_covers, songs) = in_view(&self.chart, self.camera, self.zoom, self.view);
            self.paint_songs(&mut pen, &songs, has_covers, t, cx);
        });
        self.paint_names(&mut pen, t, cx);
        pen.window.with_free_edges(|window| {
            let mut pen = Pen { origin, view: self.view, window };
            self.paint_ways(&mut pen, t);
            self.paint_marks(&mut pen, t);
        });
    }

    fn paint_land(&self, pen: &mut Pen, t: &Tokens) {
        let corner = pen.place(self.camera.on_screen(spot(-MARGIN, -MARGIN)));
        let side = long(SPAN * self.camera.k);
        let bounds = Bounds::new(corner, size(side, side));
        let shown = self.shown as f32;
        if let Some(land) = self.land.clone() {
            let painted = pen.window.with_element_opacity(Some(shown), |window| {
                window.paint_image(bounds, bounds, Corners::default(), land, 0, false)
            });
            if let Err(error) = painted {
                log::warn!("the land of the taste map: {error}");
            }
        }
        for contour in &self.chart.land.contours {
            let on_screen =
                |line: &Vec<Spot>| -> Vec<Spot> { line.iter().map(|place| self.camera.on_screen(*place)).collect() };
            let lines: Vec<Vec<Spot>> =
                contour.lines.iter().flat_map(|line| seen(&on_screen(line), self.view, 2.0)).collect();
            let level = contour.level as f64;
            let color = match t.appearance {
                Appearance::Dark => of([200.0, 210.0, 235.0], (0.07 + level * 0.12) * self.shown),
                Appearance::Light => of([60.0, 70.0, 100.0], (0.08 + level * 0.14) * self.shown),
            };
            pen.lines(&lines, 1.0, false, color);
        }
    }

    fn is_picked(&self, at: usize) -> bool {
        self.picked.as_ref().is_none_or(|picked| picked.contains(&at))
    }

    fn paint_songs(&self, pen: &mut Pen, songs: &[usize], has_covers: bool, t: &Tokens, cx: &mut App) {
        let (zoom, shown) = (self.zoom, self.shown);
        let cover = (6.0 + zoom * 1.4).min(COVER);
        let place = |at: usize| self.camera.on_screen(self.chart.dots[at].at);

        // A light round what Smart Shuffle leans to most, as one shape wherever the circles meet.
        let mut glow = PathBuilder::default().with_style(PathStyle::Fill(FillOptions { fill_rule: FillRule::NonZero }));
        for &at in songs {
            let weight = self.chart.dots[at].weight;
            if weight < GLOWS_FROM || !self.is_picked(at) {
                continue;
            }
            let wide = long(if has_covers { cover } else { radius(weight, zoom) } * 2.2 * shown);
            let middle = pen.place(place(at));
            let (left, right) = (point(middle.x - wide, middle.y), point(middle.x + wide, middle.y));
            glow.move_to(right);
            glow.arc_to(point(wide, wide), px(0.0), false, true, left);
            glow.arc_to(point(wide, wide), px(0.0), false, true, right);
            glow.close();
        }
        pen.path(glow, Rgba { a: (0.16 * shown) as f32, ..t.accent });

        // The dots with the songs that have no cover yet, over the covers.
        let mut dots = Vec::new();
        pen.window.paint_layer(|window| {
            let pen = Pen { origin: pen.origin, view: pen.view, window };
            for &at in songs {
                let picture = (has_covers && self.is_picked(at)).then(|| self.cover(at, pen.window)).flatten();
                let Some(picture) = picture else {
                    dots.push(at);
                    continue;
                };
                let (square, corner) = (pen.square(place(at), cover), Corners::all(long(cover)));
                let painted = pen.window.with_element_opacity(Some(shown as f32), |window| {
                    window.paint_image(square, square, corner, picture, 0, false)
                });
                if let Err(error) = painted {
                    log::warn!("a cover on the taste map: {error}");
                }
            }
        });
        pen.window.paint_layer(|window| {
            let mut pen = Pen { origin: pen.origin, view: pen.view, window };
            for at in dots {
                let (song, dot) = (&self.chart.songs[at], self.chart.dots[at]);
                let (color, strength) = color_of(song, self.mode, self.today, t);
                // The songs on no island yet are quiet, so that the islands are seen at once.
                let is_loose = self.chart.islands.get(song.island).is_some_and(|island| island.loose);
                let strength = match self.is_picked(at) {
                    false => 0.15,
                    true if is_loose && !has_covers => strength * 0.4,
                    true => strength,
                };
                let color = of(color, (strength * 20.0).round() / 20.0 * shown);
                let own = radius(dot.weight, zoom) * if is_loose { 0.7 } else { 1.0 };
                let wide = (if has_covers { cover * 0.6 } else { own } * shown).max(0.5);
                // Never heard: only a ring.
                if song.plays == 0 && song.heard_ms == 0 {
                    pen.ring(place(at), wide, 1.2, color);
                } else {
                    pen.disc(place(at), wide, color);
                }
            }
        });
        if has_covers {
            let ink = Rgba { a: t.ink.a * shown as f32, ..t.ink };
            for &at in songs.iter().filter(|at| self.is_picked(**at)) {
                let title = &self.chart.songs[at].title;
                let title = match title.char_indices().nth(TITLE) {
                    Some(_) => title.chars().take(TITLE - 1).chain(['…']).collect::<String>(),
                    None => title.clone(),
                };
                let foot = place(at);
                let line = shaped(title.replace('\n', " ").into(), 11.0, 500.0, ink, pen.window);
                pen.words(&line, spot(foot.x, foot.y + cover + 13.0), cx);
            }
        }
    }

    fn cover(&self, at: usize, window: &mut Window) -> Option<Arc<RenderImage>> {
        // Of the largest size it is drawn at, so that it is not made anew while the map grows.
        self.pictures.ask_for(self.covers.get(&at)?, Stock::Song, long(COVER * 2.0), window)
    }

    fn paint_names(&self, pen: &mut Pen, t: &Tokens, cx: &mut App) {
        let alpha = 0.9 * self.shown;
        let ink = match t.appearance {
            Appearance::Dark => of([232.0, 236.0, 248.0], 0.92 * alpha),
            Appearance::Light => of([30.0, 36.0, 52.0], 0.88 * alpha),
        };
        let edge = Rgba { a: alpha as f32, ..t.surface_1 };
        for label in &self.labels {
            // The edge round the letters is the letters themselves, a little to every side.
            let line = atlas(label.words.clone(), label.size, edge, pen.window);
            // No space comes after the last letter.
            let foot = spot(label.at.x + label.size * HAIR as f64 / 2.0, label.at.y);
            for at in round(foot, 2.0) {
                pen.words(&line, at, cx);
            }
            pen.words(&atlas(label.words.clone(), label.size, ink, pen.window), foot, cx);
        }
    }

    /// The lines through songs: what was heard, what comes next, the way chosen across the map.
    fn paint_ways(&self, pen: &mut Pen, t: &Tokens) {
        let through = |songs: &[usize]| -> Vec<Spot> {
            songs.iter().map(|at| self.camera.on_screen(self.chart.dots[*at].at)).collect()
        };
        let trail = match t.appearance {
            Appearance::Dark => of([232.0, 236.0, 248.0], 0.35),
            Appearance::Light => of([30.0, 36.0, 52.0], 0.3),
        };
        pen.lines(&seen(&through(&self.trail), pen.view, 4.0), 2.0, true, trail);
        let route = through(&self.route);
        pen.lines(&dashes(&route, 5.0, 6.0, pen.view, 4.0), 2.0, true, Rgba { a: 0.6, ..t.accent });
        for at in route.into_iter().filter(|at| pen.view.has(*at, 4.0)).collect::<Vec<_>>() {
            pen.disc(at, 2.5, t.accent);
        }
        pen.lines(&seen(&through(&self.journey), pen.view, 4.0), 3.0, true, of(WARM, 0.9));
    }

    fn paint_marks(&self, pen: &mut Pen, t: &Tokens) {
        let place = |at: usize| self.camera.on_screen(self.chart.dots[at].at);
        if let Some(at) = self.hovered {
            let (song, middle) = (&self.chart.songs[at], place(at));
            for (near, kinds) in song.neighbours.iter().zip(&song.link_kinds) {
                let Some(&near) = self.chart.by_id.get(near) else { continue };
                pen.lines(&seen(&[middle, place(near)], pen.view, 4.0), 1.5, false, of(of_link(*kinds), 0.85));
            }
            pen.ring(middle, radius(song.weight, self.zoom) + 3.0, 2.0, t.ink);
        }
        // You are here.
        if let Some(at) = self.current {
            let fades = Rgba { a: (1.0 - self.pulse * 0.85) as f32, ..t.accent };
            pen.ring(place(at), 6.0 + self.pulse * 10.0, 2.0, fades);
            pen.disc(place(at), 4.0, t.accent);
        }
        if let Some((middle, radius)) = self.area {
            pen.disc(middle, radius, Rgba { a: 0.12, ..t.accent });
            pen.ring(middle, radius, 1.5, Rgba { a: 0.6, ..t.accent });
        }
        if self.lasso.len() > 1 {
            let mut line: Vec<Spot> = self.lasso.iter().map(|place| self.camera.on_screen(*place)).collect();
            line.push(line[0]);
            pen.lines(&dashes(&line, 4.0, 4.0, pen.view, 4.0), 1.5, false, t.accent);
        }
    }
}
