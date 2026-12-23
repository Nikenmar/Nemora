//! The page a tierlist is arranged on (`TierlistEditorPage.tsx`): its tiers with their songs, and
//! below them the pool of those that wait for a place.

use std::cell::Cell;
use std::collections::HashMap;
use std::ops::Range;
use std::path::Path;
use std::rc::Rc;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use gpui_kit::base::input::InputState;
use gpui_kit::*;
use nemora_app::notices::Notice;
use nemora_app::sound::song_of;
use nemora_app::tierlist::{Board, Place, Tierlist, Way};
use nemora_shell::native::Native;
use nemora_shell::{Host, commands, duels};

use self::card::Caption;
use self::export::Sheet;
use super::PageView;
use crate::css::ZOOM;
use crate::layers::{Menu, MenuItem, Menus, Prompts};
use crate::navigation::Page;
use crate::parts::Parts;
use crate::player::{Press, Source};
use crate::playlists::notice;
use crate::primitives::scrollbar::Scroller;
use crate::primitives::windowed::Spot;
use crate::prompts::{delete_songs, tier_sources};
use crate::shelf::{self, Changed};
use crate::tierlists::{self, Stuff};
use crate::words::Words;

mod card;
mod export;
mod view;

/// How long nothing changes before it is written.
const SAVE_AFTER: Duration = Duration::from_millis(400);

/// How many cards before and after those in view have their covers ready on a board too large for all
/// of them.
const AROUND: usize = 100;

/// The width and height in device pixels that the covers of this page are drawn at in the window.
pub(super) fn cover_size(window: &Window) -> (u32, u32) {
    card::cover_size(ZOOM, window.scale_factor())
}

/// A card of this page on its way to another place.
struct Held;

/// Where a tier or the pool was drawn last.
#[derive(Clone, Default)]
struct Zone {
    bounds: Rc<Cell<Bounds<Pixels>>>,
    /// Of its cards.
    spot: Rc<Cell<Spot>>,
}

/// What a card has from one frame to the next, by its song: the board is drawn anew every frame it is
/// scrolled.
struct Card {
    handle: FocusHandle,
    song: SharedString,
    /// The ids of the card, its button and its tooltip.
    id: ElementId,
    play: ElementId,
    tip: ElementId,
    /// Until the songs or what is written on the cards change.
    caption: Option<Caption>,
}

/// What is to be read again.
#[derive(Clone, Copy, PartialEq)]
enum Stale {
    No,
    /// The songs it is made of.
    Stuff,
    /// It and them.
    All,
}

pub struct TierlistPage {
    id: String,
    parts: Parts,
    /// None until it is read, and when it is gone.
    list: Option<Tierlist>,
    stuff: Rc<Stuff>,
    board: Board,
    /// The song of the card that is being dragged, and the board as it would be if it were let go now.
    carried: Option<(String, Board)>,
    /// A click on a card keeps its song out of Smart Shuffle, or lets it back in.
    is_excluding: bool,
    names: HashMap<String, Entity<InputState>>,
    cards: HashMap<String, Card>,
    /// The song whose card the keyboard went to, until it is in view.
    to_reveal: Rc<Cell<bool>>,
    focused: Option<String>,
    zones: Vec<Zone>,
    /// The size the covers of all the cards have been asked for at, until the cards change.
    asked: Option<(u32, u32)>,
    /// Whether they were too many to be ready all at once.
    is_large: bool,
    /// The song that was in the player when the page was drawn last, and whether it was heard.
    heard: Option<(String, bool)>,
    /// The tiers, for the width of their picture.
    tiers: Rc<Cell<Bounds<Pixels>>>,
    scroll: Scroller,
    stale: Stale,
    /// How often the user has changed it, and which of these states is in the library. What is read
    /// is not shown over a change that is not there yet.
    edits: u64,
    kept: u64,
    /// The newest state written so far: one that comes later must not undo it.
    written: Arc<Mutex<u64>>,
    reading: Task<()>,
    saving: Task<()>,
}

