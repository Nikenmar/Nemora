//! `AlbumInfoPage.tsx`, `GenreInfoPage.tsx` and `PlaylistsInfoPage.tsx`: what one of them is, and its
//! songs under that.

use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use nemora_app::events::Batch;
use nemora_i18n::{Options, Value};
use nemora_shell::native::Native;
use nemora_shell::{Host, commands};

use super::{PageView, about};
use crate::cards;
use crate::covers::MosaicSize;
use crate::css::{css, tw};
use crate::data::Mosaic;
use crate::layers::{MenuItem, Prompts};
use crate::online_info::{self, AlbumInfo, Entry};
use crate::parts::Parts;
use crate::playlists::notice;
use crate::primitives::scrollbar::Scroller;
use crate::primitives::{Button, Dropdown, EmptyState, Hero, TitleContainer, Variant, text};
use crate::prompts::{confirm, refresh_rediscover};
use crate::selection::Kind;
use crate::shelf::{self, Changed};
use crate::song_list::{Plays, SongList, artist_of};
use crate::songs::{self, ADDED_ORDER, SongItem};
use crate::theme::Tokens;
use crate::things::{self, Thing};
use crate::words::{SONG_SORT_OPTIONS, Words};

const EVERYTHING: &str = "notSelected";
const FILTERS: [&str; 3] = [EVERYTHING, "blacklistedSongs", "whitelistedSongs"];

pub struct CollectionPage {
    parts: Parts,
    kind: Kind,
    /// As the page was asked for: an album may be named by its title.
    id: String,
    /// None until it is read, and when the library has it no more.
    thing: Option<Thing>,
    list: Entity<SongList>,
    filter: &'static str,
    /// The order, by the view's name.
    sort: String,
    mosaics: Option<Mosaic>,
    /// The library has changed since it was read.
    is_stale: bool,
    is_read: bool,
    reading: Task<()>,
    /// What the internet tells of an album, once it has.
    info: AlbumInfo,
    /// None until it is asked.
    asking: Option<Task<()>>,
    scroll: Scroller,
}

impl CollectionPage {
    pub fn new(kind: Kind, id: &str, parts: &Parts, cx: &mut Context<Self>) -> Self {
        cx.subscribe(&parts.shelf, |page, _, Changed(batch), cx| {
            if page.is_changed(batch) {
                page.is_stale = true;
                cx.notify();
            }
        })
        .detach();
        let sort = match kind {
            Kind::Albums => "trackNoAscending".to_owned(),
            // A playlist is opened in the order the songs are in on their own page.
            Kind::Playlists => parts.sort("songsPage", ADDED_ORDER, cx),
            _ => "aToZ".to_owned(),
        };
        let page = cx.weak_entity();
        let source = kind.source(id);
        let list = cx.new(|cx| {
            let list = SongList::new(parts, Plays::List(source), cx);
            match kind {
                Kind::Albums => list.with_tracks(),
                // The other two are made by the application.
                Kind::Playlists if !matches!(id, "History" | "Rediscover") => {
                    list.extra(move |at, chosen, cx| vec![leave(&page, at, chosen, cx)])
                }
                _ => list,
            }
        });
        if id == "Rediscover" && kind == Kind::Playlists && parts.shelf.update(cx, |shelf, _| shelf.rediscovers()) {
            refresh_rediscover::refresh(None, parts, cx, |_, _, _| {});
        }
        Self {
            parts: parts.clone(),
            kind,
            id: id.to_owned(),
            thing: None,
            list,
            filter: EVERYTHING,
            sort,
            mosaics: None,
            is_stale: true,
            is_read: false,
            reading: Task::ready(()),
            info: AlbumInfo::default(),
            asking: None,
            scroll: Scroller::default(),
        }
    }

    fn is_changed(&self, batch: &Batch) -> bool {
        let own = match self.kind {
            Kind::Playlists => batch.refreshes_playlist(&self.id),
            Kind::Genres => batch.genres,
            _ => batch.albums,
        };
        own || batch.refreshes_songs(&self.sort)
    }

