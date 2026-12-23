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
use std::time::Instant;

use gpui_kit::{
    App, AppContext, Bounds, Canvas, Corners, EntityId, Pixels, RenderImage, Styled, Window, canvas, point, px,
};
use image::{DynamicImage, ImageReader};

use crate::css::css;
use crate::gradient::render_image;
use crate::motion::{Curve, SHORT, Timing, share};
use crate::online::{Downloads, Online};

mod painting;

pub use painting::{FAN, MosaicSize};
use painting::{Fan, Mosaic, backdrop, filled, glow, laid, middle, reflection, scaled};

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
    /// A picture of any shape, cut from its middle to the shape it is drawn in.
    Wide(PathBuf),
    /// The light of a song's cover behind its card on Home, blurred by this much.
    Reflection(Option<PathBuf>, u32),
    /// What is left of a cover behind the answer of Song Guessr, blurred by this much.
    Glow(Option<PathBuf>, u32),
    /// The covers of the mix.
    Fan(Fan),
}

impl Source {
    fn open(&self) -> Option<DynamicImage> {
        match self {
            // By what is in the file: one from the internet has no extension.
            Source::File(path) | Source::Wide(path) => {
                ImageReader::open(path).ok()?.with_guessed_format().ok()?.decode().ok()
            }
            Source::Stock(stock) => image::load_from_memory(stock.bytes()).ok(),
            _ => None,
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
    /// When it came to a place that had nothing to show meanwhile.
    came: Option<Instant>,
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
    fn put(&mut self, key: Key, image: Option<Arc<RenderImage>>, now: Option<Instant>) -> HashSet<EntityId> {
        let bytes = if image.is_some() { (key.1 * key.2 * 4) as usize } else { 0 };
        // Nobody waited for one that was asked for ahead: it is there when it is seen first.
        let is_missed =
            !matches!(self.images.get(&key), Some(Entry { state: State::Coming(views), .. }) if views.is_empty());
        let came = now.filter(|_| is_missed && self.near(&key).is_none());
        let entry = Entry { state: State::Here(image), bytes, came, used: self.questions };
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

/// What the workers have to make.
#[derive(Default)]
struct Keys {
    /// Seen and not there: the newest first.
    seen: VecDeque<Key>,
    /// Not seen yet, in the order they will be: while nothing that is seen waits.
    ahead: VecDeque<Key>,
}

/// The questions to the workers.
struct Waiting {
    keys: Arc<Mutex<Keys>>,
    /// A word for every question; the workers stop when it is dropped.
    came: async_channel::Sender<()>,
}

impl Waiting {
    /// One that was asked for ahead is seen now, and goes before those that are not.
    fn hurry(&self, key: &Key) {
        let mut keys = self.keys.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(at) = keys.ahead.iter().position(|ahead| ahead == key) {
            keys.ahead.remove(at);
            keys.seen.push_back(key.clone());
        }
    }
}

/// A cover in its place, and when it came there if it was waited for.
pub struct Shown {
    image: Arc<RenderImage>,
    came: Option<Instant>,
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
        Self { downloads: Some(Downloads::new(cx)), ..Self::of_the_disk(cx) }
    }

    /// The same without the internet, and without the threads that wait for it.
    fn of_the_disk(cx: &mut App) -> Self {
        let keys = Arc::new(Mutex::new(Keys::default()));
        let (came, asked) = async_channel::unbounded();
        let (hand, ready) = async_channel::unbounded();
        for _ in 0..WORKERS {
            let (keys, asked, hand) = (keys.clone(), asked.clone(), hand.clone());
            cx.background_spawn(async move {
                while asked.recv().await.is_ok() {
                    let Some(key) = next(&keys) else { continue };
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
                let now = cx.background_executor().now();
                while let Some((key, image)) = next {
                    views.extend(kept.borrow_mut().put(key, image, Some(now)));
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
        Self { kept, waiting, downloads: None }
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
    pub fn picture(self: &Rc<Self>, file: Option<&Path>, or: Stock, corner: Pixels) -> Canvas<Option<Shown>> {
        self.drawn(None, file, or, corner, false)
    }

    /// The [`picture`](Self::picture) without its colours.
    pub fn grey_picture(self: &Rc<Self>, file: Option<&Path>, or: Stock, corner: Pixels) -> Canvas<Option<Shown>> {
        self.drawn(None, file, or, corner, true)
    }

    /// The [`picture`](Self::picture) from the internet; the cover until it comes, or if it does not.
    pub fn online_picture(
        self: &Rc<Self>,
        online: Option<&Online>,
        file: Option<&Path>,
        or: Stock,
        corner: Pixels,
    ) -> Canvas<Option<Shown>> {
        self.drawn(online, file, or, corner, false)
    }

    fn drawn(
        self: &Rc<Self>,
        online: Option<&Online>,
        file: Option<&Path>,
        or: Stock,
        corner: Pixels,
        is_grey: bool,
    ) -> Canvas<Option<Shown>> {
        let (covers, online, file) = (self.clone(), online.cloned(), file.map(Path::to_owned));
        canvas(
            move |bounds, window, _| {
                let (width, height) = (device(bounds.size.width, window), device(bounds.size.height, window));
                let Some(file) = covers.file_of(online.as_ref(), file, window) else {
                    let image = covers.get((Source::Stock(or), width, height))?;
                    return Some(Shown { image, came: None });
                };
                let key = (Source::File(file), width, height);
                let image = covers.ask(key.clone(), or, window)?;
                let came = covers.kept.borrow().images.get(&key).and_then(|entry| entry.came);
                Some(Shown { image, came })
            },
            move |bounds, shown, window, cx| {
                let Some(Shown { image, came }) = shown else { return };
                // `Img.tsx`: a picture that had to be waited for comes softly (`enableImgFadeIns`).
                let come = came.and_then(|came| share(came, Timing::new(SHORT, Curve::Colour), window, cx));
                let paint =
                    |window: &mut Window| window.paint_image(bounds, bounds, Corners::all(corner), image, 0, is_grey);
                if let Err(error) = window.with_element_opacity(come, paint) {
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
        let files = files.to_vec();
        self.made(Stock::Song, move |_, window| {
            Source::Mosaic(Mosaic { files, size, unit: device(css(100.0), window) })
        })
    }

    /// The picture behind the head of a page: the same one the head shows.
    pub fn backdrop(
        self: &Rc<Self>,
        online: Option<&Online>,
        file: Option<&Path>,
        or: Stock,
    ) -> Canvas<Option<Arc<RenderImage>>> {
        let (online, file) = (online.cloned(), file.map(Path::to_owned));
        self.made(or, move |covers, window| {
            let file = covers.file_of(online.as_ref(), file, window);
            Source::Backdrop(file, or, device(css(56.0), window))
        })
    }

    /// A picture from the internet filling its place, cut from its middle to the place's shape as
    /// CSS's `object-fit: cover` cuts it; nothing until it has come.
    pub fn wide(self: &Rc<Self>, online: &Online) -> Canvas<Option<Arc<RenderImage>>> {
        let (covers, online) = (self.clone(), online.clone());
        canvas(
            move |bounds, window, _| {
                let (width, height) = (device(bounds.size.width, window), device(bounds.size.height, window));
                let file = covers.file_of(Some(&online), None, window)?;
                covers.ask((Source::Wide(file), width, height), Stock::Song, window)
            },
            |bounds, image, window, _| paint(image, bounds, window),
        )
        .size_full()
    }

    /// The light of a song's cover behind its card on Home.
    pub fn reflection(self: &Rc<Self>, file: Option<&Path>) -> Canvas<Option<Arc<RenderImage>>> {
        let file = file.map(Path::to_owned);
        self.made(Stock::Song, move |_, window| Source::Reflection(file, device(css(34.0), window)))
    }

    /// The cover as a glow behind the answer of Song Guessr.
    pub fn glow(self: &Rc<Self>, file: Option<&Path>) -> Canvas<Option<Arc<RenderImage>>> {
        let file = file.map(Path::to_owned);
        self.made(Stock::Song, move |_, window| Source::Glow(file, device(css(64.0), window)))
    }

    /// The covers of the mix as a fan, in the middle of a square [`FAN`] times larger than a sleeve.
    ///
    /// The picture of it is a little larger, for it starts at a whole device pixel where the turned
    /// covers do not.
    pub fn fan(self: &Rc<Self>, files: &[Option<PathBuf>]) -> Canvas<(Option<Arc<RenderImage>>, Bounds<Pixels>)> {
        let (covers, files) = (self.clone(), files.to_vec());
        canvas(
            move |bounds, window, _| {
                let scale = window.scale_factor();
                let sleeve = (bounds.size.width + window.last_layout_size_residual().width) * scale / FAN;
                let half = f32::from(sleeve) / 2.0;
                let size = bounds.size + window.last_layout_size_residual();
                // Chromium starts what is turned at a whole pixel too.
                let middle = bounds.origin + window.last_layout_residual() + point(size.width, size.height) / 2.0;
                let middle = middle.map(|at| px(((f32::from(at) * scale - half).round() + half) / scale));
                let side = (f32::from(size.width) * scale).ceil() + 1.0;
                let start = |middle: Pixels| (f32::from(middle) * scale - side / 2.0).floor();
                let start = point(px(start(middle.x) / scale), px(start(middle.y) / scale));
                let eighths = |length: Pixels| (f32::from(length) * 8.0).round() as u32;
                let fan = Fan {
                    files,
                    sleeve: eighths(sleeve),
                    middle: [eighths((middle.x - start.x) * scale), eighths((middle.y - start.y) * scale)],
                    unit: device(css(100.0), window),
                };
                let image = covers.ask((Source::Fan(fan), side as u32, side as u32), Stock::Song, window);
                (image, Bounds::new(start, gpui_kit::size(px(side / scale), px(side / scale))))
            },
            |_, (image, bounds), window, _| paint(image, bounds, window),
        )
        .size_full()
    }

    /// A picture made for its place, which it fills.
    fn made(
        self: &Rc<Self>,
        or: Stock,
        source: impl FnOnce(&Self, &Window) -> Source + 'static,
    ) -> Canvas<Option<Arc<RenderImage>>> {
        let covers = self.clone();
        canvas(
            move |bounds, window, _| {
                let (width, height) = (device(bounds.size.width, window), device(bounds.size.height, window));
                covers.ask((source(&covers, window), width, height), or, window)
            },
            |bounds, image, window, _| paint(image, bounds, window),
        )
        .size_full()
    }

    /// The cover in `file` with sides this long, for a view that draws it itself: none while it is on
    /// its way, and then the view being drawn is drawn again.
    pub fn ask_for(&self, file: &Path, or: Stock, side: Pixels, window: &Window) -> Option<Arc<RenderImage>> {
        let device = device(side, window);
        self.ask((Source::File(file.to_owned()), device, device), or, window)
    }

    /// Has the covers in `files` made at this size in device pixels before they are seen, so whoever
    /// scrolls to them finds them there. The first come first, after every one that is seen already.
    /// Half of what is kept can be asked for so, or they would push one another out: `false` when
    /// there are more.
    pub fn ahead<'a>(&self, files: impl IntoIterator<Item = &'a Path>, (width, height): (u32, u32)) -> bool {
        let Some(waiting) = &self.waiting else { return true };
        let most = BUDGET / 2 / (width * height * 4).max(1) as usize;
        let mut kept = self.kept.borrow_mut();
        let mut files = files.into_iter();
        for file in files.by_ref().take(most) {
            let key = (Source::File(file.to_owned()), width, height);
            kept.questions += 1;
            let used = kept.questions;
            if let Some(entry) = kept.images.get_mut(&key) {
                entry.used = used;
                continue;
            }
            let coming = Entry { state: State::Coming(HashSet::new()), bytes: 0, came: None, used };
            kept.images.insert(key.clone(), coming);
            waiting.keys.lock().unwrap_or_else(PoisonError::into_inner).ahead.push_back(key);
            let _ = waiting.came.try_send(());
        }
        files.next().is_none()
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
                    if views.insert(window.current_view()) {
                        waiting.hurry(&key);
                    }
                    return kept.near(&key);
                }
            }
        }
        let views = HashSet::from([window.current_view()]);
        kept.images.insert(key.clone(), Entry { state: State::Coming(views), bytes: 0, came: None, used });
        let near = kept.near(&key);
        let mut keys = waiting.keys.lock().unwrap_or_else(PoisonError::into_inner);
        keys.seen.push_back(key.clone());
        if keys.seen.len() > WAITING
            && let Some(left) = keys.seen.pop_front()
        {
            kept.images.remove(&left);
        }
        drop(keys);
        let _ = waiting.came.try_send(());
        near
    }

    /// Keeps the picture of `file` made by [`Self::shrunk`], so it is there at once where it is drawn.
    pub fn keep(&self, file: &Path, side: u32, image: Arc<RenderImage>) {
        self.kept.borrow_mut().put((Source::File(file.to_owned()), side, side), Some(image), None);
    }

    /// The cover in `file`, or the application's picture in its place, with sides of this many pixels.
    /// It is not kept, and takes a while: for another thread.
    pub fn shrunk(file: Option<&Path>, or: Stock, side: u32) -> Option<Arc<RenderImage>> {
        let file = file.and_then(|file| shrunk(&(Source::File(file.to_owned()), side, side)));
        file.or_else(|| shrunk(&(Source::Stock(or), side, side)))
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
        kept.put(key, image.clone(), None);
        image
    }
}

/// A side in whole device pixels of the window.
fn paint(image: Option<Arc<RenderImage>>, bounds: Bounds<Pixels>, window: &mut Window) {
    if let Some(image) = image
        && let Err(error) = window.paint_image(bounds, bounds, Corners::default(), image, 0, false)
    {
        log::warn!("a picture made of covers: {error}");
    }
}

fn device(side: Pixels, window: &Window) -> u32 {
    (f32::from(side) * window.scale_factor()).round() as u32
}

fn next(keys: &Mutex<Keys>) -> Option<Key> {
    let mut keys = keys.lock().unwrap_or_else(PoisonError::into_inner);
    keys.seen.pop_back().or_else(|| keys.ahead.pop_front())
}

fn shrunk((source, width, height): &Key) -> Option<Arc<RenderImage>> {
    let picture = match source {
        Source::Mosaic(mosaic) => laid(mosaic, *width, *height),
        Source::Backdrop(file, or, blur) => {
            backdrop(&CoverCache::whole(file.as_deref(), *or)?.into_rgba8(), *width, *height, *blur)
        }
        Source::Reflection(file, blur) => {
            reflection(&CoverCache::whole(file.as_deref(), Stock::Song)?.into_rgba8(), *width, *height, *blur)
        }
        Source::Glow(file, blur) => {
            glow(&CoverCache::whole(file.as_deref(), Stock::Song)?.into_rgba8(), *width, *height, *blur)
        }
        Source::Fan(fan) => fan.painted(*width),
        Source::Wide(_) => scaled(filled(source.open()?, *width, *height), *width, *height),
        _ => scaled(middle(source.open()?), *width, *height),
    };
    Some(render_image(picture))
}

#[cfg(test)]
mod tests {
    use gpui_kit::{Context, IntoElement, ParentElement, Render, TestAppContext, div};

    use super::*;

    /// Covers side by side, 20 px each.
    struct Row(Rc<CoverCache>, Vec<PathBuf>);

    impl Render for Row {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let cover = |file: &PathBuf| self.0.picture(Some(file), Stock::Song, px(0.0));
            div().flex().children(self.1.iter().map(|file| div().size(px(20.0)).child(cover(file))))
        }
    }

    #[gpui_kit::test]
    fn a_cover_asked_for_ahead_is_there_when_it_is_seen(cx: &mut TestAppContext) {
        let folder = std::env::temp_dir().join(format!("nemora-covers-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let [ahead, late] = ["ahead.png", "late.png"].map(|name| {
            let file = folder.join(name);
            image::RgbImage::from_pixel(8, 8, image::Rgb([200, 30, 30])).save(&file).unwrap();
            file
        });
        let covers = Rc::new(cx.update(CoverCache::of_the_disk));
        // The windows of the tests have two device pixels for each logical one.
        let (side, all) = (40, covers.clone());
        // Whether it is there, and whether it comes softly, having been waited for.
        let state = move |file: &PathBuf| {
            let kept = all.kept.borrow();
            let entry = kept.images.get(&(Source::File(file.clone()), side, side))?;
            Some((matches!(entry.state, State::Here(Some(_))), entry.came.is_some()))
        };
        assert!(covers.ahead([ahead.as_path()], (side, side)));
        cx.run_until_parked();
        assert_eq!((state(&ahead), state(&late)), (Some((true, false)), None));

        let files = vec![ahead.clone(), late.clone()];
        let (_, cx) = cx.add_window_view(|_, _| Row(covers, files));
        cx.run_until_parked();
        assert_eq!((state(&ahead), state(&late)), (Some((true, false)), Some((true, true))));
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[gpui_kit::test]
    fn only_as_many_are_made_ahead_as_there_is_room_for(cx: &mut TestAppContext) {
        let covers = cx.update(CoverCache::of_the_disk);
        // Two of this size take half of what is kept.
        let side = ((BUDGET / 4 / 4) as f32).sqrt() as u32;
        let files = ["1", "2", "3"].map(Path::new);
        assert!(covers.ahead(files[..2].iter().copied(), (side, side)));
        assert!(!covers.ahead(files, (side, side)));
        assert_eq!(covers.kept.borrow().images.len(), 2);
    }

    #[test]
    fn what_is_seen_is_made_before_what_is_ahead() {
        let key = |side: u32| (Source::Stock(Stock::Song), side, side);
        let keys = Keys { seen: [1, 2].map(key).into(), ahead: [3, 4, 5].map(key).into() };
        let waiting = Waiting { keys: Arc::new(Mutex::new(keys)), came: async_channel::unbounded().0 };
        // Someone has scrolled to it.
        waiting.hurry(&key(4));
        let order: Vec<u32> = std::iter::from_fn(|| next(&waiting.keys)).map(|(_, side, _)| side).collect();
        assert_eq!(order, [4, 2, 1, 3, 5]);
    }

    #[test]
    fn the_applications_pictures_decode() {
        for stock in [Stock::Logo, Stock::Song] {
            assert!(Source::Stock(stock).open().is_some(), "{stock:?}");
        }
    }
}
