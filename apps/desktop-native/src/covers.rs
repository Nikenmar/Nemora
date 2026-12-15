//! Covers drawn the way Chromium draws them.
//!
//! Chromium paints an `<img>` into its box snapped to whole device pixels and shrinks the
//! picture with a smoothing filter. GPUI samples the full thumbnail with one bilinear tap per
//! pixel, which at 128 px into 36 px keeps detail Chromium smooths away. So a cover is shrunk
//! here, once, to the size it is drawn at in device pixels, and GPUI draws it one to one.
//! Measured on the Songs rows of the reference: a triangle filter misses 2749 of 13 429 pixels by
//! more than 8, against 2873 for a box average and 486 of 729 on one cover for GPUI's sampling.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::{Arc, Mutex, PoisonError};

use gpui_kit::{App, AppContext, Canvas, Corners, EntityId, Pixels, RenderImage, Styled, Window, canvas};
use image::{DynamicImage, GenericImageView, ImageReader, Rgba, RgbaImage};

use crate::css::css;
use crate::filter::{Filter, apply_to_cover};
use crate::gradient::render_image;
use crate::online::{Downloads, Online};

/// The application's own pictures (`assets/images/webp/` of the view).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Stock {
    Logo,
    /// A song without a cover.
    Song,
    /// A playlist without a picture, and the three the application makes by itself.
    Playlist,
    Favorites,
    History,
    Rediscover,
    Artist,
    Album,
    Genre,
    Folder,
}

