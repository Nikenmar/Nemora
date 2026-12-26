//! The window: the title bar, the sidebar, the open page and the player bar (`App.tsx`,
//! `BodyAndSidebarContainer.tsx`, `Body.tsx`), and the layers over them.
//!
//! Every part is an entity of its own and draws itself again when what it observes changes: the
//! [`Deck`] (the player), the [`Navigation`] (the pages).

use std::rc::Rc;
use std::time::Duration;

use gpui_kit::base::{ReduceMotionPreference, TextSelection, set_reduce_motion_preference};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use nemora_app::cloud::Order;
use nemora_app::notices::{Notice, NoticeButton};
use nemora_core::time::parse_iso_ms;
use nemora_i18n::{Options, Value};

use crate::cloud::CloudSync;
use crate::covers::CoverCache;
use crate::css::{ZOOM, css};
use crate::data::Library;
use crate::deck::Deck;
use crate::drag::{self, Dragged};
use crate::duels;
use crate::fonts;
use crate::games::Games;
use crate::guessr;
use crate::layers::showcase::Showcase;
use crate::layers::update::{NewVersion, Stage};
use crate::layers::{Menus, NoticeBoard, Prompt, Prompts, Tips, UpdateCard};
use crate::look::Look;
use crate::lyrics::Lyrics;
use crate::motion::{self, Curve, Timing, landing, passing};
use crate::navigation::{AlreadyOpen, Navigation, Page};
use crate::network::Network;
use crate::outside;
use crate::pages::{self, Opened};
use crate::parts::Parts;
use crate::picks::Picks;
use crate::pins::Pins;
use crate::player::{Live, Press, SongFile};
use crate::prompts;
use crate::selection::Selection;
use crate::shapes::{Shape, Shapes};
use crate::shelf::{Shelf, Store};
use crate::theme::{Appearance, Tokens};
use crate::visuals::Visuals;
use crate::words::Words;

mod ambient;
mod backdrop;
mod controls;
mod faces;
mod file_drop;
mod full_screen;
mod keys;
mod light;
pub mod lyrics_view;
mod mini_player;
mod player_bar;
mod search;
mod seek_bar;
mod seek_row;
mod sidebar;
mod sound_panel;
mod spectrum;
mod title_bar;
mod up_next;

use ambient::Ambient;
pub use controls::volume_slider;
pub use faces::Faces;
use full_screen::FullScreen;
use keys::Shortcut;
use light::PageLight;
use mini_player::MiniPlayer;
use player_bar::PlayerBar;
use search::SearchField;
use sidebar::Sidebar;
pub use sound_panel::SoundPanel;
use title_bar::TitleBar;
pub use up_next::UpNext;

/// How many pages passed on the way are kept as they were left.
const PAGES_KEPT: usize = 12;

/// The window's width in CSS pixels, for the view's breakpoints (`tailwind.config.js`, `screens`). The
/// page's zoom is in what a media query reads: a window of 1023 px is 1076.8 of them.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Size(f32);

impl Size {
    pub fn of(window: &Window) -> Self {
        Self::in_window(window.viewport_size().width)
    }

    fn in_window(width: Pixels) -> Self {
        Self(f32::from(width) / ZOOM)
    }

    /// `lg`: up to 1023 px.
    pub fn is_narrow(self) -> bool {
        self.0 <= 1023.0
    }

    /// The width of the sidebar.
    pub fn sidebar(self) -> Pixels {
        css(if self.is_narrow() { 72.0 } else { 216.0 })
    }

    /// What is left for a page beside it.
    pub fn page(self) -> Pixels {
        css(self.0) - self.sidebar()
    }

    /// `xl`: up to 1279 px.
    pub fn is_medium(self) -> bool {
        self.0 <= 1279.0
    }

    /// `md`: up to 900 px.
    pub fn is_tight(self) -> bool {
        self.0 <= 900.0
    }

    /// `sm`: up to 800 px.
    pub fn is_small(self) -> bool {
        self.0 <= 800.0
    }
}

