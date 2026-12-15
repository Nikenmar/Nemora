//! The pages the window opens (docs/gpui/05-ui-port.md, U3 to U5). A page is made when its stop on
//! the way is first shown and kept with it ([`crate::navigation`]), so going back finds it as it was.

use std::rc::Rc;

use gpui_kit::*;

use crate::navigation::Page;
use crate::parts::Parts;
use crate::primitives::EmptyState;
use crate::selection::Kind;

mod about;
mod artist;
mod catalog;
mod collection;
mod songs;
mod suggestions;

use artist::ArtistPage;
use catalog::CatalogPage;
use collection::CollectionPage;
use songs::SongsPage;

/// What the window asks of any page.
trait PageView: Render {
    /// Ctrl+A.
    fn select_all(&mut self, _: &mut Context<Self>)
    where
        Self: Sized,
    {
    }
}

/// A page that is open, or was and is kept.
pub struct Opened {
    pub view: AnyView,
    pub select_all: Rc<dyn Fn(&mut App)>,
}

impl Opened {
    fn new<V: PageView>(view: Entity<V>) -> Self {
        let select = view.clone();
        Self { view: view.into(), select_all: Rc::new(move |cx| select.update(cx, V::select_all)) }
    }
}

pub fn open(page: &Page, parts: &Parts, cx: &mut App) -> Opened {
    match page {
        Page::Artist { id } => return Opened::new(cx.new(|cx| ArtistPage::new(id, parts, cx))),
        Page::Album { id } => return collection(Kind::Albums, id, parts, cx),
        Page::Genre { id } => return collection(Kind::Genres, id, parts, cx),
        Page::Playlist { id } => return collection(Kind::Playlists, id, parts, cx),
        _ => {}
    }
    let mut catalog = |kind| Opened::new(cx.new(|cx| CatalogPage::new(kind, parts, cx)));
    match page {
        Page::Songs => Opened::new(cx.new(|cx| SongsPage::new(parts, cx))),
        Page::Artists => catalog(Kind::Artists),
        Page::Albums => catalog(Kind::Albums),
        Page::Genres => catalog(Kind::Genres),
        Page::Playlists => catalog(Kind::Playlists),
        // The other pages come with the library (docs/gpui/05-ui-port.md, U3 to U5).
        page => Opened::new(cx.new(|_| Unported(format!("{page:?}").into()))),
    }
}

fn collection(kind: Kind, id: &str, parts: &Parts, cx: &mut App) -> Opened {
    Opened::new(cx.new(|cx| CollectionPage::new(kind, id, parts, cx)))
}

struct Unported(SharedString);

impl PageView for Unported {}

impl Render for Unported {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        EmptyState::new("construction", self.0.clone())
    }
}