impl TierlistPage {
    pub fn new(id: &str, parts: &Parts, cx: &mut Context<Self>) -> Self {
        cx.subscribe(&parts.shelf, |page, _, Changed(batch), cx| {
            if tierlists::is_changed(batch) {
                page.stale = Stale::All;
            } else if tierlists::is_stuff_changed(batch) && page.stale == Stale::No {
                page.stale = Stale::Stuff;
            }
            cx.notify();
        })
        .detach();
        // The player says something several times a second, and all the cards know of it is this.
        cx.observe(&parts.deck, |page, _, cx| {
            if page.heard != page.current(cx) {
                cx.notify();
            }
        })
        .detach();
        cx.on_release(|page, cx| {
            if let Some(write) = page.write(cx) {
                write.detach();
            }
        })
        .detach();
        cx.on_app_quit(|page, cx| {
            let write = page.write(cx);
            async move {
                if let Some(write) = write {
                    let _ = write.await;
                }
            }
        })
        .detach();
        Self {
            id: id.to_owned(),
            parts: parts.clone(),
            list: None,
            stuff: Rc::default(),
            board: Board::default(),
            carried: None,
            is_excluding: false,
            names: HashMap::new(),
            cards: HashMap::new(),
            to_reveal: Rc::default(),
            focused: None,
            zones: Vec::new(),
            asked: None,
            is_large: false,
            heard: None,
            tiers: Rc::default(),
            scroll: Scroller::default(),
            stale: Stale::All,
            edits: 0,
            kept: 0,
            written: Arc::default(),
            reading: Task::ready(()),
            saving: Task::ready(()),
        }
    }

    /// Reads what is stale, once every change of the user is in the library.
    fn read(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let own = match (self.stale, &self.list) {
            (Stale::No, _) => return,
            (Stale::Stuff, Some(list)) => Some(list.clone()),
            _ if self.edits != self.kept => return,
            _ => None,
        };
        self.stale = Stale::No;
        let (id, edits, shelf) = (self.id.clone(), self.edits, self.parts.shelf.clone());
        let is_own = own.is_some();
        let window = window.window_handle();
        self.reading = shelf::ask(
            self,
            &shelf,
            cx,
            move |reader| {
                let list = match own {
                    Some(list) => Some(list),
                    None => tierlists::by_id(reader, &id)?,
                };
                let stuff = list.as_ref().map(|list| tierlists::stuff(reader, list)).transpose()?;
                Ok(list.zip(stuff))
            },
            move |page, read, cx| {
                let (list, stuff) = match read {
                    Ok(Some(read)) => read,
                    Ok(None) => {
                        page.list = None;
                        return cx.notify();
                    }
                    // What cannot be read changes nothing: an empty board must never be kept.
                    Err(error) => return log::warn!("the tierlist: {error}"),
                };
                page.stuff = Rc::new(stuff);
                if is_own || page.edits != edits {
                    // The user has changed it meanwhile: only its songs are new.
                    if !is_own {
                        page.stale = Stale::All;
                    }
                } else if page.list.as_ref() != Some(&list) {
                    page.board = Board::new(&list, &page.stuff.source);
                    let names = list.tiers.iter().map(|tier| (tier.id.clone(), tier.name.clone())).collect();
                    page.list = Some(list);
                    // The fields are the window's, and this may be while it is drawn.
                    let this = cx.weak_entity();
                    cx.defer(move |cx| {
                        let _ = window.update(cx, |_, window, cx| {
                            let _ = this.update(cx, |page, cx| page.rename(names, window, cx));
                        });
                    });
                }
                page.follow_list(cx);
            },
        );
    }

    /// Shows these names in the fields of the tiers.
    fn rename(&mut self, names: Vec<(String, String)>, window: &mut Window, cx: &mut Context<Self>) {
        for (tier, name) in names {
            let Some(input) = self.names.get(&tier).filter(|input| input.read(cx).value() != name) else { continue };
            input.clone().update(cx, |input, cx| input.set_value(name, window, cx));
        }
    }

    /// Lays the board out for the tiers and the songs there are now, and keeps it if that has changed it.
    fn follow_list(&mut self, cx: &mut Context<Self>) {
        self.asked = None;
        self.cards.values_mut().for_each(|card| card.caption = None);
        let Some(list) = &mut self.list else { return };
        self.board.follow(list, &self.stuff.source);
        if let Some((_, board)) = &mut self.carried {
            board.follow(list, &self.stuff.source);
        }
        if self.board.save_to(list) {
            self.keep(cx);
        }
        cx.notify();
    }

    /// Changes the tierlist by `change`, and writes it.
    fn change(&mut self, cx: &mut Context<Self>, change: impl FnOnce(&mut Tierlist)) {
        let Some(list) = &mut self.list else { return };
        change(list);
        self.keep(cx);
        self.follow_list(cx);
    }

