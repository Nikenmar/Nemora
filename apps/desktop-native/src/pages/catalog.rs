//! The pages of all the artists, albums, genres and playlists (`ArtistPage.tsx`, `AlbumsPage.tsx`,
//! `GenresPage.tsx`, `PlaylistsPage.tsx`).

use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use nemora_app::events::Batch;

use super::PageView;
use crate::cards::Cards;
use crate::css::{css, tw};
use crate::data::Mosaic;
use crate::games::Games;
use crate::layers::{Menu, MenuItem, Menus, Prompts};
use crate::motion;
use crate::parts::Parts;
use crate::playlists;
use crate::primitives::scrollbar::Scroller;
use crate::primitives::{Button, Dropdown, EmptyState, TitleContainer, Variant};
use crate::prompts::{name_playlist, spotify_import};
use crate::selection::Kind;
use crate::shelf::{self, Changed};
use crate::things::{self, Thing};
use crate::words::Words;

const EVERYTHING: &str = "notSelected";
const FAVORITES: &str = "favorites";
const SORTS: [&str; 4] = ["aToZ", "zToA", "noOfSongsDescending", "noOfSongsAscending"];
const LOVED: [&str; 2] = ["mostLovedDescending", "mostLovedAscending"];

pub struct CatalogPage {
    parts: Parts,
    kind: Kind,
    cards: Entity<Cards>,
    /// Of the artists.
    filter: &'static str,
    /// The order, by the view's name.
    sort: String,
    /// The library has changed since it was read.
    is_stale: bool,
    is_read: bool,
    reading: Task<()>,
    /// How the playlists are shown, if by their songs' covers.
    mosaics: Option<Mosaic>,
    /// A playlist's file being chosen and read.
    importing: Option<Task<()>>,
    scroll: Scroller,
}

impl CatalogPage {
    pub fn new(kind: Kind, parts: &Parts, cx: &mut Context<Self>) -> Self {
        cx.subscribe(&parts.shelf, move |page, _, Changed(batch), cx| {
            if is_changed(kind, batch) {
                page.is_stale = true;
                cx.notify();
            }
        })
        .detach();
        cx.observe(&parts.selection, |_, _, cx| cx.notify()).detach();
        if kind == Kind::Playlists {
            cx.observe(&parts.pins, |page, _, cx| {
                page.is_stale = true;
                cx.notify();
            })
            .detach();
        }
        Self {
            kind,
            cards: cx.new(|cx| Cards::new(parts, kind, cx)),
            filter: EVERYTHING,
            sort: parts.sort(sort_name(kind), "aToZ", cx),
            is_stale: true,
            is_read: false,
            reading: Task::ready(()),
            mosaics: None,
            importing: None,
            scroll: Scroller::default(),
            parts: parts.clone(),
        }
    }

    /// Reads them again; those on screen stay there until then.
    fn read(&mut self, cx: &mut Context<Self>) {
        self.is_stale = false;
        let (kind, is_liked, sort) = (self.kind, self.filter == FAVORITES, self.sort.clone());
        let mosaics = self.mosaics;
        let is_first = !self.is_read;
        let shelf = self.parts.shelf.clone();
        self.reading = shelf::ask(
            self,
            &shelf,
            cx,
            move |reader| {
                if is_first && kind == Kind::Playlists {
                    reader.begin_day();
                }
                let mut things = things::all(reader, kind, &sort)?;
                things.retain(|thing| !is_liked || thing.is_liked);
                if kind == Kind::Playlists {
                    // A pinned one stands where the user put it.
                    things.sort_by_key(is_apart);
                }
                if let Some(order) = mosaics {
                    things::lay_mosaics(reader, &mut things, order)?;
                }
                Ok(things)
            },
            |page, things, cx| {
                match things {
                    Ok(things) => {
                        let first = things.iter().take_while(|thing| !is_apart(thing)).count();
                        let title = cx.global::<Words>().t("playlistsPage.system");
                        let is_split = page.kind == Kind::Playlists;
                        page.cards.update(cx, |cards, cx| {
                            if is_split {
                                cards.set_apart(first, title);
                            }
                            cards.show(things, cx);
                        });
                    }
                    Err(error) => log::warn!("the {}s: {error}", page.kind.noun()),
                }
                page.is_read = true;
                cx.notify();
            },
        );
    }