/// A dialog open over the shell, by its name in the stand's vocabulary (`prompt <name>`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OpenPrompt {
    /// `showcase`: every primitive (surface `00-primitives`).
    Showcase,
    /// `shortcuts`: the keys of the window (surface `05-dialog-shortcuts`).
    Shortcuts,
    /// `confirm`: something is to be removed for good (surface `05-dialog-confirm`).
    Confirm,
    /// `block`, `delete` and `rename`: the dialogs of the song in the player.
    Block,
    Delete,
    Rename,
    /// `why`: why Smart Shuffle plays it (surface `36c-why-this-song`).
    Why,
    /// `add-folders` and `block-folder`: those of the page of the music folders.
    AddFolders,
    BlockFolder,
    /// `link`: a page is to open in the browser (surface `05-dialog-link`).
    Link,
    /// `privacy`, `release-notes`, `licences`, `reset` and `clear-settings`: those of Settings, About.
    Privacy,
    ReleaseNotes,
    Licences,
    Reset,
    ClearSettings,
    /// `unsupported`: a file Nemora does not read was dropped on the window.
    Unsupported,
}

impl OpenPrompt {
    pub fn from_name(name: &str) -> Option<Self> {
        match name {
            "showcase" => Some(Self::Showcase),
            "shortcuts" => Some(Self::Shortcuts),
            "confirm" => Some(Self::Confirm),
            "block" => Some(Self::Block),
            "delete" => Some(Self::Delete),
            "rename" => Some(Self::Rename),
            "why" => Some(Self::Why),
            "link" => Some(Self::Link),
            "add-folders" => Some(Self::AddFolders),
            "block-folder" => Some(Self::BlockFolder),
            "privacy" => Some(Self::Privacy),
            "release-notes" => Some(Self::ReleaseNotes),
            "licences" => Some(Self::Licences),
            "reset" => Some(Self::Reset),
            "clear-settings" => Some(Self::ClearSettings),
            "unsupported" => Some(Self::Unsupported),
            _ => None,
        }
    }

    fn prompt(self, parts: &Parts, window: &mut Window, cx: &mut App) -> Prompt {
        let song = parts.deck.read(cx).bar().song.clone();
        let (id, title, path) = song.map(|song| (song.id, song.title, song.path)).unwrap_or_default();
        match self {
            Self::Showcase => Prompt::new(|_, _| Showcase),
            Self::Shortcuts => prompts::shortcuts::prompt(),
            // The words of the reference (`other/shots.tsx`).
            Self::Confirm => prompts::confirm::prompt(
                "Delete tierlist",
                "Summer 2026 and its 42 placements will be removed. Songs stay in the library.",
                "Delete",
                |_, _| {},
            ),
            Self::Link => prompts::open_link::prompt("https://github.com/Nikenmar/Nemora/issues", "", parts, cx),
            Self::AddFolders => {
                let paths = [r"E:\Music", r"D:\Archive\Live recordings"].map(str::to_owned);
                prompts::add_folders::prompt(paths.into(), parts, cx)
            }
            Self::BlockFolder => prompts::block_folders::prompt(vec![r"E:\Music\Live".to_owned()], parts),
            Self::Privacy => prompts::privacy::prompt(),
            Self::ReleaseNotes => prompts::release_notes::prompt(),
            Self::Licences => prompts::licences::open_source(cx),
            Self::Reset => prompts::start_over::reset(parts),
            Self::ClearSettings => prompts::start_over::clear_settings(parts),
            Self::Unsupported => prompts::unsupported_file::prompt(r"E:\Downloads\notes.txt"),
            Self::Block => prompts::block_songs::prompt(id, &title, parts, cx),
            Self::Delete => {
                let file = SongFile { song: id, title, path: path.unwrap_or_default() };
                prompts::delete_songs::prompt(vec![file], parts, cx)
            }
            Self::Rename => prompts::rename_version::prompt(0, &format!("{title} - Slowed"), parts, window, cx),
            Self::Why => prompts::why_song::prompt(id, title, parts, cx),
        }
    }
}