    /// Writes the tierlist once nothing has changed for a while.
    fn keep(&mut self, cx: &mut Context<Self>) {
        self.edits += 1;
        self.saving = cx.spawn(async move |page, cx| {
            cx.background_executor().timer(SAVE_AFTER).await;
            let _ = page.update(cx, |page, cx| {
                let Some(write) = page.write(cx) else { return };
                let edits = page.edits;
                // It is done whatever the user changes after it.
                cx.spawn(async move |page, cx| {
                    let written = write.await;
                    let _ = page.update(cx, |page, cx| match written {
                        Ok(()) => {
                            page.kept = page.kept.max(edits);
                            cx.notify();
                        }
                        Err(_) => {
                            let said = cx.global::<Words>().t("tierlistsPage.saveError");
                            page.parts.tell(notice("tierlistNotSaved", said), cx);
                        }
                    });
                })
                .detach();
            });
        });
    }

    /// Begins to write what the library does not have.
    fn write(&mut self, cx: &App) -> Option<Task<Result<(), String>>> {
        let (list, number) = (self.list.as_ref()?, self.edits);
        if number == self.kept {
            return None;
        }
        let live = self.parts.live(cx)?;
        let doc = serde_json::to_value(list).inspect_err(|error| log::warn!("a tierlist: {error}")).ok()?;
        let newest = self.written.clone();
        Some(live.work("save a tierlist", cx, move |host: &Native| {
            let mut newest = newest.lock().unwrap_or_else(|broken| broken.into_inner());
            if *newest >= number {
                return Ok(());
            }
            let saved = duels::tierlist_save(host.clone(), host.app(), doc)?;
            if !saved.success {
                return Err(saved.message.unwrap_or_default());
            }
            *newest = number;
            Ok(())
        }))
    }

    /// The board as it is drawn: with the dragged card where it would come to stand.
    fn shown(&self) -> &Board {
        self.carried.as_ref().map_or(&self.board, |(_, board)| board)
    }

    /// Takes a change of the board.
    fn moved(&mut self, cx: &mut Context<Self>) {
        if self.list.as_mut().is_some_and(|list| self.board.save_to(list)) {
            self.keep(cx);
        }
        cx.notify();
    }

    /// Moves the carried card to where the mouse is.
    fn follow_mouse(&mut self, window: &Window) {
        let Some((song, board)) = &mut self.carried else { return };
        let mouse = window.mouse_position();
        if !self.scroll.handle().bounds().contains(&mouse) {
            return;
        }
        let over = |zone: &Zone| zone.bounds.get().contains(&mouse);
        let (Some(list), Some(from)) = (self.zones.iter().position(over), board.find(song)) else { return };
        let spot = self.zones[list].spot.get();
        let mut at = spot.at(mouse);
        // One that comes from elsewhere can be put after the last one.
        if from.list != list && at + 1 == board.items(list).len() && mouse.x > spot.of(at).right() {
            at += 1;
        }
        if from != (Place { list, at }) {
            board.put(song, Place { list, at });
        }
    }

    /// The card stays where it was last.
    fn put_down(&mut self, window: &Window, cx: &mut Context<Self>) {
        self.follow_mouse(window);
        if let Some((_, board)) = self.carried.take() {
            self.board = board;
            self.moved(cx);
        }
    }

    /// The id the player knows the song by.
    fn played(&self, song: &str) -> Option<String> {
        self.stuff.songs.get(song).filter(|song| !song.is_blocked).map(|song| song.id.to_string())
    }

    /// Plays a song with the whole tierlist after it, the best first; the one that plays stops.
    fn play(&self, song: &str, cx: &App) {
        let deck = self.parts.deck.read(cx);
        if self.current(cx).is_some_and(|(current, _)| current == song) {
            return deck.press(Press::PlayPause);
        }
        let list = self.board.queue().iter().filter_map(|song| self.played(song)).collect();
        let song = self.stuff.songs.get(song).map_or_else(|| song.to_owned(), |song| song.id.to_string());
        deck.press(Press::Song { list, song, from: Source::SONGS });
    }

    /// The song in the player, and whether it is heard.
    fn current(&self, cx: &App) -> Option<(String, bool)> {
        let bar = self.parts.deck.read(cx).bar();
        bar.song.as_ref().map(|song| (song_of(&song.id).to_owned(), bar.is_playing))
    }