    /// Reads it again; what is on screen stays there until then.
    fn read(&mut self, cx: &mut Context<Self>) {
        self.is_stale = false;
        let (kind, id, filter, sort) = (self.kind, self.id.clone(), self.filter, self.sort.clone());
        let mosaics = self.mosaics;
        let shelf = self.parts.shelf.clone();
        self.reading = shelf::ask(
            self,
            &shelf,
            cx,
            move |reader| {
                let Some(mut thing) = things::by_ids(reader, kind, &[id])?.into_iter().next() else {
                    return Ok(None);
                };
                let ids = things::songs_of(reader, kind, &[thing.id.to_string()])?;
                let songs = songs::arranged(reader, &ids, filter, &sort)?;
                if let Some(order) = mosaics.filter(|_| ids.len() > 1) {
                    thing.mosaic = things::mosaic(reader, ids, order)?;
                }
                Ok(Some((thing, songs)))
            },
            |page, found, cx| {
                page.is_read = true;
                match found {
                    Ok(found) => page.show(found, cx),
                    Err(error) => log::warn!("the {}: {error}", page.kind.noun()),
                }
                cx.notify();
            },
        );
    }

    fn show(&mut self, found: Option<(Thing, Vec<SongItem>)>, cx: &mut Context<Self>) {
        let (thing, songs) = found.unzip();
        let source = thing.as_ref().map(|thing| self.kind.source(&thing.id));
        if let Some(thing) = thing.as_ref().filter(|_| self.kind == Kind::Albums && self.asking.is_none()) {
            self.asking = Some(self.ask(thing, cx));
        }
        self.thing = thing;
        self.list.update(cx, |list, cx| {
            if let Some(source) = source {
                list.play_from(source);
            }
            list.show(songs.unwrap_or_default(), cx);
        });
    }

    /// Asks the internet of the album.
    fn ask(&self, album: &Thing, cx: &mut Context<Self>) -> Task<()> {
        let title = album.title.to_string();
        let artists: Vec<String> = album.artists.iter().map(ToString::to_string).collect();
        let asked = self.parts.live(cx).filter(|_| !title.is_empty()).and_then(|live| {
            live.ask_internet("what is told of an album", cx, move |_| online_info::album(&title, &artists))
        });
        let Some(asked) = asked else { return Task::ready(()) };
        cx.spawn(async move |page, cx| {
            let Ok(info) = asked.await else { return };
            let _ = page.update(cx, |page, cx| {
                page.info = info;
                cx.notify();
            });
        })
    }

    /// The tracks of the album the library does not have, and what is written of it.
    fn online(&self, album: &Thing, cx: &App) -> Option<Div> {
        let words = cx.global::<Words>();
        let songs = self.list.read(cx).songs();
        let missing = online_info::missing(&self.info.tracks, songs.iter().map(|song| song.title.as_ref()));
        // A filter hides songs the library has.
        let missing = if self.filter == EVERYTHING { missing } else { Vec::new() };
        let entries: Vec<_> = missing
            .into_iter()
            .map(|track| {
                let by = track.artist.as_ref().map(|name| {
                    let options = Options::new().with("val", Value::List(vec![name.clone()]));
                    words.unmarked("songInfoPage.byArtists", &options, &["By", "span"])
                });
                let label = format!("{}. {}{}", track.number, track.title, by.unwrap_or_default()).into();
                (label, Entry { name: track.title.clone(), url: track.url.clone() })
            })
            .collect();
        let has_none = entries.is_empty();
        let missing = (!has_none).then(|| {
            let title = words.t("albumInfoPage.unavailableTracks");
            about::elsewhere("missing-track", title, entries, &self.parts, cx)
        });
        let said = self.info.about.as_ref().map(|said| about::about(&album.title, said, &self.parts, cx));
        (!has_none || said.is_some())
            .then(|| div().flex_none().mt(tw(6.0)).pb(tw(4.0)).children(missing).children(said))
    }

    /// Reads another list in place of this one, from its top.
    fn turn(&mut self, cx: &mut Context<Self>) {
        self.scroll.to_top();
        self.is_stale = true;
        cx.notify();
    }

    fn add_to_queue(&self, cx: &mut App) {
        let songs = songs::playable(self.list.read(cx).songs());
        cards::menu::queue(songs, &self.parts, cx);
    }