pub struct Shell {
    deck: Entity<Deck>,
    navigation: Entity<Navigation>,
    parts: Parts,
    look: Entity<Look>,
    title_bar: Entity<TitleBar>,
    search: Entity<SearchField>,
    sidebar: Entity<Sidebar>,
    player_bar: Entity<PlayerBar>,
    mini_player: Entity<MiniPlayer>,
    full_screen: Entity<FullScreen>,
    ambient: Entity<Ambient>,
    /// The pages by the number of their stop on the way, the one shown last at the end.
    pages: Vec<(u64, Page, Opened)>,
    games: Entity<Games>,
    prompts: Entity<Prompts>,
    notices: Entity<NoticeBoard>,
    update: Entity<UpdateCard>,
    menus: Entity<Menus>,
    tips: Entity<Tips>,
    light: PageLight,
    /// The shape drawn last.
    shown: Shape,
    /// The stop on the way whose page was drawn last.
    stop: Option<u64>,
    /// The focus came by the mouse, not by Tab: Space plays and pauses then, whatever has it, as in
    /// 3.0.5. Only a control reached by the keyboard is pressed by it.
    is_mouse_focus: bool,
}

impl Shell {
    /// The window over a profile's library, with the player when it plays from it. It opens on the
    /// profile's start page.
    pub fn new(library: Library, live: Option<Live>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let covers = Rc::new(if live.is_some() { CoverCache::working(cx) } else { CoverCache::default() });
        let store = live.as_ref().map(|live| Store::Live(live.host().clone()));
        let shelf = cx.new(|_| match store {
            Some(store) => Shelf::new(store, library.sorts.clone()),
            None => Shelf::of_profile(&library.profile, library.sorts.clone()),
        });
        let deck = cx.new(|cx| Deck::new(&library, live, cx));
        let picks = cx.new(|cx| Picks::new(&deck, &shelf, cx));
        let navigation = cx.new(|_| Navigation::new(library.start_page.clone()));
        cx.observe(&navigation, |shell, _, cx| {
            shell.turn_day();
            cx.notify();
        })
        .detach();
        cx.observe_window_activation(window, |shell, window, cx| {
            if window.is_window_active() && shell.turn_day() {
                cx.notify();
            }
        })
        .detach();
        let notices = cx.new(NoticeBoard::new);
        cx.subscribe(&navigation, |shell, _, _: &AlreadyOpen, cx| {
            if shell.turn_day() {
                return cx.notify();
            }
            let mut notice =
                Notice::new("alreadyInCurrentPage", cx.global::<Words>().t("notifications.alreadyInPage")).icon("info");
            notice.duration = Some(Duration::from_millis(2_500));
            shell.notices.update(cx, |board, cx| board.show(notice, cx));
        })
        .detach();
        cx.subscribe(&notices, |shell, _, button: &NoticeButton, cx| match button {
            NoticeButton::ResyncLibrary => {
                if let Some(live) = shell.deck.read(cx).live() {
                    live.rescan();
                }
            }
        })
        .detach();
        cx.on_focus_lost(window, |shell, window, cx| {
            let prompts = shell.prompts.clone();
            if prompts.read(cx).is_open() {
                return prompts.update(cx, |prompts, cx| prompts.hold_keyboard(window, cx));
            }
            let games = shell.games.clone();
            games.update(cx, |games, cx| games.hold_keyboard(window, cx));
        })
        .detach();
        cx.observe_keystrokes(|shell, event, window, cx| {
            shell.ambient.update(cx, Ambient::wake);
            shell.parts.up_next.update(cx, |next, cx| next.on_key(&event.keystroke, cx));
            // The kit's root copies the chosen text when something under it has the focus; with
            // nothing focused the key reaches no binding, and the text is copied here.
            if event.action.is_none() && keys::is_copy(&event.keystroke) {
                let chosen = TextSelection::selected_text(window, cx);
                if !chosen.trim().is_empty() {
                    cx.write_to_clipboard(ClipboardItem::new_string(chosen.trim().to_owned()));
                }
            }
            if event.keystroke.key == "tab"
                && matches!(event.keystroke.modifiers, Modifiers { control: false, alt: false, platform: false, .. })
            {
                shell.is_mouse_focus = false;
                let is_back = event.keystroke.modifiers.shift;
                let (prompts, games) = (shell.prompts.clone(), shell.games.clone());
                return if prompts.read(cx).is_open() {
                    prompts.update(cx, |prompts, cx| prompts.walk(is_back, window, cx));
                } else if games.read(cx).is_open() {
                    games.update(cx, |games, cx| games.walk(is_back, window, cx));
                } else if is_back {
                    window.focus_prev(cx);
                } else {
                    window.focus_next(cx);
                };
            }
            // The context of the kit's text inputs.
            let is_typing = event.context_stack.iter().any(|context| context.contains("Input"));
            let has_dialog = shell.prompts.read(cx).is_open() || shell.games.read(cx).is_open();
            let focus = keys::Focus {
                is_typing,
                // The mini player shows no dialogs.
                is_modal: has_dialog && shell.shape(cx) != Shape::Mini,
                // A page may have the focus itself; it is no stop of Tab's.
                is_on_control: !shell.is_mouse_focus && window.focused(cx).is_some_and(|focus| focus.tab_stop),
            };
            if let Some(shortcut) = keys::shortcut(&event.keystroke, focus) {
                // What the mouse gave the focus to would be pressed too as Space comes up.
                if matches!(shortcut, Shortcut::PlayPause) && window.focused(cx).is_some() {
                    window.blur(cx);
                }
                shell.act(shortcut, window, cx);
            }
        })
        .detach();
        let look = cx.new(|cx| Look::new(library.follows_windows, &deck, cx));
        motion::init(cx);
        let light = PageLight::new(cx.global::<Tokens>());
        cx.observe_global::<Tokens>(|shell, cx| shell.light.follow(cx.global::<Tokens>())).detach();
        let search = cx.new(|cx| SearchField::new(navigation.clone(), window, cx));
        let shapes = cx.new(|_| Shapes::new(deck.clone(), library.places, library.is_mini_on_top));
        cx.observe(&shapes, |shell, shapes, cx| {
            let is_over_cover = shapes.read(cx).shape() != Shape::Normal;
            shell.look.update(cx, |look, cx| look.set_over_cover(is_over_cover, cx));
            cx.notify();
        })
        .detach();
        let parts = Parts {
            deck: deck.clone(),
            navigation: navigation.clone(),
            lyrics: cx.new(|cx| Lyrics::new(deck.clone(), shapes.clone(), navigation.clone(), cx)),
            shapes,
            notices: notices.clone(),
            sound_panel: cx.new(|cx| SoundPanel::new(deck.clone(), notices.clone(), cx)),
            up_next: cx.new(|cx| UpNext::new(deck.clone(), cx)),
            faces: cx.new(|cx| Faces::new(deck.clone(), shelf.clone(), cx)),
            visuals: cx.new(|_| Visuals::new(deck.clone())),
            pins: cx.new(|cx| Pins::new(deck.clone(), &shelf, cx)),
            shelf,
            look: look.clone(),
            selection: cx.new(|_| Selection::default()),
            picks,
            network: cx.new(|cx| Network::new(deck.read(cx).live().is_some_and(|live| !live.is_offline()), cx)),
            cloud: cx.new(|cx| CloudSync::new(deck.clone(), cx)),
            covers,
        };
        let mut is_still = deck.read(cx).is_still();
        show_stillness(is_still, cx);
        cx.observe(&deck, move |_, deck, cx| {
            if std::mem::replace(&mut is_still, deck.read(cx).is_still()) != is_still {
                show_stillness(is_still, cx);
            }
        })
        .detach();
        let update = cx.new(|_| UpdateCard::new(parts.covers.clone()));
        let ambient = cx.new(|cx| Ambient::new(parts.clone(), look.clone(), cx));
        let games = cx.new(|cx| Games::new(parts.clone(), cx));
        cx.observe(&ambient, |_, _, cx| cx.notify()).detach();
        Self {
            title_bar: cx.new(|cx| TitleBar::new(parts.clone(), search.clone(), cx)),
            search,
            sidebar: cx.new(|cx| Sidebar::new(parts.clone(), games.clone(), cx)),
            player_bar: cx.new(|cx| PlayerBar::new(parts.clone(), cx)),
            mini_player: cx.new(|cx| MiniPlayer::new(parts.clone(), cx)),
            full_screen: cx.new(|cx| FullScreen::new(parts.clone(), ambient.clone(), cx)),
            ambient,
            pages: Vec::new(),
            deck,
            navigation,
            parts,
            look,
            games,
            prompts: Prompts::of_app(cx),
            notices,
            update,
            menus: Menus::of_app(cx),
            tips: Tips::of_app(cx),
            light,
            shown: Shape::Normal,
            stop: None,
            is_mouse_focus: false,
        }
    }