    /// Reads another list in place of this one, from its top.
    fn turn(&mut self, cx: &mut Context<Self>) {
        self.scroll.to_top();
        self.is_stale = true;
        cx.notify();
    }

    fn import(&mut self, cx: &mut Context<Self>) {
        let done = playlists::import(&self.parts, cx);
        self.importing = Some(cx.spawn(async move |page, cx| {
            done.await;
            let _ = page.update(cx, |page, cx| {
                page.importing = None;
                cx.notify();
            });
        }));
        cx.notify();
    }

    /// Of the page of the playlists, over its empty room.
    fn show_menu(&mut self, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let (words, parts, page) = (cx.global::<Words>(), self.parts.clone(), cx.weak_entity());
        let create =
            MenuItem::new(words.t("playlistsPage.createNewPlaylist"), move |window, cx| add(&parts, window, cx));
        let import = MenuItem::new(words.t("playlistsPage.importPlaylist"), move |_, cx| {
            let _ = page.update(cx, |page, cx| page.import(cx));
        });
        let parts = self.parts.clone();
        let spotify = MenuItem::new(words.t("spotifyImport.title"), move |window, cx| {
            import_from_spotify(&parts, window, cx);
        });
        let menu = Menu::new().item(create.icon("add")).item(import.icon("publish")).item(spotify.icon("link"));
        Menus::show(menu, at, window, cx);
    }

    fn header(&self, cx: &mut Context<Self>) -> TitleContainer {
        let words = cx.global::<Words>();
        let (kind, noun) = (self.kind, self.kind.noun());
        let selection = self.parts.selection.read(cx);
        let (chosen, is_choosing) = (selection.ids(kind).len(), selection.is_on(kind));
        let count = self.cards.read(cx).things().len();
        let page = cx.weak_entity();
        let header = TitleContainer::new(words.t(&format!("common.{noun}_other")));
        let header = match chosen {
            0 => header.meta(words.count(&format!("common.{noun}WithCount"), count)),
            chosen => header.chosen(words.count("common.selectionWithCount", chosen)),
        };
        let select_key = if is_choosing { "common.unselectAll" } else { "common.select" };
        let select = Button::new("catalog-select")
            .icon(if is_choosing { "remove_done" } else { "checklist" })
            .on_click(cx.listener(move |page, _, _, cx| {
                page.parts.selection.update(cx, |selection, cx| selection.toggle_mode(kind, cx));
            }));
        let mut header = if kind == Kind::Playlists {
            let add = Button::new("playlist-add")
                .label(words.t("playlistsPage.addPlaylist"))
                .icon("add")
                .variant(Variant::Primary)
                .on_click(cx.listener(|page, _, window, cx| add(&page.parts, window, cx)));
            let import = Button::new("playlist-import")
                .label(words.t("playlistsPage.importPlaylist"))
                .icon("publish")
                .pending(true)
                .disabled(self.importing.is_some())
                .on_click(cx.listener(|page, _, _, cx| page.import(cx)));
            let spotify = Button::new("playlist-spotify")
                .label(words.t("spotifyImport.button"))
                .icon("link")
                .on_click(cx.listener(|page, _, window, cx| import_from_spotify(&page.parts, window, cx)));
            let select = select.active(is_choosing).tooltip(words.t(select_key));
            header.button(add).button(select).button(import).button(spotify)
        } else {
            header.button(select.label(words.t(select_key)))
        };
        header = header.dropdowns_after(if kind == Kind::Artists { 2.0 } else { 4.0 });
        if kind == Kind::Artists {
            let filters = [EVERYTHING, FAVORITES].map(|id| (words.t(&format!("filterTypes.{id}")), id)).to_vec();
            let filter = words.t(&format!("filterTypes.{}", self.filter));
            let page = page.clone();
            header = header.dropdown(
                Dropdown::new("catalog-filter", "filter_list", filter).tooltip(words.t("common.filterBy")).choices(
                    filters,
                    self.filter,
                    move |filter, _, cx| {
                        let _ = page.update(cx, |page, cx| {
                            page.filter = filter;
                            page.turn(cx);
                        });
                    },
                ),
            );
        }
        let sorts = SORTS.iter().chain(LOVED.iter().filter(|_| kind == Kind::Artists));
        let sorts = sorts.map(|id| (words.t(&format!("sortTypes.{id}")), *id)).collect();
        let sort = words.t(&format!("sortTypes.{}", self.sort));
        if kind == Kind::Artists {
            let resolve = Button::new("resolve-conflicts").label(words.t("artistConflicts.open")).icon("call_merge");
            header = header.last(resolve.on_click(|_, window, cx| Games::resolve_conflicts(window, cx)));
        }
        header.dropdown(Dropdown::new("catalog-sort", "swap_vert", sort).tooltip(words.t("common.sortBy")).choices(
            sorts,
            &self.sort,
            move |sort, _, cx| {
                let _ = page.update(cx, |page, cx| {
                    page.sort = sort.to_owned();
                    page.parts.set_sort(sort_name(kind), sort, cx);
                    page.turn(cx);
                });
            },
        ))
    }
}

