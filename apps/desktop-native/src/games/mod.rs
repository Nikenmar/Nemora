//! The games and the window they open in (`ui/GameWindow.tsx`, `EloDuel/EloDuelDock.tsx`,
//! `SongGuessr/SongGuessrDock.tsx`): a layer over the page with one game in it. A game put away goes
//! on where it was; Escape puts it away and never ends it.

use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;

use crate::css::{css, tw};
use crate::duels::Pair;
use crate::layers::shadow_float;
use crate::parts::Parts;
use crate::player::Dealt;
use crate::playlists::notice;
use crate::primitives::{Button, glyph, text};
use crate::shapes::Shape;
use crate::theme::Tokens;
use crate::words::Words;

mod duel;
mod sampler;
pub mod voice;

pub use duel::Duel;

/// `rounded-dialog`.
const RADIUS: f32 = 14.0;

/// What a game asks of its window.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Leave {
    /// It stays as it is for later.
    PutAway,
    /// It is over.
    Close,
}

pub struct Games {
    parts: Parts,
    duel: Option<Entity<Duel>>,
    /// The first duel is being found.
    is_finding: bool,
    is_shown: bool,
    /// What had the keyboard's focus before.
    before: Option<FocusHandle>,
    focus: FocusHandle,
    /// The songs of the games tell how far they are.
    is_kept_up: bool,
    _finding: Task<()>,
}

impl Games {
    pub fn new(parts: Parts, cx: &mut Context<Self>) -> Self {
        // The mini player and the full screen have no room for a game.
        cx.observe(&parts.shapes, |games, shapes, cx| {
            if games.is_shown && shapes.read(cx).shape() != Shape::Normal {
                games.put_away(cx);
            }
        })
        .detach();
        Self {
            parts,
            duel: None,
            is_finding: false,
            is_shown: false,
            before: None,
            focus: cx.focus_handle(),
            is_kept_up: false,
            _finding: Task::ready(()),
        }
    }

    /// Follows the voices of the games as they tell of themselves.
    pub fn keep_up(&mut self) {
        self.is_kept_up = true;
    }

    /// Takes what the voices have told of so far.
    pub fn follow(&self, cx: &mut Context<Self>) {
        if let Some(duel) = &self.duel {
            duel.read(cx).sampler().clone().update(cx, |sampler, cx| sampler.follow(cx));
        }
    }

    pub fn is_open(&self) -> bool {
        self.is_shown
    }

    /// The duel begun, shown or put away.
    pub fn duel(&self) -> Option<&Entity<Duel>> {
        self.duel.as_ref()
    }

    pub fn is_finding(&self) -> bool {
        self.is_finding
    }

    /// Opens the duel put away, or a new one once its songs are found.
    pub fn open_duel(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.duel.is_some() {
            return self.show(window, cx);
        }
        if std::mem::replace(&mut self.is_finding, true) {
            return;
        }
        let dealing = duel::deal(&self.parts, duel::cover_side(window), cx);
        self._finding = cx.spawn_in(window, async move |games, cx| {
            let dealt = dealing.await;
            let _ = games.update_in(cx, |games, window, cx| games.dealt(dealt, window, cx));
        });
        cx.notify();
    }

    /// Opens the duel of these songs, for the stand.
    pub fn open_duel_of(&mut self, pair: Pair, window: &mut Window, cx: &mut Context<Self>) {
        self.dealt(Ok(Some((pair, [None, None]))), window, cx);
    }

    fn dealt(&mut self, dealt: Result<Option<Dealt>, String>, window: &mut Window, cx: &mut Context<Self>) {
        self.is_finding = false;
        cx.notify();
        let dealt = match dealt {
            Ok(Some(dealt)) => dealt,
            Ok(None) => {
                let words = cx.global::<Words>();
                let said = words.count("duels.tournament.notEnoughTracks", 2).to_string();
                return self.parts.tell(notice("noDuel", said).icon("swords"), cx);
            }
            Err(error) => return log::warn!("a duel: {error}"),
        };
        let duel = cx.new(|cx| Duel::new(dealt, self.parts.clone(), duel::cover_side(window), cx));
        if self.is_kept_up {
            duel.read(cx).sampler().clone().update(cx, |sampler, cx| sampler.keep_up(cx));
        }
        cx.subscribe_in(&duel, window, |games, _, leave, window, cx| {
            if *leave == Leave::Close {
                games.duel = None;
            }
            games.leave(window, cx);
        })
        .detach();
        self.duel = Some(duel);
        self.show(window, cx);
    }