    pub fn with_prompt(self, prompt: Option<OpenPrompt>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        if let Some(prompt) = prompt {
            let prompt = prompt.prompt(&self.parts, window, cx);
            Prompts::show(prompt, window, cx);
        }
        self
    }

    /// Offers a made-up version, or is at a stage of fetching it, for the stand.
    pub fn with_update(self, stage: Option<Stage>, cx: &mut Context<Self>) -> Self {
        if let Some(stage) = stage {
            self.update.update(cx, |card, cx| {
                card.offer(sample_version(), cx);
                card.reach(stage, cx);
            });
        }
        self
    }

    /// Opens the duel of the songs with these titles, for the stand.
    pub fn with_duel(self, songs: Option<[String; 2]>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let Some([left, right]) = &songs else { return self };
        let store = self.parts.shelf.read(cx).store().clone();
        match store.read(|reader| duels::of_titles(reader, [left, right])) {
            Ok(Some(pair)) => self.games.update(cx, |games, cx| games.open_duel_of(pair, window, cx)),
            Ok(None) => log::warn!("the songs of the duel are not in the library"),
            Err(error) => log::warn!("{error}"),
        }
        self
    }

    /// Opens Song Guessr with the song of this title to guess, for the stand.
    pub fn with_guessr(self, title: Option<String>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let Some(title) = title else { return self };
        let store = self.parts.shelf.read(cx).store().clone();
        match store.read(|reader| guessr::of_title(reader, &title)) {
            Ok(Some(answer)) => self.games.update(cx, |games, cx| games.open_guessr_of(answer, window, cx)),
            Ok(None) => log::warn!("the song to guess is not in the game"),
            Err(error) => log::warn!("{error}"),
        }
        self
    }

