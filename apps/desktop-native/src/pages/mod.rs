//! The pages the window opens (docs/gpui/05-ui-port.md, U3 to U5). A page is made when its stop on
//! the way is first shown and kept with it ([`crate::navigation`]), so going back finds it as it was.

use std::rc::Rc;

use gpui_kit::*;

use crate::navigation::Page;
use crate::parts::Parts;
use crate::primitives::EmptyState;

mod songs;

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
        Page::Songs => Opened::new(cx.new(|cx| SongsPage::new(parts, cx))),
        // The other pages come with the library (docs/gpui/05-ui-port.md, U3 to U5).
        page => Opened::new(cx.new(|_| Unported(format!("{page:?}").into()))),
    }
}

struct Unported(SharedString);

impl PageView for Unported {}

impl Render for Unported {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        EmptyState::new("construction", self.0.clone())
    }
}