    fn show(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.before = window.focused(cx);
        self.is_shown = true;
        window.focus(&self.focus, cx);
        cx.notify();
    }

    /// The window goes, and the keyboard is where it was before.
    fn leave(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.put_away(cx);
        match self.before.take() {
            Some(before) => window.focus(&before, cx),
            None => window.blur(cx),
        }
    }

    fn put_away(&mut self, cx: &mut Context<Self>) {
        self.is_shown = false;
        if let Some(duel) = &self.duel {
            duel.update(cx, |duel, cx| duel.hush(cx));
        }
        cx.notify();
    }

    /// What had the keyboard is gone: the window of the game has it.
    pub fn hold_keyboard(&self, window: &mut Window, cx: &mut App) {
        if self.is_shown {
            window.focus(&self.focus, cx);
        }
    }

    /// To the next control of the game, or the one before.
    pub fn walk(&self, is_back: bool, window: &mut Window, cx: &mut App) {
        crate::layers::walk_within(&self.focus, is_back, window, cx);
    }

    /// The keys of the games come before those of what is in them.
    fn on_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let held = event.keystroke.modifiers;
        if held.alt || held.control || held.platform {
            return;
        }
        let is_taken = match (event.keystroke.key.as_str(), &self.duel) {
            ("escape", _) => {
                self.leave(window, cx);
                true
            }
            (key, Some(duel)) => duel.update(cx, |duel, cx| duel.on_key(key, window, cx)),
            _ => false,
        };
        if is_taken {
            window.prevent_default();
            cx.stop_propagation();
        }
    }
}

impl Render for Games {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let place = div().absolute().top_0().left_0().size_full();
        let Some(duel) = self.duel.clone().filter(|_| self.is_shown) else { return place.hidden() };
        let t = cx.global::<Tokens>().clone();
        let dialog = div()
            .id("game")
            .debug_selector(|| "game".into())
            .track_focus(&self.focus)
            .capture_key_down(cx.listener(Self::on_key))
            .occlude()
            .flex()
            .flex_col()
            .w(duel::width(window))
            .max_h(window.viewport_size().height - css(48.0))
            .overflow_hidden()
            .rounded(css(RADIUS))
            .border(css(1.0))
            .border_color(t.glass_border)
            .bg(t.surface_1)
            .text_color(t.ink)
            .shadow(vec![shadow_float(&t)])
            .child(duel);
        place.child(
            div()
                .id("game-scrim")
                .size_full()
                .occlude()
                .flex()
                .items_center()
                .justify_center()
                .bg(t.scrim)
                .backdrop_blur(css(2.0))
                .child(dialog),
        )
    }
}

/// `GameHeader`: the sign and the name of a game, its switches and the buttons of its window.
fn header(icon: &'static str, title: SharedString, under: Option<SharedString>, middle: Div, t: &Tokens) -> Div {
    let name = text(title, 15.0, 18.75, 600.0, t.ink).min_w_0().overflow_hidden().text_ellipsis();
    let under =
        under.map(|under| text(under, 12.0, 16.0, 400.0, t.ink_dim).min_w_0().overflow_hidden().text_ellipsis());
    div()
        .flex_none()
        .flex()
        .items_center()
        .gap(tw(3.0))
        .h(tw(16.0))
        .border_b(css(1.0))
        .border_color(t.line)
        .px(tw(5.0))
        .child(
            div()
                .flex_none()
                .flex()
                .items_center()
                .justify_center()
                .w(tw(7.0))
                .h(tw(9.0))
                .child(glyph(icon, 22.0, false)),
        )
        .child(div().flex_1().min_w_0().flex().flex_col().child(name).children(under))
        .child(middle)
}

/// The buttons of a game's window.
fn window_buttons(buttons: [Button; 2]) -> Div {
    div().flex_none().ml(tw(1.0)).flex().items_center().gap(tw(0.5)).children(buttons)
}

/// `ui/Kbd.tsx`: a key, drawn as one.
pub(crate) enum Key {
    Icon(&'static str),
    Named(&'static str),
}

pub(crate) fn key(key: Key, t: &Tokens) -> Div {
    let size = css(22.0);
    div()
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .h(size)
        .min_w(size)
        .rounded(css(5.0))
        .border(css(1.0))
        .border_color(t.line)
        .bg(t.surface_2)
        .px(tw(1.0))
        .text_color(t.ink_dim)
        .map(|d| match key {
            Key::Icon(name) => d.child(glyph(name, 15.0, false)),
            Key::Named(name) => d.child(text(name, 11.0, 11.0, 600.0, t.ink_dim)),
        })
}