/// Opens the dialog for a new playlist.
fn add(parts: &Parts, window: &mut Window, cx: &mut App) {
    let prompt = name_playlist::new(parts, window, cx);
    Prompts::show(prompt, window, cx);
}

fn import_from_spotify(parts: &Parts, window: &mut Window, cx: &mut App) {
    let prompt = spotify_import::new(parts, window, cx);
    Prompts::show(prompt, window, cx);
}

/// The order's name among `sortingStates`.
fn sort_name(kind: Kind) -> &'static str {
    match kind {
        Kind::Artists => "artistsPage",
        Kind::Genres => "genresPage",
        Kind::Playlists => "playlistsPage",
        _ => "albumsPage",
    }
}

/// Whether it is a playlist of the application's own, which stand below the user's.
fn is_apart(playlist: &Thing) -> bool {
    things::is_system(&playlist.id) && !playlist.is_pinned
}

fn is_changed(kind: Kind, batch: &Batch) -> bool {
    match kind {
        Kind::Artists => batch.artists,
        Kind::Genres => batch.genres,
        Kind::Playlists => batch.refreshes_playlists(),
        _ => batch.albums,
    }
}

impl PageView for CatalogPage {
    fn select_all(&mut self, cx: &mut Context<Self>) {
        self.cards.update(cx, |cards, cx| cards.select_all(cx));
    }
}

impl Render for CatalogPage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.kind == Kind::Playlists {
            let mosaics = self.parts.deck.read(cx).bar().preferences.mosaics;
            self.is_stale |= mosaics != self.mosaics;
            self.mosaics = mosaics;
        }
        if self.is_stale {
            self.read(cx);
        }
        let is_empty = self.cards.read(cx).things().is_empty();
        let page = div().flex().flex_col().size_full().pl(css(26.0)).pr(tw(4.0)).pt(tw(5.0));
        let page = page.when(self.kind == Kind::Playlists, |page| {
            page.on_mouse_down(
                MouseButton::Right,
                cx.listener(|page, event: &MouseDownEvent, window, cx| page.show_menu(event.position, window, cx)),
            )
        });
        // There are always the three the application keeps.
        if is_empty && self.filter == EVERYTHING && self.kind != Kind::Playlists {
            let (icon, key) = match self.kind {
                Kind::Artists => ("group", "artistsPage.empty"),
                Kind::Genres => ("category", "genresPage.empty"),
                _ => ("album", "albumsPage.empty"),
            };
            let words = cx.global::<Words>().t(key);
            return page.justify_center().when(self.is_read, |page| page.child(EmptyState::new(icon, words)));
        }
        let cards = div().pb(tw(8.0)).child(self.cards.clone());
        let body = div().flex_1().min_h_0().mt(tw(5.0)).child(self.scroll.show("catalog-scroll", cards, cx));
        page.child(self.header(cx).settled(motion::settled(self.scroll.handle(), cx))).child(body)
    }
}
