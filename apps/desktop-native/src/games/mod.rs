//! The games and the window they open in (`ui/GameWindow.tsx`, `EloDuel/EloDuelDock.tsx`,
//! `SongGuessr/SongGuessrDock.tsx`): a layer over the page with one game in it. A game put away goes
//! on where it was; Escape puts it away and never ends it.

use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use nemora_app::guessr::State;
use nemora_audio::analysis::OffsetCache;

use crate::css::{css, tw};
use crate::duels::Pair;
use crate::guessr::{Source, Track, saved};
use crate::layers::shadow_float;
use crate::motion::{self, CLEAR, Curve, Timing, appear, scaled};
use crate::parts::Parts;
use crate::player::Dealt;
use crate::playlists::notice;
use crate::primitives::{Button, glyph, text};
use crate::shapes::Shape;
use crate::theme::Tokens;
use crate::words::Words;

mod conflicts;
mod duel;
mod guessr;
mod sampler;
pub mod voice;

pub use conflicts::Conflicts;
pub use duel::Duel;
pub use guessr::{Guessr, Phase, Tried, standing};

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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Game {
    Duel,
    Guessr,
    Conflicts,
}

/// The window of the games, for a page that opens one.
struct Layer(WeakEntity<Games>);

impl Global for Layer {}

pub struct Games {
    parts: Parts,
    duel: Option<Entity<Duel>>,
    guessr: Option<Entity<Guessr>>,
    /// The conflicts of the artists' names, while they are in the window: they are found anew each time.
    conflicts: Option<Entity<Conflicts>>,
    /// The first duel is being found.
    is_finding: bool,
    /// The game in the window, while it is open.
    shown: Option<Game>,
    /// Where the songs to guess were from last. An artist or an album is kept no longer than this.
    source: Option<Source>,
    offsets: OffsetCache,
    /// What had the keyboard's focus before.
    before: Option<FocusHandle>,
    focus: FocusHandle,
    /// The songs of the games tell how far they are.
    is_kept_up: bool,
    _finding: Task<()>,
    _reading: Task<()>,
}

impl Games {
    pub fn new(parts: Parts, cx: &mut Context<Self>) -> Self {
        // The mini player and the full screen have no room for a game.
        cx.observe(&parts.shapes, |games, shapes, cx| {
            if games.is_open() && shapes.read(cx).shape() != Shape::Normal {
                games.put_away(cx);
            }
        })
        .detach();
        cx.set_global(Layer(cx.weak_entity()));
        Self {
            parts,
            duel: None,
            guessr: None,
            conflicts: None,
            is_finding: false,
            shown: None,
            source: None,
            offsets: OffsetCache::default(),
            before: None,
            focus: cx.focus_handle(),
            is_kept_up: false,
            _finding: Task::ready(()),
            _reading: Task::ready(()),
        }
    }

    /// Follows the voices of the games as they tell of themselves.
    pub fn keep_up(&mut self) {
        self.is_kept_up = true;
    }

    /// Takes what the voices have told of so far.
    pub fn follow(&self, cx: &mut Context<Self>) {
        let duel = self.duel.as_ref().map(|duel| duel.read(cx).sampler().clone());
        let guessr = self.guessr.as_ref().map(|guessr| guessr.read(cx).sampler().clone());
        for sampler in duel.into_iter().chain(guessr) {
            sampler.update(cx, |sampler, cx| sampler.follow(cx));
        }
    }

    pub fn is_open(&self) -> bool {
        self.shown.is_some()
    }

    /// The game in the window, while it is open.
    pub fn shown(&self) -> Option<Game> {
        self.shown
    }

    /// The duel begun, shown or put away.
    pub fn duel(&self) -> Option<&Entity<Duel>> {
        self.duel.as_ref()
    }

    /// Song Guessr as it was left, shown or put away.
    pub fn guessr(&self) -> Option<&Entity<Guessr>> {
        self.guessr.as_ref()
    }

    pub fn conflicts(&self) -> Option<&Entity<Conflicts>> {
        self.conflicts.as_ref()
    }