    /// Opens the conflicts of the artists' names, for the stand.
    pub fn with_conflicts(self, is_open: bool, window: &mut Window, cx: &mut Context<Self>) -> Self {
        if is_open {
            self.games.update(cx, |games, cx| games.open_conflicts(window, cx));
        }
        self
    }

    /// Draws another shape of the window in it as it is, for the stand.
    pub fn with_shape(self, shape: Shape, cx: &mut Context<Self>) -> Self {
        self.parts.shapes.update(cx, |shapes, cx| shapes.show(shape, cx));
        self
    }

    /// Follows the player and does what other programs need of the window.
    pub fn serving(self, window: &mut Window, cx: &mut Context<Self>) -> Self {
        self.deck.update(cx, |deck, cx| deck.keep_up(cx));
        self.games.update(cx, |games, _| games.keep_up());
        self.parts.shapes.update(cx, |shapes, cx| shapes.serve(window, cx));
        outside::serve(&self.parts, window, cx);
        cx.observe(&self.parts.network, |shell, network, cx| {
            if network.read(cx).is_online() {
                shell.parts.cloud.update(cx, |cloud, cx| cloud.order(Order::Woke, cx));
            }
        })
        .detach();
        cx.observe_window_activation(window, |shell, window, cx| {
            if window.is_window_active() {
                shell.parts.cloud.update(cx, |cloud, cx| cloud.order(Order::Woke, cx));
            } else {
                shell.tips.update(cx, Tips::dismiss);
                shell.menus.update(cx, |menus, cx| menus.close(window, cx));
            }
        })
        .detach();
        self
    }

