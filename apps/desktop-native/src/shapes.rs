//! The three shapes of the window (`PlayerTypes`, `geometry.ts`): the application, the mini player
//! and the full screen. Each of the first two has a place and a size of its own, which the profile
//! keeps.

use std::time::Duration;

use gpui_kit::{Context, Entity, Task, Window};
use nemora_core::window_geometry::Rect;

use crate::deck::Deck;
use crate::geometry::{self, Limits, Saved};

/// How long the window is still before its place is kept.
const SETTLED: Duration = Duration::from_millis(150);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shape {
    Normal,
    Mini,
    Full,
}

/// The window's shape now. The shell draws what belongs to it.
pub struct Shapes {
    deck: Entity<Deck>,
    shape: Shape,
    /// The frame the window has, or comes back to from the full screen: the normal or the mini one.
    frame: Shape,
    /// The mini player stays over the other windows.
    is_on_top: bool,
    was_maximized: bool,
    places: Saved,
    moving: Option<Task<()>>,
    keeping: Option<Task<()>>,
}

impl Shapes {
    pub fn new(deck: Entity<Deck>, places: Saved, is_on_top: bool) -> Self {
        Self {
            deck,
            shape: Shape::Normal,
            frame: Shape::Normal,
            is_on_top,
            was_maximized: false,
            places,
            moving: None,
            keeping: None,
        }
    }

    pub fn shape(&self) -> Shape {
        self.shape
    }

    pub fn is_on_top(&self) -> bool {
        self.is_on_top
    }

    /// Draws this shape in the window as it is, for the stand.
    pub fn show(&mut self, shape: Shape, cx: &mut Context<Self>) {
        self.shape = shape;
        cx.notify();
    }

    /// Holds the window to its limits and keeps where it is left.
    pub fn serve(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        #[cfg(windows)]
        if let Some(hwnd) = crate::reveal::hwnd(window) {
            crate::frame::limit(hwnd, Limits::NORMAL);
        }
        cx.observe_window_bounds(window, |shapes, window, cx| {
            if shapes.moving.is_some() {
                return;
            }
            shapes.keeping = Some(cx.spawn_in(window, async move |shapes, cx| {
                cx.background_executor().timer(SETTLED).await;
                let _ = shapes.update_in(cx, |shapes, window, cx| shapes.keep(window, cx));
            }));
        })
        .detach();
    }

    /// Keeps where the window is, for its next time in this shape.
    fn keep(&mut self, window: &Window, cx: &Context<Self>) {
        #[cfg(windows)]
        {
            let Some(hwnd) = crate::reveal::hwnd(window) else { return };
            let dpi = crate::frame::dpi(hwnd);
            let (place, name, limits) = match self.frame {
                Shape::Mini => (&mut self.places.mini, geometry::MINI, Limits::MINI),
                _ => (&mut self.places.main, geometry::MAIN, Limits::NORMAL),
            };
            let border = crate::frame::border(dpi);
            let (least, most) = (limits.min_outer(dpi, border), limits.max_outer(dpi, border));
            let is_whole = |rect: &Rect| {
                (rect.width >= least.0 && rect.height >= least.1)
                    && most.is_none_or(|most| rect.width <= most.0 && rect.height <= most.1)
            };
            let Some(rect) = crate::frame::resting(hwnd).filter(is_whole) else { return };
            if place.replace(rect) != Some(rect)
                && let Some(live) = self.deck.read(cx).live()
            {
                live.keep_place(name, rect);
            }
        }
        #[cfg(not(windows))]
        let _ = (window, cx);
    }

    /// Opens the mini player or the full screen, or leaves the one that is open for the application.
    pub fn toggle(&mut self, shape: Shape, window: &mut Window, cx: &mut Context<Self>) {
        self.change(if self.shape == shape { Shape::Normal } else { shape }, window, cx);
    }

    pub fn change(&mut self, shape: Shape, window: &mut Window, cx: &mut Context<Self>) {
        if shape == self.shape {
            return;
        }
        if self.moving.is_none() {
            self.keep(window, cx);
        }
        self.keeping = None;
        // The full screen player is a view of the window as it is (`UPDATE_PLAYER_TYPE` asks the
        // window for nothing on 'full'): its size and whether it is maximized stay as they were.
        window.blur(cx);
        self.reframe(shape, window, cx);
    }

    /// Draws this shape and gives the window its frame. The mini player is drawn only once the
    /// window is about to be small: its cover is made for the window's size, and for a whole screen
    /// that takes long.
    #[cfg(windows)]
    fn reframe(&mut self, shape: Shape, window: &Window, cx: &mut Context<Self>) {
        use crate::frame;

        let hwnd = crate::reveal::hwnd(window);
        if shape != Shape::Mini || hwnd.is_none() {
            self.show(shape, cx);
        }
        let Some(hwnd) = hwnd else { return };
        let is_on_top = self.is_on_top && shape == Shape::Mini;
        let is_new = shape != Shape::Full && shape != self.frame;
        if shape != Shape::Full {
            self.frame = shape;
        }
        let (mut places, was_maximized) = (self.places, self.was_maximized);
        self.moving = Some(cx.spawn(async move |shapes, cx| {
            let mut is_maximized = was_maximized;
            if is_new {
                let dpi = frame::dpi(hwnd);
                if shape == Shape::Mini {
                    is_maximized = frame::is_maximized(hwnd);
                    if is_maximized {
                        frame::maximize(hwnd, false);
                        places.main = frame::resting(hwnd).or(places.main);
                    }
                }
                let (limits, place) = match shape {
                    Shape::Mini => {
                        let window = frame::resting(hwnd).or(places.main);
                        let border = frame::border(dpi);
                        let place = window
                            .and_then(|window| geometry::mini(places.mini, window, &geometry::monitors(), dpi, border));
                        (Limits::MINI, place)
                    }
                    _ => (Limits::NORMAL, geometry::place(places.main, &geometry::monitors()).map(|(_, rect)| rect)),
                };
                let _ = shapes.update(cx, |shapes, cx| shapes.show(shape, cx));
                frame::limit(hwnd, limits);
                if let Some(place) = place {
                    frame::put(hwnd, place);
                }
                if shape == Shape::Normal && was_maximized {
                    frame::maximize(hwnd, true);
                }
            }
            frame::set_on_top(hwnd, is_on_top);
            let _ = shapes.update(cx, |shapes, cx| {
                if shapes.shape != shape {
                    shapes.show(shape, cx);
                }
                shapes.was_maximized = is_maximized;
                shapes.places.main = places.main;
                shapes.moving = None;
            });
        }));
    }

    #[cfg(not(windows))]
    fn reframe(&mut self, shape: Shape, _: &Window, cx: &mut Context<Self>) {
        self.frame = shape;
        self.show(shape, cx);
    }

    /// Keeps the mini player over the other windows, or no longer.
    pub fn toggle_on_top(&mut self, window: &Window, cx: &mut Context<Self>) {
        self.is_on_top = !self.is_on_top;
        if let Some(live) = self.deck.read(cx).live() {
            live.keep_on_top(self.is_on_top);
        }
        cx.notify();
        if self.shape == Shape::Mini {
            self.reframe(Shape::Mini, window, cx);
        }
    }
}