    /// Has the covers of all the cards made before they are scrolled to.
    fn ask_ahead(&mut self, window: &Window) {
        let size = cover_size(window);
        if self.asked == Some(size) {
            return;
        }
        self.asked = Some(size);
        self.is_large = !self.parts.covers.ahead(self.covers(0..usize::MAX), size);
    }

    /// The same for the cards near these of a tier, on a board that is too large for all of them.
    fn ask_around(&self, list: usize, cards: &Range<usize>, window: &Window) {
        if !self.is_large || cards.is_empty() {
            return;
        }
        let before: usize = (0..list).map(|list| self.shown().items(list).len()).sum();
        let around = (before + cards.start).saturating_sub(AROUND)..before + cards.end + AROUND;
        self.parts.covers.ahead(self.covers(around), cover_size(window));
    }

    /// The covers of these cards of the board, counted from the first of the best tier.
    fn covers(&self, cards: Range<usize>) -> impl Iterator<Item = &Path> {
        let board = self.shown();
        let songs = (0..=board.pool()).flat_map(|list| board.items(list));
        let songs = songs.skip(cards.start).take(cards.len());
        songs.filter_map(|song| self.stuff.songs.get(song)?.cover.as_deref())
    }

    /// The keyboard goes to the card of this song, which comes into view.
    fn focus_card(&mut self, song: &str, window: &mut Window, cx: &mut Context<Self>) {
        let handle = self.kept(song, cx).handle.clone();
        window.focus(&handle, cx);
        self.focused = Some(song.to_owned());
        self.to_reveal.set(true);
        cx.notify();
    }

    /// What the card of this song has from one frame to the next.
    fn kept(&mut self, song: &str, cx: &App) -> &mut Card {
        if !self.cards.contains_key(song) {
            let of = |part: &str| ElementId::Name(format!("{part}-{song}").into());
            let card = Card {
                handle: cx.focus_handle().tab_stop(true),
                song: song.to_owned().into(),
                id: of("tier-card"),
                play: of("tier-play"),
                tip: of("tier-tip"),
                caption: None,
            };
            self.cards.insert(song.to_owned(), card);
        }
        self.cards.get_mut(song).expect("it is there now")
    }

    /// The arrows go from card to card, the digits send the song to a tier, Shift with an arrow moves
    /// it within its own.
    fn on_key(&mut self, song: &str, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let (key, held) = (event.keystroke.key.as_str(), event.keystroke.modifiers);
        if held.alt || held.control || held.platform || self.carried.is_some() {
            return;
        }
        let way = match key {
            "left" => Some(Way::Left),
            "right" => Some(Way::Right),
            "up" => Some(Way::Up),
            "down" => Some(Way::Down),
            _ => None,
        };
        let digit = key.parse::<usize>().ok().filter(|_| key.len() == 1 && !held.shift);
        let to = match (way, digit) {
            (Some(way @ (Way::Left | Way::Right)), _) if held.shift => {
                self.board.nudge(song, way == Way::Left);
                self.moved(cx);
                Some(song.to_owned())
            }
            (Some(way), _) => self.board.beside(song, way).map(str::to_owned),
            (None, Some(digit)) => {
                self.board.send(song, digit);
                self.moved(cx);
                Some(song.to_owned())
            }
            _ => return,
        };
        cx.stop_propagation();
        if let Some(to) = to {
            self.focus_card(&to, window, cx);
        }
    }