    /// Does what a key asks for.
    fn act(&mut self, shortcut: Shortcut, window: &mut Window, cx: &mut Context<Self>) {
        let is_of_pages = matches!(
            shortcut,
            Shortcut::Queue
                | Shortcut::Shortcuts
                | Shortcut::Home
                | Shortcut::PageBack
                | Shortcut::PageForward
                | Shortcut::Search
                | Shortcut::SelectAll
        );
        if is_of_pages && self.shape(cx) != Shape::Normal {
            return;
        }
        let press = match shortcut {
            Shortcut::PlayPause => Press::PlayPause,
            Shortcut::Next => Press::Next,
            Shortcut::Back => Press::Back,
            Shortcut::Mute => Press::Mute,
            Shortcut::Shuffle => Press::Shuffle,
            Shortcut::Repeat => Press::Repeat,
            Shortcut::Like => Press::Like,
            Shortcut::Seek(seconds) => return self.deck.update(cx, |deck, cx| deck.seek_by(seconds, cx)),
            Shortcut::Volume(by) => return self.deck.update(cx, |deck, cx| deck.turn_volume(by, cx)),
            Shortcut::Speed(by) => return self.change_speed(Some(by), cx),
            Shortcut::UsualSpeed => return self.change_speed(None, cx),
            Shortcut::Theme => return self.change_theme(cx),
            Shortcut::Lyrics if self.shape(cx) != Shape::Normal => {
                return self.parts.lyrics.update(cx, Lyrics::toggle);
            }
            Shortcut::LyricsLine { is_next } => {
                return self.parts.lyrics.update(cx, |lyrics, cx| lyrics.skip(is_next, cx));
            }
            Shortcut::Lyrics => return self.navigation.update(cx, |pages, cx| pages.toggle(Page::Lyrics, cx)),
            Shortcut::Queue => return self.navigation.update(cx, |pages, cx| pages.toggle(Page::Queue, cx)),
            Shortcut::Shortcuts => return Prompts::show(prompts::shortcuts::prompt(), window, cx),
            Shortcut::Home => return self.navigation.update(cx, Navigation::home),
            Shortcut::PageBack => return self.navigation.update(cx, Navigation::back),
            Shortcut::PageForward => return self.navigation.update(cx, Navigation::forward),
            Shortcut::MiniPlayer => {
                return self.parts.shapes.update(cx, |shapes, cx| shapes.toggle(Shape::Mini, window, cx));
            }
            Shortcut::OnTop if self.shape(cx) == Shape::Mini => {
                return self.parts.shapes.update(cx, |shapes, cx| shapes.toggle_on_top(window, cx));
            }
            Shortcut::OnTop => return,
            Shortcut::Search => return self.search.update(cx, |search, cx| search.focus(window, cx)),
            Shortcut::SelectAll => {
                let select_all = self.open_page(cx).select_all.clone();
                return select_all(cx);
            }
            // A page that has the whole window has no other way out but its own button.
            Shortcut::Unselect if self.parts.navigation.read(cx).is_spread() => {
                return self.parts.navigation.update(cx, |navigation, cx| navigation.spread(false, cx));
            }
            Shortcut::Unselect => return self.parts.selection.update(cx, Selection::clear),
        };
        self.deck.read(cx).press(press);
    }

    /// Changes the speed by this much, or back to the usual one, and says so.
    fn change_speed(&mut self, by: Option<f64>, cx: &mut Context<Self>) {
        let rate = self.deck.update(cx, |deck, cx| deck.set_rate(by.map_or(1.0, |by| deck.bar().rate + by), cx));
        let words = cx.global::<Words>();
        let text = match by {
            Some(_) => {
                words.with("notifications.playbackRateChanged", &Options::new().with("val", Value::Number(rate)))
            }
            None => words.t("notifications.playbackRateReset"),
        };
        self.notices.update(cx, |board, cx| board.show(Notice::new("playbackRate", text).icon("avg_pace"), cx));
    }

    fn change_theme(&mut self, cx: &mut Context<Self>) {
        let appearance = match self.look.read(cx).appearance() {
            Appearance::Light => Appearance::Dark,
            Appearance::Dark => Appearance::Light,
        };
        self.parts.choose_theme(appearance, false, cx);
    }

    fn shape(&self, cx: &App) -> Shape {
        self.parts.shapes.read(cx).shape()
    }

    pub fn parts(&self) -> &Parts {
        &self.parts
    }

    pub fn games(&self) -> &Entity<Games> {
        &self.games
    }

    pub fn shapes(&self) -> &Entity<Shapes> {
        &self.parts.shapes
    }

    pub fn deck(&self) -> &Entity<Deck> {
        &self.deck
    }

    /// Writes into the title bar's search field as typing does: the benchmark's search (bench.rs).
    pub fn search_for(shell: &Entity<Self>, words: &str, window: &mut Window, cx: &mut App) {
        let search = shell.read(cx).search.clone();
        search.update(cx, |field, cx| field.write(words, window, cx));
    }

    pub fn navigation(&self) -> &Entity<Navigation> {
        &self.navigation
    }

    pub fn update_card(&self) -> &Entity<UpdateCard> {
        &self.update
    }

    pub fn notices(&self) -> &Entity<NoticeBoard> {
        &self.notices
    }