    fn clear_history(&self, window: &mut Window, cx: &mut App) {
        let (words, parts) = (cx.global::<Words>(), self.parts.clone());
        let say = |key: &str| words.t(&format!("settingsPage.{key}"));
        let prompt = confirm::prompt(
            say("confirmSongHistoryDeletion"),
            say("songHistoryDeletionDisclaimer"),
            say("clearHistory"),
            move |_, cx| {
                let clear =
                    |host: &Native| commands::history_clear(host.clone(), host.app(), nemora_core::time::now_ms());
                parts.work("clear the history", cx, clear, |done, parts, cx| {
                    if done.is_ok() {
                        let said = cx.global::<Words>().t("settingsPage.songHistoryDeletionSuccess");
                        parts.tell(notice("queueCleared", said), cx);
                    }
                });
            },
        );
        Prompts::show(prompt, window, cx);
    }

    fn header(&self, cx: &mut Context<Self>) -> TitleContainer {
        let words = cx.global::<Words>();
        // A filter may leave nothing of a list that has songs.
        let is_empty = self.list.read(cx).songs().is_empty();
        let has_none = self.thing.as_ref().is_none_or(|thing| thing.song_count == 0);
        let is_playlist = self.kind == Kind::Playlists;
        let mut header = TitleContainer::untitled();
        if is_playlist && self.id == "History" {
            header = header.button(
                Button::new("clear-history")
                    .label(words.t("settingsPage.clearHistory"))
                    .icon("clear")
                    .disabled(has_none)
                    .on_click(cx.listener(|page, _, window, cx| page.clear_history(window, cx))),
            );
        }
        if is_playlist && self.id == "Rediscover" {
            let refresh = Button::new("refresh").label(words.t("playlistsPage.refreshRediscover")).icon("refresh");
            header = header.button(refresh.on_click(cx.listener(|page, _, window, cx| {
                let prompt = refresh_rediscover::prompt(&page.parts, cx);
                Prompts::show(prompt, window, cx);
            })));
        }
        header = header
            .button(
                Button::new("play-all")
                    .label(words.t("common.playAll"))
                    .icon("play_arrow")
                    .variant(Variant::Primary)
                    .disabled(is_empty)
                    .on_click(cx.listener(|page, _, _, cx| page.list.read(cx).play_all(false, cx))),
            )
            .icon_button(
                Button::new("play-shuffled")
                    .icon("shuffle")
                    .tooltip(words.t("common.shuffleAndPlay"))
                    .disabled(is_empty)
                    .on_click(cx.listener(|page, _, _, cx| page.list.read(cx).play_all(true, cx))),
            )
            .icon_button(
                Button::new("add-to-queue")
                    .icon("add")
                    .tooltip(words.t("common.addToQueue"))
                    .disabled(is_empty)
                    .on_click(cx.listener(|page, _, _, cx| page.add_to_queue(cx))),
            );
        let page = cx.weak_entity();
        if self.kind != Kind::Albums {
            let page = page.clone();
            let filters = FILTERS.map(|filter| (words.t(&format!("filterTypes.{filter}")), filter)).to_vec();
            let filter = words.t(&format!("filterTypes.{}", self.filter));
            header = header.dropdown(
                Dropdown::new("songs-filter", "filter_list", filter).tooltip(words.t("common.filterBy")).choices(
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
        let added = is_playlist.then(|| (words.t("sortTypes.addedOrder"), ADDED_ORDER));
        let sort = match &added {
            Some((name, id)) if *id == self.sort => name.clone(),
            _ => words.song_sort(&self.sort),
        };
        let sorts = SONG_SORT_OPTIONS.iter().map(|sort| (words.song_sort(sort), *sort)).chain(added).collect();
        header.dropdown(
            Dropdown::new("songs-sort", "swap_vert", sort)
                .tooltip(words.t("common.sortBy"))
                .disabled(has_none)
                .choices(sorts, &self.sort, move |sort, _, cx| {
                    let _ = page.update(cx, |page, cx| {
                        page.sort = sort.to_owned();
                        page.turn(cx);
                    });
                }),
        )
    }

    fn hero(&self, thing: &Thing, window: &mut Window, cx: &mut Context<Self>) -> Hero {
        let (words, t) = (cx.global::<Words>().clone(), cx.global::<Tokens>().clone());
        let covers = &self.parts.covers;
        let cover = if thing.mosaic.is_empty() {
            covers.picture(thing.cover.as_deref(), thing.stock, px(0.0))
        } else {
            covers.mosaic(&thing.mosaic, MosaicSize::Large)
        };
        let kind = words.t(&format!("common.{}_one", self.kind.noun()));
        let backdrop = covers.backdrop(None, thing.cover.as_deref(), thing.stock);
        let mut hero = Hero::new(kind, thing.title.clone(), cover, backdrop)
            .fact(words.count("common.songWithCount", thing.song_count));
        let length: i64 = self.list.read(cx).songs().iter().map(|song| song.duration_ms).sum();
        if length > 0 {
            hero = hero.fact(words.length(length));
        }
        if let Some(year) = thing.year {
            hero = hero.fact(year.to_string());
        }
        if self.kind == Kind::Playlists {
            hero = hero.fact(words.day("playlistsPage.createdOn", "val", thing.created_at));
        }
        if thing.artists.is_empty() {
            return hero;
        }
        let mut artists = div().flex().min_w_0().overflow_hidden();
        for (at, name) in thing.artists.iter().enumerate() {
            if at > 0 {
                artists = artists.child(text(",\u{a0}", 18.0, 28.0, 400.0, t.ink));
            }
            let look = text(name.clone(), 18.0, 28.0, 400.0, t.ink);
            artists = artists.child(artist_of(("hero-artist", at), name, look, &self.parts, window, cx));
        }
        hero.subtitle(artists)
    }
}

/// The item of a row's menu that takes the songs out of the playlist.
fn leave(page: &WeakEntity<CollectionPage>, at: usize, chosen: &[String], cx: &App) -> MenuItem {
    let (page, songs) = (page.clone(), chosen.to_vec());
    let words = cx.global::<Words>().t("playlistsPage.removeFromThisPlaylist");
    MenuItem::new(words, move |_, cx| {
        let Some(page) = page.upgrade() else { return };
        let (parts, playlist, name, title) = {
            let page = page.read(cx);
            let Some(thing) = &page.thing else { return };
            let title = page.list.read(cx).songs().get(at).map(|song| song.title.clone()).unwrap_or_default();
            (page.parts.clone(), page.id.clone(), thing.title.clone(), title)
        };
        let songs = songs.clone();
        // There are no words for several; they are seen to go.
        let is_one = songs.len() == 1;
        let id = format!("{}Removed", songs.first().map(String::as_str).unwrap_or_default());
        let leave = move |host: &Native| {
            let mut is_done = true;
            for song in songs {
                is_done &= commands::playlist_remove_song(host.clone(), host.app(), playlist.clone(), song)?.success;
            }
            Ok(is_done)
        };
        parts.work("take songs out of a playlist", cx, leave, move |done, parts, cx| {
            if is_one && done == Ok(true) {
                let options = Options::new().text("title", title).text("playlistName", name);
                let said = cx.global::<Words>().with("playlistsPage.removeSongFromPlaylistSuccess", &options);
                parts.tell(notice(&id, said), cx);
            }
        });
    })
    .icon("playlist_remove")
}

impl PageView for CollectionPage {
    fn select_all(&mut self, cx: &mut Context<Self>) {
        self.list.update(cx, |list, cx| list.select_all(cx));
    }
}

impl Render for CollectionPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.kind == Kind::Playlists {
            let mosaics = self.parts.deck.read(cx).bar().preferences.mosaics;
            self.is_stale |= mosaics != self.mosaics;
            self.mosaics = mosaics;
        }
        if self.is_stale {
            self.read(cx);
        }
        // A playlist's page goes to the edge of the window.
        let right = if self.kind == Kind::Playlists { px(0.0) } else { tw(4.0) };
        let page = div().flex().flex_col().size_full().pl(css(26.0)).pr(right).pt(tw(5.0));
        let Some(thing) = self.thing.clone() else { return page };
        let is_empty = self.list.read(cx).songs().is_empty();
        let words = cx.global::<Words>();
        let empty = (is_empty && self.is_read).then(|| match self.filter {
            EVERYTHING => EmptyState::new("brightness_empty", words.t("playlist.empty")),
            _ => EmptyState::new("filter_list", words.t("searchPage.noResults")),
        });
        let hero = self.hero(&thing, window, cx);
        let content = div()
            .flex()
            .flex_col()
            .when(is_empty, |d| d.h_full())
            .child(div().flex().flex_none().child(hero))
            .child(self.list.clone())
            .children(self.online(&thing, cx))
            .children(empty.map(|empty| div().flex_1().flex().flex_col().justify_center().child(empty)));
        page.child(div().pr(tw(4.0)).child(self.header(cx)))
            .child(div().flex_1().min_h_0().mt(tw(5.0)).child(self.scroll.show("collection-scroll", content, cx)))
    }
}