    fn show_menu(&self, song: &str, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(list), Some(item)) = (&self.list, self.stuff.songs.get(song)) else { return };
        let words = cx.global::<Words>().clone();
        let page = cx.entity();
        let act = |act: fn(&mut Self, &str, &mut Window, &mut Context<Self>)| {
            let (page, song) = (page.clone(), song.to_owned());
            move |window: &mut Window, cx: &mut App| page.update(cx, |page, cx| act(page, &song, window, cx))
        };
        let open = |to: Page| {
            let parts = self.parts.clone();
            move |_: &mut Window, cx: &mut App| parts.open(to.clone(), cx)
        };
        let play = MenuItem::new(words.t("common.play"), act(|page, song, _, cx| page.play(song, cx)));
        let about = MenuItem::new(words.t("common.info"), open(Page::Song { id: item.id.to_string() }));
        let artist = |label: SharedString, name: &SharedString| {
            MenuItem::new(label, open(Page::Artist { id: name.to_string() }))
        };
        let to_artist = words.t("tierlistsPage.goToArtist");
        let artists = match item.artists.as_slice() {
            [] => None,
            [one] => Some(artist(to_artist, one)),
            several => {
                let names = several.iter().map(|name| artist(name.clone(), name));
                Some(MenuItem::submenu(to_artist, names.fold(Menu::new(), Menu::item)))
            }
        };
        let (shuffle, sign) = if list.shuffle_excluded.iter().any(|id| id == song) {
            ("tierlistsPage.includeInShuffle", "auto_fix")
        } else {
            ("tierlistsPage.excludeFromShuffle", "block")
        };
        let turn = act(|page, song, _, cx| page.change(cx, |list| list.turn_exclusion(song)));
        // The song of a source folder comes back with it: only its file can go.
        let is_of_folder = item
            .path
            .as_ref()
            .is_some_and(|path| list.source_folder_paths.iter().any(|folder| path.starts_with(folder)));
        let leave = if is_of_folder {
            let delete = act(|page, song, window, cx| {
                let song = page.stuff.songs.get(song).map_or_else(|| song.to_owned(), |song| song.id.to_string());
                delete_songs::ask(vec![song], &page.parts.clone(), window, cx);
            });
            MenuItem::new(words.t("tierlistsPage.deleteFromSystem"), delete).icon("delete_forever").danger()
        } else {
            MenuItem::new(words.t("tierlistsPage.removeFromTierlist"), act(|page, song, _, cx| page.leave(song, cx)))
                .icon("playlist_remove")
        };
        let menu = Menu::new()
            .item(play.icon("play_arrow"))
            .line()
            .item(about.icon("info"))
            .items(artists.map(|artists| artists.icon("person")))
            .line()
            .item(MenuItem::new(words.t(shuffle), turn).icon(sign))
            .item(leave);
        Menus::show(menu, at, window, cx);
    }

    /// Takes the song out of the playlists the tierlist is made of, and off the board.
    fn leave(&mut self, song: &str, cx: &mut Context<Self>) {
        let Some(list) = &self.list else { return };
        let (playlists, id) = (list.source_playlist_ids.clone(), song.to_owned());
        let leave = move |host: &Native| {
            playlists.into_iter().try_for_each(|playlist| {
                commands::playlist_remove_song(host.clone(), host.app(), playlist, id.clone()).map(|_| ())
            })
        };
        let (page, song) = (cx.weak_entity(), song.to_owned());
        self.parts.work("take a song out of a tierlist", cx, leave, move |left, _, cx| {
            if left.is_ok() {
                let _ = page.update(cx, |page, cx| {
                    page.board.take_away(&song);
                    page.moved(cx);
                });
            }
        });
    }

    fn change_sources(&self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(list) = &self.list else { return };
        let page = cx.weak_entity();
        let prompt = tier_sources::sources(list, &self.parts, cx, move |folders, playlists, _, cx| {
            let _ = page.update(cx, |page, cx| {
                page.change(cx, |list| (list.source_folder_paths, list.source_playlist_ids) = (folders, playlists));
                page.stale = Stale::Stuff;
            });
        });
        Prompts::show(prompt, window, cx);
    }

    fn export(&self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(list) = &self.list else { return };
        let unknown = cx.global::<Words>().t("tierlistsPage.unknownArtist");
        let card = |song: &String| {
            let song = self.stuff.songs.get(song)?;
            Some((Caption::of(song, list.label_mode, &unknown), song.cover.clone()))
        };
        let tiers = list.tiers.iter().enumerate().map(|(at, tier)| export::Tier {
            name: tier.name.clone(),
            cards: Rc::new(self.board.items(at).iter().filter_map(card).collect()),
        });
        let sheet = Sheet { width: f32::from(self.tiers.get().size.width) / ZOOM, tiers: tiers.collect() };
        let saved = export::save(sheet, &list.name, window, cx);
        let parts = self.parts.clone();
        cx.spawn(async move |_, cx| {
            let saved = saved.await;
            cx.update(|cx| {
                let (id, key) = match saved {
                    Ok(false) => return,
                    Ok(true) => ("tierlistExported", "tierlistsPage.exportSuccess"),
                    Err(error) => {
                        log::warn!("the picture of a tierlist: {error:#}");
                        ("tierlistExportFailed", "tierlistsPage.exportError")
                    }
                };
                let mut notice = Notice::new(id, cx.global::<Words>().t(key));
                notice.duration = Some(Duration::from_secs(5));
                parts.tell(notice, cx);
            });
        })
        .detach();
    }
}

impl PageView for TierlistPage {}