impl Stock {
    fn bytes(self) -> &'static [u8] {
        macro_rules! stock {
            ($name:literal) => {
                include_bytes!(concat!("../../desktop/src/renderer/src/assets/images/webp/", $name))
            };
        }
        match self {
            Stock::Logo => stock!("logo_light_mode.webp"),
            Stock::Song => stock!("song_cover_default.webp"),
            Stock::Playlist => stock!("playlist_cover_default.webp"),
            Stock::Favorites => stock!("favorites-playlist-icon.webp"),
            Stock::History => stock!("history-playlist-icon.webp"),
            Stock::Rediscover => stock!("rediscover-playlist-icon.webp"),
            Stock::Artist => stock!("artist_cover_default.webp"),
            Stock::Album => stock!("album_cover_default.webp"),
            Stock::Genre => stock!("genre-cover-default.webp"),
            Stock::Folder => stock!("empty-folder.webp"),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
enum Source {
    File(PathBuf),
    Stock(Stock),
    Mosaic(Mosaic),
    /// A picture blurred behind a page's head: from the file or the application's own, by this much.
    Backdrop(Option<PathBuf>, Stock, u32),
}

/// Covers laid side by side, turned and cut by their box (`MultipleArtworksCover.tsx`).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct Mosaic {
    files: Vec<Option<PathBuf>>,
    size: MosaicSize,
    /// A hundred CSS pixels in device ones.
    unit: u32,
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

impl Source {
    fn open(&self) -> Option<DynamicImage> {
        match self {
            // By what is in the file: one from the internet has no extension.
            Source::File(path) => ImageReader::open(path).ok()?.with_guessed_format().ok()?.decode().ok(),
            Source::Stock(stock) => image::load_from_memory(stock.bytes()).ok(),
            Source::Mosaic(_) | Source::Backdrop(..) => None,
        }
    }
}

/// A picture and the width and height, in device pixels, it is drawn at.
type Key = (Source, u32, u32);

/// How many bytes of pictures are kept; past it those not shown for the longest go.
const BUDGET: usize = 96 << 20;
/// Pictures asked for and not begun yet; past it the oldest questions are dropped, as of rows that a
/// quick scroll has left behind. They are asked again when their rows are seen again.
const WAITING: usize = 160;
const WORKERS: usize = 3;

enum State {
    /// Being shrunk on another thread, and the views that want it.
    Coming(HashSet<EntityId>),
    /// One that fails to decode is kept as `None`.
    Here(Option<Arc<RenderImage>>),
}

struct Entry {
    state: State,
    bytes: usize,
    /// When it was asked for last, in questions.
    used: u64,
}

#[derive(Default)]
struct Kept {
    images: HashMap<Key, Entry>,
    bytes: usize,
    questions: u64,
}

impl Kept {
    fn put(&mut self, key: Key, image: Option<Arc<RenderImage>>) -> HashSet<EntityId> {
        let bytes = if image.is_some() { (key.1 * key.2 * 4) as usize } else { 0 };
        let entry = Entry { state: State::Here(image), bytes, used: self.questions };
        self.bytes += bytes;
        match self.images.insert(key, entry) {
            Some(Entry { state: State::Coming(views), .. }) => views,
            Some(old) => {
                self.bytes -= old.bytes;
                HashSet::new()
            }
            None => HashSet::new(),
        }
    }

    /// The same picture a pixel larger or smaller, for the moment until this one comes: a list that
    /// scrolls by parts of a pixel needs both by turns.
    fn near(&self, (source, width, height): &Key) -> Option<Arc<RenderImage>> {
        let around = |side: u32| [side, side + 1, side.saturating_sub(1)];
        around(*width).into_iter().flat_map(|width| around(*height).map(|height| (width, height))).find_map(
            |(width, height)| match &self.images.get(&(source.clone(), width, height))?.state {
                State::Here(image) => image.clone(),
                State::Coming(_) => None,
            },
        )
    }

    /// Takes out the pictures not asked for the longest until a fifth of the budget is free.
    fn spare(&mut self) -> Vec<Arc<RenderImage>> {
        if self.bytes <= BUDGET {
            return Vec::new();
        }
        let mut ages: Vec<(u64, Key)> = self
            .images
            .iter()
            .filter(|(_, entry)| entry.bytes > 0)
            .map(|(key, entry)| (entry.used, key.clone()))
            .collect();
        ages.sort_unstable_by_key(|(used, _)| *used);
        let mut gone = Vec::new();
        for (_, key) in ages {
            if self.bytes <= BUDGET / 5 * 4 {
                break;
            }
            if let Some(Entry { state: State::Here(Some(image)), bytes, .. }) = self.images.remove(&key) {
                self.bytes -= bytes;
                gone.push(image);
            }
        }
        gone
    }
}

/// The questions to the workers, the newest first.
struct Waiting {
    keys: Arc<Mutex<VecDeque<Key>>>,
    /// A word for every question; the workers stop when it is dropped.
    came: async_channel::Sender<()>,
}

/// Shrunk pictures by their source and size in device pixels.
#[derive(Default)]
pub struct CoverCache {
    kept: Rc<RefCell<Kept>>,
    /// None where a picture is waited for: on the stand, and where there are no lists to scroll.
    waiting: Option<Waiting>,
    /// None where nothing is downloaded: what has been before is shown.
    downloads: Option<Downloads>,
}

impl CoverCache {
    /// Pictures of the lists come from other threads, those of the internet from there when they are
    /// not on the disk yet; whoever asked is drawn again with them.
    pub fn working(cx: &mut App) -> Self {
        let keys = Arc::new(Mutex::new(VecDeque::new()));
        let (came, asked) = async_channel::unbounded();
        let (hand, ready) = async_channel::unbounded();
        for _ in 0..WORKERS {
            let (keys, asked, hand) = (keys.clone(), asked.clone(), hand.clone());
            cx.background_spawn(async move {
                while asked.recv().await.is_ok() {
                    let Some(key) = newest(&keys) else { continue };
                    let image = shrunk(&key);
                    if hand.try_send((key, image)).is_err() {
                        return;
                    }
                }
            })
            .detach();
        }
        let kept = Rc::new(RefCell::new(Kept::default()));
        let into = Rc::downgrade(&kept);
        cx.spawn(async move |cx| {
            while let Ok(first) = ready.recv().await {
                let Some(kept) = into.upgrade() else { return };
                let (mut views, mut next) = (HashSet::new(), Some(first));
                while let Some((key, image)) = next {
                    views.extend(kept.borrow_mut().put(key, image));
                    next = ready.try_recv().ok();
                }
                let gone = kept.borrow_mut().spare();
                cx.update(|cx| {
                    for image in gone {
                        cx.drop_image(image, None);
                    }
                    for view in views {
                        cx.notify(view);
                    }
                });
            }
        })
        .detach();
        let waiting = Some(Waiting { keys, came });
        Self { kept, waiting, downloads: Some(Downloads::new(cx)) }
    }

    /// The cover in `file`, or the application's picture in its place, shrunk to the whole device
    /// pixels its `side` takes in this window.
    pub fn cover(&self, file: Option<&Path>, or: Stock, side: Pixels, window: &Window) -> Option<Arc<RenderImage>> {
        let device = device(side, window);
        file.and_then(|file| self.get((Source::File(file.to_owned()), device, device)))
            .or_else(|| self.stock(or, side, window))
    }

    /// The [`cover`](Self::cover) of a row or a card, with rounded corners, filling its place: nothing
    /// while it is on its way, and then the view being drawn is drawn again. A box of one size takes
    /// a pixel more or less depending on where it stands, and the picture is made for exactly those.
    pub fn picture(
        self: &Rc<Self>,
        file: Option<&Path>,
        or: Stock,
        corner: Pixels,
    ) -> Canvas<Option<Arc<RenderImage>>> {
        self.online_picture(None, file, or, corner)
    }

    /// The [`picture`](Self::picture) from the internet; the cover until it comes, or if it does not.
    pub fn online_picture(
        self: &Rc<Self>,
        online: Option<&Online>,
        file: Option<&Path>,
        or: Stock,
        corner: Pixels,
    ) -> Canvas<Option<Arc<RenderImage>>> {
        let (covers, online, file) = (self.clone(), online.cloned(), file.map(Path::to_owned));
        canvas(
            move |bounds, window, _| {
                let (width, height) = (device(bounds.size.width, window), device(bounds.size.height, window));
                match covers.file_of(online.as_ref(), file, window) {
                    Some(file) => covers.ask((Source::File(file), width, height), or, window),
                    None => covers.get((Source::Stock(or), width, height)),
                }
            },
            move |bounds, image, window, _| {
                if let Some(image) = image
                    && let Err(error) = window.paint_image(bounds, bounds, Corners::all(corner), image, 0, false)
                {
                    log::warn!("a cover: {error}");
                }
            },
        )
        .size_full()
    }

    /// The file of a picture from the internet, or `file` until it comes.
    fn file_of(&self, online: Option<&Online>, file: Option<PathBuf>, window: &Window) -> Option<PathBuf> {
        let online = online.and_then(|online| match &self.downloads {
            Some(downloads) => downloads.file(online, window.current_view()),
            None => online.file(),
        });
        online.map(Path::to_owned).or(file)
    }

    /// The covers of songs as one picture filling its place.
    pub fn mosaic(self: &Rc<Self>, files: &[Option<PathBuf>], size: MosaicSize) -> Canvas<Option<Arc<RenderImage>>> {
        let (covers, files) = (self.clone(), files.to_vec());
        canvas(
            move |bounds, window, _| {
                let unit = device(css(100.0), window);
                let source = Source::Mosaic(Mosaic { files, size, unit });
                let (width, height) = (device(bounds.size.width, window), device(bounds.size.height, window));
                covers.ask((source, width, height), Stock::Song, window)
            },
            move |bounds, image, window, _| {
                if let Some(image) = image
                    && let Err(error) = window.paint_image(bounds, bounds, Corners::default(), image, 0, false)
                {
                    log::warn!("a mosaic: {error}");
                }
            },
        )
        .size_full()
    }

    /// The picture behind the head of a page: the same one the head shows.
    pub fn backdrop(
        self: &Rc<Self>,
        online: Option<&Online>,
        file: Option<&Path>,
        or: Stock,
    ) -> Canvas<Option<Arc<RenderImage>>> {
        let (covers, online, file) = (self.clone(), online.cloned(), file.map(Path::to_owned));
        canvas(
            move |bounds, window, _| {
                let file = covers.file_of(online.as_ref(), file, window);
                let source = Source::Backdrop(file, or, device(css(56.0), window));
                let (width, height) = (device(bounds.size.width, window), device(bounds.size.height, window));
                covers.ask((source, width, height), or, window)
            },
            move |bounds, image, window, _| {
                if let Some(image) = image
                    && let Err(error) = window.paint_image(bounds, bounds, Corners::default(), image, 0, false)
                {
                    log::warn!("a backdrop: {error}");
                }
            },
        )
        .size_full()
    }

    fn ask(&self, key: Key, or: Stock, window: &Window) -> Option<Arc<RenderImage>> {
        let (width, height) = (key.1, key.2);
        let stock = || self.get((Source::Stock(or), width, height));
        let Some(waiting) = &self.waiting else { return self.get(key).or_else(stock) };
        let mut kept = self.kept.borrow_mut();
        kept.questions += 1;
        let used = kept.questions;
        if let Some(entry) = kept.images.get_mut(&key) {
            entry.used = used;
            match &mut entry.state {
                State::Here(Some(image)) => return Some(image.clone()),
                State::Here(None) => {
                    drop(kept);
                    return stock();
                }
                State::Coming(views) => {
                    views.insert(window.current_view());
                    return kept.near(&key);
                }
            }
        }
        let views = HashSet::from([window.current_view()]);
        kept.images.insert(key.clone(), Entry { state: State::Coming(views), bytes: 0, used });
        let near = kept.near(&key);
        let mut keys = waiting.keys.lock().unwrap_or_else(PoisonError::into_inner);
        keys.push_back(key.clone());
        if keys.len() > WAITING
            && let Some(left) = keys.pop_front()
        {
            kept.images.remove(&left);
        }
        drop(keys);
        let _ = waiting.came.try_send(());
        near
    }

    /// The cover in `file` as it is, or the application's picture in its place.
    pub fn whole(file: Option<&Path>, or: Stock) -> Option<DynamicImage> {
        file.and_then(|file| Source::File(file.to_owned()).open()).or_else(|| Source::Stock(or).open())
    }

    pub fn stock(&self, stock: Stock, side: Pixels, window: &Window) -> Option<Arc<RenderImage>> {
        let side = device(side, window);
        self.get((Source::Stock(stock), side, side))
    }

    fn get(&self, key: Key) -> Option<Arc<RenderImage>> {
        let mut kept = self.kept.borrow_mut();
        kept.questions += 1;
        let used = kept.questions;
        if let Some(entry) = kept.images.get_mut(&key)
            && let State::Here(image) = &entry.state
        {
            entry.used = used;
            return image.clone();
        }
        let image = shrunk(&key);
        kept.put(key, image.clone());
        image
    }
}

/// A side in whole device pixels of the window.
fn device(side: Pixels, window: &Window) -> u32 {
    (f32::from(side) * window.scale_factor()).round() as u32
}

fn newest(keys: &Mutex<VecDeque<Key>>) -> Option<Key> {
    keys.lock().unwrap_or_else(PoisonError::into_inner).pop_back()
}

fn shrunk((source, width, height): &Key) -> Option<Arc<RenderImage>> {
    let picture = match source {
        Source::Mosaic(mosaic) => laid(mosaic, *width, *height),
        Source::Backdrop(file, or, blur) => {
            backdrop(&CoverCache::whole(file.as_deref(), *or)?.into_rgba8(), *width, *height, *blur)
        }
        _ => scaled(middle(source.open()?), *width, *height),
    };
    Some(render_image(picture))
}

/// The picture filling a wide box as the head of a page has it behind: blurred, its colours stronger,
/// and then a quarter larger (`scale-125 blur-[56px] saturate-[1.2]`), so past its faded edges there
/// is nothing at the corners only. One pixel stands for several of the box's.
fn backdrop(picture: &RgbaImage, width: u32, height: u32, blur: u32) -> RgbaImage {
    let filter = Filter { blur: blur as f32, saturate: 1.2, ..Filter::default() };
    let blurred = apply_to_cover(picture, width, height, filter);
    let (scale, pad) = (blurred.scale as f32, blurred.pad as f32);
    let place = |at: u32, side: u32| {
        let middle = side as f32 / 2.0;
        (((at as f32 + 0.5) * BACKDROP_STEP as f32 - middle) / 1.25 + middle + pad) / scale - 0.5
    };
    RgbaImage::from_fn(width.div_ceil(BACKDROP_STEP), height.div_ceil(BACKDROP_STEP), |x, y| {
        between(&blurred.image, place(x, width), place(y, height))
    })
}

const BACKDROP_STEP: u32 = 4;

/// How much larger than its box a mosaic is (`scale-150`).
const LARGER: f32 = 1.5;

fn laid(mosaic: &Mosaic, width: u32, height: u32) -> RgbaImage {
    let Mosaic { files, size, unit } = mosaic;
    // The covers lie straight at the size they are drawn at, then the whole is turned.
    let css = |length: f32| length * *unit as f32 / 100.0 * LARGER;
    let (gap, columns) = (css(4.0), size.columns());
    let wide = width as f32 * LARGER;
    let side = (wide - gap * (columns + 1) as f32) / columns as f32;
    let places = size.places();
    let rows = places.iter().map(|(_, row, span)| row + span).max().unwrap_or(0);
    let tall = side * rows as f32 + gap * (rows + 1) as f32;
    let mut sheet = RgbaImage::new(wide.ceil() as u32 + 1, tall.ceil() as u32 + 1);
    for ((column, row, span), file) in places.iter().zip(files.iter().cycle()) {
        let whole = side * *span as f32 + gap * (span - 1) as f32;
        let picture = file.as_ref().and_then(|file| Source::File(file.clone()).open());
        let Some(picture) = picture.or_else(|| Source::Stock(Stock::Song).open()) else { continue };
        let edge = whole.round().max(1.0) as u32;
        let cover = scaled(middle(picture), edge, edge);
        let corner = css(if *span > 1 { size.corners().1 } else { size.corners().0 });
        let at = |place: u32| (gap + (side + gap) * place as f32).round() as u32;
        for (x, y, pixel) in cover.enumerate_pixels() {
            let (x_there, y_there) = (at(*column) + x, at(*row) + y);
            if x_there < sheet.width() && y_there < sheet.height() {
                let mut pixel = *pixel;
                pixel[3] = (f32::from(pixel[3]) * within(x, y, edge, corner)).round() as u8;
                sheet.put_pixel(x_there, y_there, pixel);
            }
        }
    }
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

/// The square in the middle of a picture (`object-cover`).
fn middle(picture: DynamicImage) -> RgbaImage {
    let (width, height) = picture.dimensions();
    let side = width.min(height);
    if width == height {
        return picture.into_rgba8();
    }
    picture.crop_imm((width - side) / 2, (height - side) / 2, side, side).into_rgba8()
}

/// How far Skia moves from a halved picture towards the sharper one before it.
const SHARPER: f32 = 0.5;

/// A square picture at another size, as Chromium draws it (Skia's trilinear sampling): from the two
/// halved copies of the picture nearest to the size, each read between its pixels, mixed by how near
/// they are. Measured on covers of 512 px drawn at 84, 129 and 175: no pixel further than 8 from the
/// reference's, where an even shrinking left up to a fifth of them.
fn scaled(picture: RgbaImage, width: u32, height: u32) -> RgbaImage {
    if picture.dimensions() == (width, height) {
        return picture;
    }
    let halvings = ((picture.width() as f32 / width.max(1) as f32).log2() - SHARPER).max(0.0);
    let (whole, part) = (halvings as u32, halvings.fract());
    let mut sharp = picture;
    for _ in 0..whole {
        sharp = halved(&sharp);
    }
    let soft = if part > 0.0 && sharp.width() > 1 { halved(&sharp) } else { sharp.clone() };
    let (sharp, soft) = (Between::new(&sharp, width, height), Between::new(&soft, width, height));
    RgbaImage::from_fn(width, height, |x, y| {
        let (near, far) = (sharp.at(x, y), soft.at(x, y));
        Rgba(std::array::from_fn(|channel| (near[channel] + (far[channel] - near[channel]) * part).round() as u8))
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

        // Left half black, right half white: the halves stay where they were.
        let split = RgbaImage::from_fn(128, 128, |x, _| Rgba(if x < 64 { [0, 0, 0, 255] } else { [255; 4] }));
        let made = scaled(split, 38, 38);
        assert_eq!((made.get_pixel(17, 5).0[0], made.get_pixel(20, 5).0[0]), (0, 255));
    }

    #[test]
    fn the_applications_pictures_decode() {
        for stock in [Stock::Logo, Stock::Song] {
            assert!(Source::Stock(stock).open().is_some(), "{stock:?}");
        }
    }
}
