//! Songs on their way under the mouse: to another place of their list, to a playlist of the sidebar,
//! or as files out of the window, into the Explorer or a sampler (`dragout.rs`).

use std::num::NonZeroIsize;
use std::path::PathBuf;

use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use nemora_shell::{dragout, view};
use raw_window_handle::{HandleError, HasWindowHandle, RawWindowHandle, Win32WindowHandle, WindowHandle};

use crate::css::{css, tw};
use crate::fonts;
use crate::layers::shadow_float;
use crate::primitives::link::cut;
use crate::primitives::{icon, text};
use crate::reveal::hwnd;
use crate::theme::Tokens;

/// The songs of a list that are being dragged.
pub struct Dragged {
    pub list: EntityId,
    /// The row held.
    pub at: usize,
    /// Every chosen song when the row held is among them.
    pub songs: Vec<String>,
    /// What leaves the window; nothing where the rows are only put in order.
    pub files: Vec<PathBuf>,
    pub cover: Option<PathBuf>,
}

/// A pinned playlist on its way to another place among the pinned ones.
pub struct HeldPin(pub SharedString);

/// What follows the mouse: the song's name, or how many songs there are.
pub struct Chip {
    pub icon: &'static str,
    pub words: SharedString,
    /// Where on the row the mouse holds it.
    pub held: Point<Pixels>,
}

impl Render for Chip {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = cx.global::<Tokens>();
        // Beside the mouse, wherever the row was taken.
        div().pl(self.held.x + tw(3.0)).pt(self.held.y + tw(2.0)).child(
            div()
                .map(|this| fonts::sans(this, cx))
                .flex()
                .items_center()
                .gap(tw(2.0))
                .max_w(css(260.0))
                .h(tw(8.0))
                .px(tw(3.0))
                .rounded(css(8.0))
                .bg(t.surface_2)
                .shadow(vec![shadow_float(t)])
                .child(icon(self.icon, 16.0, false, t.ink_dim))
                .child(cut(text(self.words.clone(), 12.5, 18.0, 500.0, t.ink))),
        )
    }
}

/// The songs leave the window: from here on Windows drags their files.
pub fn follow(event: &DragMoveEvent<Dragged>, window: &mut Window, cx: &mut App) {
    if Bounds::new(Point::default(), window.viewport_size()).contains(&event.event.position) {
        return;
    }
    let dragged = event.drag(cx);
    if dragged.files.is_empty() {
        return;
    }
    let (files, cover) = (dragged.files.clone(), dragged.cover.clone());
    hand_over(files, cover, window, cx);
}

/// Gives the drag of `files` to Windows, while the button is still held.
pub fn hand_over(files: Vec<PathBuf>, cover: Option<PathBuf>, window: &mut Window, cx: &mut App) {
    cx.stop_active_drag(window);
    let Some(main) = hwnd(window).and_then(|hwnd| NonZeroIsize::new(hwnd.0 as isize)).map(Main) else { return };
    let files = files.iter().map(|file| file.to_string_lossy().into_owned()).collect();
    let cover = cover.map(|cover| view::asset_url(&cover));
    // The cover is read and scaled off the window's thread.
    let start = cx.background_spawn(async move { dragout::prepare_file_drag(|| Some(main), files, cover) });
    // The drag has a message loop of its own, so it must not begin inside of an update.
    cx.spawn(async move |_| match start.await {
        Ok(start) => start(),
        Err(error) => log::warn!("drag a song's file out: {error}"),
    })
    .detach();
}

/// The window the drag begins in.
struct Main(NonZeroIsize);

impl HasWindowHandle for Main {
    fn window_handle(&self) -> Result<WindowHandle<'_>, HandleError> {
        // SAFETY: the window is the application's main one and outlives a drag that begins in it.
        Ok(unsafe { WindowHandle::borrow_raw(RawWindowHandle::Win32(Win32WindowHandle::new(self.0))) })
    }
}