    pub fn look(&self) -> &Entity<Look> {
        &self.look
    }

    /// Lets go of the pages that show what was picked for another day, so they open anew with
    /// today's. Only as the user comes to a page or back to the window: what they look at stays as
    /// it is past midnight. Whether there were any.
    fn turn_day(&mut self) -> bool {
        let (today, before) = (nemora_shell::clock::local_day(), self.pages.len());
        self.pages.retain(|(.., page)| !page.is_of_another_day(&today));
        self.pages.len() < before
    }

    /// The page that is open: the one kept with its stop, or a new one. Pages the way no longer
    /// leads to are let go, and of many those not shown for the longest.
    fn open_page(&mut self, cx: &mut Context<Self>) -> &Opened {
        let navigation = self.navigation.read(cx);
        let (stop, page) = (navigation.stop(), navigation.page().clone());
        let stops: Vec<u64> = navigation.stops().collect();
        // A search goes on at its stop with other words.
        let is_same = |kept: &Page| std::mem::discriminant(kept) == std::mem::discriminant(&page);
        let kept = self.pages.iter().position(|(at, kept, _)| *at == stop && is_same(kept));
        let opened = match kept {
            Some(at) => self.pages.remove(at).2,
            None => pages::open(&page, &self.parts, cx),
        };
        self.pages.retain(|(at, ..)| *at != stop && stops.contains(at));
        if self.pages.len() >= PAGES_KEPT {
            self.pages.remove(0);
        }
        self.pages.push((stop, page, opened));
        &self.pages[self.pages.len() - 1].2
    }

    /// `Body.tsx`: a panel set into the frame. Only its corner under the title bar is rounded; the
    /// others meet the window's edge or the player.
    fn page(&mut self, t: &Tokens, cx: &mut Context<Self>) -> Div {
        let page = self.open_page(cx).view.clone();
        let navigation = self.navigation.read(cx);
        let name = ElementId::from(("page", navigation.stop()));
        let rises = if navigation.page().rises() { motion::rising() } else { motion::NOTHING };
        let page = passing("page-rises", Some((name.clone(), page)), rises);
        let page =
            passing("page-turns", Some((name, div().size_full().child(page))), motion::turning(navigation.step()));
        // The page's ground and its light are the window's: only what is on it comes and goes.
        let (comes, goes) = (Timing::new(motion::MEDIUM, Curve::Out), Timing::new(motion::SHORT, Curve::Out));
        let page = landing("page", "page", page).timing(comes, goes);
        div()
            .relative()
            .flex_1()
            .min_w_0()
            .h_full()
            .bg(t.canvas)
            .rounded_tl(css(16.0))
            .overflow_hidden()
            .child(self.light.draw())
            .child(page)
    }
}

/// `element` standing at `place`, which is also where GPUI keeps it while it is reused
/// (third_party/gpui/NEMORA.md, F33): one style for both, so the two never part.
pub(crate) fn placed<E: Styled>(mut element: E, place: &StyleRefinement) -> E {
    element.style().refine(place);
    element
}

/// Nothing moves when the user prefers so here, or else as Windows says.
/// The version of the reference (`other/shots.tsx`).
fn sample_version() -> NewVersion {
    let notes = [
        "## New",
        "- Folders you can pin to the sidebar",
        "- Lyrics in the mini player",
        "- Smart Shuffle learns from the songs you replay",
        "## Fixed",
        "- The seek bar no longer jumps after a track change",
    ];
    NewVersion {
        version: "3.1.0".to_owned(),
        current: "3.0.0".to_owned(),
        notes: notes.join("\n"),
        released_at: parse_iso_ms("2026-12-01T12:00:00.000Z"),
    }
}

/// The stage of the reference's update card by its name (`update <name>`).
pub fn update_stage(name: &str) -> Option<Stage> {
    const MB: f64 = 1024.0 * 1024.0;
    match name {
        "offer" => Some(Stage::Offered),
        "downloading" => Some(Stage::Downloading { done: (19.4 * MB) as u64, total: Some((48.8 * MB) as u64) }),
        "installing" => Some(Stage::Installing),
        _ => None,
    }
}

fn show_stillness(is_still: bool, cx: &mut App) {
    let preference = if is_still { ReduceMotionPreference::Reduce } else { ReduceMotionPreference::System };
    set_reduce_motion_preference(preference, cx);
}