    pub fn is_finding(&self) -> bool {
        self.is_finding
    }

    /// Opens the duel put away, or a new one once its songs are found.
    pub fn open_duel(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.duel.is_some() {
            return self.show(Game::Duel, window, cx);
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
        self.keep_up_with(duel.read(cx).sampler().clone(), cx);
        cx.subscribe_in(&duel, window, |games, _, leave, window, cx| {
            if *leave == Leave::Close {
                games.duel = None;
            }
            games.leave(window, cx);
        })
        .detach();
        self.duel = Some(duel);
        self.show(Game::Duel, window, cx);
    }

    /// Opens Song Guessr as it was put away, or a new round of it.
    pub fn open_guessr(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.guessr.is_some() {
            return self.show(Game::Guessr, window, cx);
        }
        let store = self.parts.shelf.read(cx).store().clone();
        let state = cx.background_spawn(async move { store.read(saved) });
        self._reading = cx.spawn_in(window, async move |games, cx| {
            let state = state.await;
            let _ = games.update_in(cx, |games, window, cx| match state {
                Ok(state) => games.begin_guessr(state, None, window, cx),
                Err(error) => log::warn!("Song Guessr: {error}"),
            });
        });
    }

    /// Opens Song Guessr with this song to guess, for the stand.
    pub fn open_guessr_of(&mut self, answer: Track, window: &mut Window, cx: &mut Context<Self>) {
        match self.parts.shelf.read(cx).store().read(saved) {
            Ok(state) => self.begin_guessr(state, Some(answer), window, cx),
            Err(error) => log::warn!("Song Guessr: {error}"),
        }
    }

    fn begin_guessr(&mut self, state: State, answer: Option<Track>, window: &mut Window, cx: &mut Context<Self>) {
        let begun = guessr::Begun { state, source: self.source.clone(), answer, offsets: self.offsets.clone() };
        let guessr = cx.new(|cx| Guessr::new(begun, self.parts.clone(), window, cx));
        self.keep_up_with(guessr.read(cx).sampler().clone(), cx);
        cx.subscribe_in(&guessr, window, |games, guessr, leave, window, cx| {
            if *leave == Leave::Close {
                games.source = Some(guessr.read(cx).source().clone());
                games.guessr = None;
            }
            games.leave(window, cx);
        })
        .detach();
        // The songs a guess may mean are drawn here.
        cx.observe(&guessr, |_, _, cx| cx.notify()).detach();
        self.guessr = Some(guessr);
        self.show(Game::Guessr, window, cx);
    }

    /// Opens the conflicts of the artists' names.
    pub fn resolve_conflicts(window: &mut Window, cx: &mut App) {
        let games = cx.try_global::<Layer>().and_then(|layer| layer.0.upgrade());
        if let Some(games) = games {
            games.update(cx, |games, cx| games.open_conflicts(window, cx));
        }
    }

    pub fn open_conflicts(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.show(Game::Conflicts, window, cx);
        let conflicts = cx.new(|cx| Conflicts::new(self.parts.clone(), cx));
        cx.subscribe_in(&conflicts, window, |games, _, _, window, cx| games.leave(window, cx)).detach();
        // The songs of a name are drawn here.
        cx.observe(&conflicts, |_, _, cx| cx.notify()).detach();
        self.conflicts = Some(conflicts);
    }

    fn keep_up_with(&self, sampler: Entity<sampler::Sampler>, cx: &mut Context<Self>) {
        if self.is_kept_up {
            sampler.update(cx, |sampler, cx| sampler.keep_up(cx));
        }
    }

    fn show(&mut self, game: Game, window: &mut Window, cx: &mut Context<Self>) {
        if self.shown != Some(game) {
            self.put_away(cx);
            self.before = window.focused(cx);
        }
        self.shown = Some(game);
        self.hold_keyboard(window, cx);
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
        (self.shown, self.conflicts) = (None, None);
        if let Some(duel) = &self.duel {
            duel.update(cx, |duel, cx| duel.hush(cx));
        }
        if let Some(guessr) = &self.guessr {
            guessr.update(cx, |guessr, cx| guessr.hush(cx));
        }
        cx.notify();
    }

    /// What had the keyboard is gone: the field of a guess has it, or the window of the game.
    pub fn hold_keyboard(&self, window: &mut Window, cx: &mut App) {
        let has_field = match (self.shown, &self.guessr) {
            (None, _) => return,
            (Some(Game::Guessr), Some(guessr)) => guessr.update(cx, |guessr, cx| guessr.take_keyboard(window, cx)),
            _ => false,
        };
        if !has_field {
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
        let key = event.keystroke.key.as_str();
        let is_taken = match (self.shown, &self.duel, &self.guessr) {
            (Some(Game::Duel), Some(duel), _) => duel.update(cx, |duel, cx| duel.on_key(key, window, cx)),
            (Some(Game::Guessr), _, Some(guessr)) => guessr.update(cx, |guessr, cx| guessr.on_key(key, window, cx)),
            (Some(Game::Conflicts), ..) => self
                .conflicts
                .as_ref()
                .is_some_and(|conflicts| conflicts.update(cx, |conflicts, cx| conflicts.on_key(key, window, cx))),
            _ => false,
        };
        if !is_taken && key != "escape" {
            return;
        }
        if !is_taken {
            self.leave(window, cx);
        }
        window.prevent_default();
        cx.stop_propagation();
    }
}

impl Render for Games {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let place = div().absolute().top_0().left_0().size_full();
        let t = cx.global::<Tokens>().clone();
        let mut over = None;
        let as_long_as_it_is =
            |window: &Window| div().w(duel::width(window)).max_h(window.viewport_size().height - css(48.0));
        let dialog = match (self.shown, self.duel.clone(), self.guessr.clone()) {
            (Some(Game::Duel), Some(duel), _) => as_long_as_it_is(window).child(duel),
            (Some(Game::Conflicts), ..) => {
                let conflicts = self.conflicts.clone();
                over = conflicts.as_ref().and_then(|conflicts| conflicts.update(cx, |it, cx| it.over(window, cx)));
                as_long_as_it_is(window).children(conflicts)
            }
            (Some(Game::Guessr), _, Some(guessr)) => {
                over = guessr.update(cx, |guessr, cx| guessr.over(window, cx));
                let (width, height) = guessr::measures(window);
                div().w(width).h(height).child(guessr)
            }
            _ => return place.hidden(),
        };
        let dialog = dialog
            .id("game")
            .debug_selector(|| "game".into())
            .track_focus(&self.focus)
            .capture_key_down(cx.listener(Self::on_key))
            .occlude()
            .flex()
            .flex_col()
            .overflow_hidden()
            .rounded(css(RADIUS))
            .border(css(1.0))
            .border_color(t.glass_border)
            .bg(t.surface_1)
            .text_color(t.ink)
            .shadow(vec![shadow_float(&t)]);
        let scrim = div()
            .id("game-scrim")
            .size_full()
            .occlude()
            .flex()
            .items_center()
            .justify_center()
            .bg(t.scrim)
            .backdrop_blur(css(2.0))
            // `gameDialogIn`; it goes at once.
            .child(appear("game-in", scaled(CLEAR, 0.97), Timing::new(motion::SHORT, Curve::Out), dialog));
        place.child(scrim).children(over)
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
fn window_buttons(buttons: impl IntoIterator<Item = Button>) -> Div {
    div().flex_none().ml(tw(1.0)).flex().items_center().gap(tw(0.5)).children(buttons)
}

/// `ring-2 ring-echo` around a card with corners of this radius.
fn ring(corner: f32, t: &Tokens) -> Div {
    let width = css(2.0);
    div().absolute().inset(-width).rounded(css(corner) + width).border(width).border_color(t.echo)
}

/// A key and what it does.
fn hint(name: Key, does: SharedString, t: &Tokens) -> Div {
    div()
        .flex_none()
        .flex()
        .items_center()
        .gap(tw(1.5))
        .child(key(name, t))
        .child(text(does, 11.5, 14.0, 500.0, t.ink_dim))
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
