//! What a control anywhere in the window acts on: the player, the pages, the window's shape, the
//! notices and the sound panel. The shell makes them; whoever opens a menu or a dialog hands them on.

use std::rc::Rc;

use async_channel::Receiver;
use gpui_kit::{App, Entity};
use nemora_app::notices::Notice;
use nemora_shell::native::Native;

use crate::cloud::CloudSync;
use crate::covers::CoverCache;
use crate::deck::Deck;
use crate::layers::NoticeBoard;
use crate::look::Look;
use crate::lyrics::Lyrics;
use crate::navigation::{Navigation, Page};
use crate::network::Network;
use crate::picks::Picks;
use crate::pins::Pins;
use crate::player::Live;
use crate::selection::Selection;
use crate::shapes::Shapes;
use crate::shelf::Shelf;
use crate::shell::{Faces, SoundPanel, UpNext};
use crate::theme::Appearance;
use crate::visuals::Visuals;

#[derive(Clone)]
pub struct Parts {
    pub deck: Entity<Deck>,
    pub navigation: Entity<Navigation>,
    pub shapes: Entity<Shapes>,
    pub notices: Entity<NoticeBoard>,
    pub sound_panel: Entity<SoundPanel>,
    pub up_next: Entity<UpNext>,
    pub faces: Entity<Faces>,
    pub lyrics: Entity<Lyrics>,
    pub visuals: Entity<Visuals>,
    pub pins: Entity<Pins>,
    pub shelf: Entity<Shelf>,
    pub selection: Entity<Selection>,
    pub picks: Entity<Picks>,
    pub network: Entity<Network>,
    pub cloud: Entity<CloudSync>,
    pub covers: Rc<CoverCache>,
    pub look: Entity<Look>,
}

impl Parts {
    pub fn open(&self, page: Page, cx: &mut App) {
        self.navigation.update(cx, |navigation, cx| navigation.open(page, cx));
    }

    pub fn tell(&self, notice: Notice, cx: &mut App) {
        self.notices.update(cx, |board, cx| board.show(notice, cx));
    }

    /// The player; none in a window that only shows a profile.
    pub fn live<'a>(&self, cx: &'a App) -> Option<&'a Live> {
        self.deck.read(cx).live()
    }

    /// Shows the theme the user chose and keeps it; one that `follows_windows` is as Windows is now.
    pub fn choose_theme(&self, appearance: Appearance, follows_windows: bool, cx: &mut App) {
        self.look.update(cx, |look, cx| look.set_appearance(appearance, follows_windows, cx));
        if let Some(live) = self.live(cx) {
            live.choose_theme(appearance == Appearance::Dark, follows_windows);
        }
    }

    /// The order of a list, by the view's names, or `or` until the user chooses one.
    pub fn sort(&self, list: &str, or: &str, cx: &App) -> String {
        self.shelf.read(cx).sort(list).unwrap_or(or).to_owned()
    }

    pub fn set_sort(&self, list: &'static str, order: &str, cx: &mut App) {
        self.shelf.update(cx, |shelf, _| shelf.set_sort(list, order));
        if let Some(live) = self.live(cx) {
            live.keep_sort(list, order.to_owned());
        }
    }

    /// Runs a command of the core off the window's thread, then `then` with what came of it. Nothing
    /// happens over a profile that is only read.
    pub fn work<T: Send + 'static>(
        &self,
        what: &'static str,
        cx: &App,
        work: impl FnOnce(&Native) -> Result<T, String> + Send + 'static,
        then: impl FnOnce(Result<T, String>, &Self, &mut App) + 'static,
    ) {
        let Some(live) = self.live(cx) else { return };
        let (done, parts) = (live.work(what, cx, work), self.clone());
        cx.spawn(async move |cx| {
            let done = done.await;
            cx.update(|cx| then(done, &parts, cx));
        })
        .detach();
    }

    /// Does `then` with the answer of work on another thread, back on the window's.
    pub fn after<T: 'static>(&self, answer: Receiver<T>, cx: &App, then: impl FnOnce(T, &Self, &mut App) + 'static) {
        let parts = self.clone();
        cx.spawn(async move |cx| {
            if let Ok(answer) = answer.recv().await {
                cx.update(|cx| then(answer, &parts, cx));
            }
        })
        .detach();
    }
}