impl Render for Shell {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = cx.global::<Tokens>().clone();
        // Into the full-screen player and out of it the cover travels; not with the mini player,
        // whose window is another one.
        let shape = self.shape(cx);
        if matches!((self.shown, shape), (Shape::Normal, Shape::Full) | (Shape::Full, Shape::Normal)) {
            motion::depart(window, cx);
        }
        self.shown = shape;
        // Another page: a cover travels into its hero header.
        let stop = self.navigation.read(cx).stop();
        if self.stop.is_some_and(|shown| shown != stop) {
            motion::turn_page(window, cx);
        }
        self.stop = Some(stop);
        let queue_flight = motion::queue_flight(window, cx);
        let sidebar_box = sidebar::outer_box(window);
        let window = div()
            .relative()
            .size_full()
            .map(|this| fonts::sans(this, cx))
            .text_color(t.ink)
            // A press beside everything that takes the focus takes it off what has it.
            // Before any part hears it, whether or not it lets it go on.
            .capture_any_mouse_down(cx.listener(|shell, _, _, _| shell.is_mouse_focus = true))
            .on_mouse_down(MouseButton::Left, |_, window, cx| {
                if !window.default_prevented() {
                    window.blur(cx);
                }
            })
            .on_drag_move(|event: &DragMoveEvent<Dragged>, window, cx| drag::follow(event, window, cx))
            .on_drag_move(file_drop::refuse_own);
        if self.shape(cx) == Shape::Mini {
            // No room for the dialogs and the notices: those wait for the window.
            return window.child(self.mini_player.clone()).child(self.menus.clone()).child(self.tips.clone());
        }
        let window = window.flex().flex_col();
        let window = match self.shape(cx) {
            Shape::Full => {
                let place = div().absolute().inset_0().child(self.full_screen.clone());
                let controls = self.ambient.read(cx).controls(cx);
                let title_bar =
                    landing("title-bar", "title-bar", self.title_bar.clone().cached(title_bar::outer_box()));
                let title_bar = div().flex_none().opacity(controls).child(title_bar);
                window.child(place).child(title_bar).child(self.notices.clone()).child(motion::flights())
            }
            _ if self.parts.navigation.read(cx).is_spread() => {
                let page = self.open_page(cx).view.clone();
                window.bg(t.canvas).child(div().size_full().child(page)).child(self.notices.clone())
            }
            _ => {
                let page = self.page(&t, cx);
                window
                    .bg(t.chrome)
                    .child(landing("title-bar", "title-bar", self.title_bar.clone().cached(title_bar::outer_box())))
                    .child(
                        div()
                            .flex_1()
                            .min_h_0()
                            .flex()
                            .child(landing("sidebar", "sidebar", self.sidebar.clone().cached(sidebar_box)))
                            .child(page)
                            .child(self.notices.clone()),
                    )
                    .child(landing("player-bar", "player-bar", self.player_bar.clone().cached(player_bar::outer_box())))
                    .child(self.update.clone())
                    .child(motion::flights())
                    .child(queue_flight)
            }
        };
        // Files from Explorer: over the pages and the player, under the dialogs that a drop opens.
        let parts = self.parts.clone();
        let window = window
            .on_drop(move |paths: &ExternalPaths, window, cx| file_drop::dropped(paths, &parts, window, cx))
            .child(file_drop::overlay(&t));
        window.child(self.games.clone()).child(self.prompts.clone()).child(self.menus.clone()).child(self.tips.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::{Size, css, px};

    /// As measured in the web view of 3.0.5: `(max-width: 1023px)` holds up to 971 px of the window.
    #[test]
    fn the_breakpoints_count_the_zoom_of_the_page() {
        let size = |width| Size::in_window(px(width));
        assert!(!size(1023.0).is_narrow() && !size(972.0).is_narrow() && size(971.0).is_narrow());
        assert!(!size(1216.0).is_medium() && size(1215.0).is_medium());
        assert!(!size(856.0).is_tight() && size(855.0).is_tight());
        assert!(!size(761.0).is_small() && size(760.0).is_small());
        assert_eq!(size(1023.0).page(), px(1023.0) - css(216.0));
        assert_eq!(size(900.0).page(), px(900.0) - css(72.0));
    }
}
