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
use std::sync::{Arc, Condvar, Mutex, PoisonError};

use gpui_kit::{App, EntityId, Pixels, RenderImage, Window};
use image::DynamicImage;
use image::imageops::FilterType;

use crate::gradient::render_image;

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
}

impl Source {
    fn open(&self) -> Option<DynamicImage> {
        match self {
            Source::File(path) => image::open(path).ok(),
            Source::Stock(stock) => image::load_from_memory(stock.bytes()).ok(),
        }
    }
}

/// A picture and the side, in device pixels, it is shrunk to.
type Key = (Source, u32);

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
        let bytes = if image.is_some() { (key.1 * key.1 * 4) as usize } else { 0 };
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
#[derive(Default)]
struct Waiting {
    keys: Mutex<(VecDeque<Key>, bool)>,
    came: Condvar,
}

/// Shrunk pictures by their source and size in device pixels.
#[derive(Default)]
pub struct CoverCache {
    kept: Rc<RefCell<Kept>>,
    /// None where a picture is waited for: on the stand, and where there are no lists to scroll.
    waiting: Option<Arc<Waiting>>,
}

impl Drop for CoverCache {
    fn drop(&mut self) {
        if let Some(waiting) = &self.waiting {
            waiting.keys.lock().unwrap_or_else(PoisonError::into_inner).1 = true;
            waiting.came.notify_all();
        }
    }
}

impl CoverCache {
    /// Pictures of the lists come from other threads; whoever asked is drawn again with them.
    pub fn working(cx: &mut App) -> Self {
        let waiting = Arc::new(Waiting::default());
        let (hand, ready) = async_channel::unbounded();
        for _ in 0..WORKERS {
            let (waiting, hand) = (waiting.clone(), hand.clone());
            std::thread::spawn(move || {
                loop {
                    let mut keys = waiting.keys.lock().unwrap_or_else(PoisonError::into_inner);
                    let key = loop {
                        if keys.1 {
                            return;
                        }
                        if let Some(key) = keys.0.pop_back() {
                            break key;
                        }
                        keys = waiting.came.wait(keys).unwrap_or_else(PoisonError::into_inner);
                    };
                    drop(keys);
                    let image = shrunk(&key);
                    if hand.try_send((key, image)).is_err() {
                        return;
                    }
                }
            });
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
        Self { kept, waiting: Some(waiting) }
    }

    /// The cover in `file`, or the application's picture in its place, shrunk to the whole device
    /// pixels its `side` takes in this window.
    pub fn cover(&self, file: Option<&Path>, or: Stock, side: Pixels, window: &Window) -> Option<Arc<RenderImage>> {
        file.and_then(|file| self.get(Source::File(file.to_owned()), side, window))
            .or_else(|| self.stock(or, side, window))
    }

    /// [`cover`](Self::cover) for the rows of a list: nothing while it is on its way, and then the
    /// view being drawn is drawn again.
    pub fn soon(&self, file: Option<&Path>, or: Stock, side: Pixels, window: &Window) -> Option<Arc<RenderImage>> {
        let (Some(waiting), Some(file)) = (&self.waiting, file) else { return self.cover(file, or, side, window) };
        let key: Key = (Source::File(file.to_owned()), device(side, window));
        let mut kept = self.kept.borrow_mut();
        kept.questions += 1;
        let used = kept.questions;
        if let Some(entry) = kept.images.get_mut(&key) {
            entry.used = used;
            match &mut entry.state {
                State::Here(Some(image)) => return Some(image.clone()),
                State::Here(None) => {
                    drop(kept);
                    return self.stock(or, side, window);
                }
                State::Coming(views) => {
                    views.insert(window.current_view());
                    return None;
                }
            }
        }
        let views = HashSet::from([window.current_view()]);
        kept.images.insert(key.clone(), Entry { state: State::Coming(views), bytes: 0, used });
        let mut keys = waiting.keys.lock().unwrap_or_else(PoisonError::into_inner);
        keys.0.push_back(key);
        if keys.0.len() > WAITING
            && let Some(left) = keys.0.pop_front()
        {
            kept.images.remove(&left);
        }
        waiting.came.notify_one();
        None
    }

    /// The cover in `file` as it is, or the application's picture in its place.
    pub fn whole(file: Option<&Path>, or: Stock) -> Option<DynamicImage> {
        file.and_then(|file| Source::File(file.to_owned()).open()).or_else(|| Source::Stock(or).open())
    }

    pub fn stock(&self, stock: Stock, side: Pixels, window: &Window) -> Option<Arc<RenderImage>> {
        self.get(Source::Stock(stock), side, window)
    }

    fn get(&self, source: Source, side: Pixels, window: &Window) -> Option<Arc<RenderImage>> {
        let key: Key = (source, device(side, window));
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

fn shrunk((source, size): &Key) -> Option<Arc<RenderImage>> {
    let picture = source.open()?.resize_exact(*size, *size, FilterType::Triangle).to_rgba8();
    Some(render_image(picture))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_applications_pictures_decode() {
        for stock in [Stock::Logo, Stock::Song] {
            assert!(Source::Stock(stock).open().is_some(), "{stock:?}");
        }
    }
}
