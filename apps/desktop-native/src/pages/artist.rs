//! `ArtistInfoPage.tsx`: an artist, the albums and the songs they are in.

use std::collections::HashSet;

use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use nemora_app::events::Batch;
use nemora_app::net::{PrivacyEntry, SpotifyArtistPage};
use nemora_core::search::fold;
use nemora_i18n::Options;
use nemora_shell::{Host, commands, tags_cmd};

use super::suggestions::Suggestions;
use super::{PageView, about};
use crate::cards::Cards;
use crate::css::{css, tw};
use crate::layers::{Menu, MenuItem, Menus};
use crate::online::Online;
use crate::online_info::{self, Entry};
use crate::parts::Parts;
use crate::primitives::scrollbar::{ROOM, Scroller};
use crate::primitives::{Button, Dropdown, Hero, SectionTitle};
use crate::selection::Kind;
use crate::shelf::{self, Changed};
use crate::shell::Size;
use crate::song_list::{Plays, SongList};
use crate::song_menu;
use crate::songs::{self, SongItem};
use crate::things::{self, Thing};
use crate::words::{SONG_SORT_OPTIONS, Words};

/// The songs there are before "Show all".
const FIRST_SONGS: usize = 5;

pub struct ArtistPage {
    parts: Parts,
    /// Their name.
    id: String,
    /// None until it is read, and when no song is theirs any more.
    thing: Option<Thing>,
    albums: Entity<Cards>,
    songs: Entity<SongList>,
    suggestions: Entity<Suggestions>,
    /// What is kept of their page on Spotify, unless the user wants nothing of it.
    spotify: Option<SpotifyArtistPage>,
    /// The picture at the top of that page.
    header: Option<Online>,
    /// The whole of a long text of theirs is shown.
    shows_all_about: bool,
    /// Those of the similar ones the library has.
    similar: Entity<Cards>,
    /// All of them are shown, not only one line.
    shows_all_similar: bool,
    shows_all_albums: bool,
    shows_all_songs: bool,
    sort: &'static str,
    /// The library has changed since it was read.
    is_stale: bool,
    reading: Task<()>,
    _asking: Task<()>,
    scroll: Scroller,
}

/// Asks the internet of the artist. What it tells is kept in the profile, where
/// [`read`](ArtistPage::read) finds it.
fn ask(id: &str, parts: &Parts, cx: &mut Context<ArtistPage>) -> Task<()> {
    let name = id.to_owned();
    let reads_spotify = parts.deck.read(cx).bar().preferences.reads_spotify_pages;
    let asked = parts.live(cx).filter(|_| !name.is_empty()).and_then(|live| {
        live.ask_internet("what is told of an artist", cx, move |host| online_info::artist(host, &name, reads_spotify))
    });
    let Some(asked) = asked else { return Task::ready(()) };
    cx.spawn(async move |page, cx| {
        let Ok(true) = asked.await else { return };
        let _ = page.update(cx, |page, cx| {
            page.is_stale = true;
            cx.notify();
        });
    })
}

/// What the profile has of the artist.
struct Found {
    thing: Option<Thing>,
    albums: Vec<Thing>,
    songs: Vec<SongItem>,
    spotify: Option<SpotifyArtistPage>,
    similar: Vec<Thing>,
    header: Option<Online>,
}

impl ArtistPage {
    pub fn new(id: &str, parts: &Parts, cx: &mut Context<Self>) -> Self {
        cx.subscribe(&parts.shelf, |page, _, Changed(batch), cx| {
            if page.is_changed(batch) {
                page.is_stale = true;
                cx.notify();
            }
        })
        .detach();
        // The titles say how many are chosen.
        cx.observe(&parts.selection, |_, _, cx| cx.notify()).detach();
        Self {
            parts: parts.clone(),
            id: id.to_owned(),
            thing: None,
            albums: cx.new(|cx| Cards::new(parts, Kind::Albums, cx)),
            songs: cx.new(|cx| SongList::new(parts, Plays::List(Kind::Artists.source(id)), cx)),
            suggestions: cx.new(|cx| Suggestions::new(id, parts, cx)),
            spotify: None,
            header: None,
            shows_all_about: false,
            similar: cx.new(|cx| Cards::new(parts, Kind::Artists, cx)),
            shows_all_similar: false,
            shows_all_albums: false,
            shows_all_songs: false,
            sort: "aToZ",
            is_stale: true,
            reading: Task::ready(()),
            _asking: ask(id, parts, cx),
            scroll: Scroller::default(),
        }
    }

    fn is_changed(&self, batch: &Batch) -> bool {
        batch.artists || batch.albums || batch.refreshes_songs(self.sort)
    }

    /// Reads it again; what is on screen stays there until then.
    fn read(&mut self, cx: &mut Context<Self>) {
        self.is_stale = false;
        let (id, sort) = (self.id.clone(), self.sort);
        let reads_spotify = self.parts.deck.read(cx).bar().preferences.reads_spotify_pages;
        let shelf = self.parts.shelf.clone();
        self.reading = shelf::ask(
            self,
            &shelf,
            cx,
            move |reader| {
                let ids = [id];
                let thing = things::by_ids(reader, Kind::Artists, &ids)?.into_iter().next();
                let songs = things::songs_of(reader, Kind::Artists, &ids)?;
                let songs = songs::arranged(reader, &songs, "notSelected", sort)?;
                let spotify = match reads_spotify {
                    true => reader.db(|db| commands::spotify_artist_page(db, &ids[0]))?,
                    false => None,
                };
                let similar: Vec<String> =
                    spotify.iter().flat_map(|page| &page.similar).map(|one| one.name.clone()).collect();
                let header = spotify.as_ref().and_then(|page| page.header.as_deref());
                Ok(Found {
                    thing,
                    albums: things::albums_of(reader, &ids[0])?,
                    songs,
                    similar: things::artists_of(reader, &similar)?,
                    header: header.map(|url| reader.online(url).under(PrivacyEntry::Pages)),
                    spotify,
                })
            },
            |page, found: Result<Found, String>, cx| {
                match found {
                    Ok(found) => {
                        (page.thing, page.spotify, page.header) = (found.thing, found.spotify, found.header);
                        page.albums.update(cx, |cards, cx| cards.show(found.albums, cx));
                        page.songs.update(cx, |list, cx| list.show(found.songs, cx));
                        page.similar.update(cx, |cards, cx| cards.show(found.similar, cx));
                    }
                    Err(error) => log::warn!("the artist: {error}"),
                }
                cx.notify();
            },
        );
    }

    fn hero(&self, thing: &Thing, cx: &mut Context<Self>) -> Hero {
        let words = cx.global::<Words>();
        let name = match thing.title.as_ref() {
            "" => words.t("common.unknownArtist"),
            _ => thing.title.clone(),
        };
        let covers = &self.parts.covers;
        let (online, file) = (thing.online.as_ref(), thing.cover.as_deref());
        // The picture is round with the box it fills.
        let cover = covers.online_picture(online, file, thing.stock, css(1000.0));
        let backdrop = match &self.header {
            Some(header) => covers.wide(header),
            None => covers.backdrop(online, file, thing.stock),
        };
        let like = if thing.is_liked { "dislikeArtist" } else { "likeArtist" };
        let like = words.with(&format!("artistInfoPage.{like}"), &Options::new().text("name", &*name));
        let listeners = self.spotify.as_ref().and_then(|page| page.listeners).map(|listeners| {
            let listeners = listeners as f64;
            let options = Options::new().count(listeners).text("listeners", &*words.number(listeners));
            words.with("artistInfoPage.monthlyListeners", &options)
        });
        let length: i64 = self.songs.read(cx).songs().iter().map(|song| song.duration_ms).sum();
        let menu = online.map(|_| {
            let (parts, artist) = (self.parts.clone(), thing.id.to_string());
            let label = words.t("common.saveArtwork");
            move |at: Point<Pixels>, window: &mut Window, cx: &mut App| {
                let (parts, artist) = (parts.clone(), artist.clone());
                let save = MenuItem::new(label.clone(), move |_, cx| save_picture(&artist, &parts, cx)).icon("image");
                Menus::show(Menu::new().item(save), at, window, cx);
            }
        });
        let hero = Hero::new(words.t("common.artist_one"), name, cover, backdrop)
            .scrolled_by(self.scroll.handle())
            .round()
            .when(self.header.is_some(), Hero::banner)
            .when_some(menu, Hero::on_menu)
            .fact(words.count("common.albumWithCount", self.albums.read(cx).things().len()))
            .fact(words.count("common.songWithCount", thing.song_count))
            .when(length > 0, |hero| hero.fact(words.length(length)))
            .when_some(listeners, Hero::fact);
        let (artist, is_liked) = (thing.id.to_string(), thing.is_liked);
        hero.action(Button::new("like-artist").label(like).icon("favorite").active(is_liked).on_click(cx.listener(
            move |page, _, _, cx| {
                if let Some(live) = page.parts.live(cx) {
                    live.like_artists(vec![artist.clone()], Some(!is_liked));
                }
            },
        )))
    }

    /// The albums, as many as fit in a line until all are asked for.
    fn albums(&self, window: &Window, cx: &mut Context<Self>) -> Option<Div> {
        let count = self.albums.read(cx).things().len();
        if count == 0 {
            return None;
        }
        // The content's own width, in the units of the web view.
        let width = Size::of(window).page() - css(26.0) - tw(4.0) - px(ROOM);
        let fitting = (((width / css(1.0)) - 30.0) / 250.0).floor().max(0.0) as usize;
        let most = match fitting {
            _ if self.shows_all_albums => usize::MAX,
            0 => 4,
            fitting => fitting,
        };
        self.albums.update(cx, |cards, cx| cards.show_first(most, cx));
        let words = cx.global::<Words>();
        let chosen = self.parts.selection.read(cx).ids(Kind::Albums).len();
        let title = SectionTitle::new(words.t("artistInfoPage.appearsInAlbums")).stacked();
        let title = match chosen {
            0 => title.meta(count_of(words, "common.albumWithCount", count, most)),
            chosen => title.chosen(words.count("common.selectionWithCount", chosen)),
        };
        let title = title.when(count > most, |title| {
            let all = Button::new("all-albums").label(words.t("common.showAll")).icon("apps");
            title.control(all.on_click(cx.listener(|page, _, _, cx| {
                page.shows_all_albums = true;
                cx.notify();
            })))
        });
        Some(section().child(title).child(self.albums.clone()))
    }

    /// The similar artists the library has, as many as one line holds until all are asked for, then
    /// the pages of the others.
    fn similar(&self, window: &Window, cx: &mut Context<Self>) -> Vec<Div> {
        let count = self.similar.read(cx).things().len();
        // The line's own width, in the units of the web view; a card takes 160 and its margin.
        let width = Size::of(window).page() - css(26.0) - tw(4.0) - px(ROOM) - tw(8.0);
        let fitting = (width / (css(160.0) + tw(2.0))).floor().max(1.0) as usize;
        let most = if self.shows_all_similar { usize::MAX } else { fitting };
        self.similar.update(cx, |cards, cx| cards.show_first(most, cx));
        let words = cx.global::<Words>();
        let known = self.similar.read(cx).things();
        let names: HashSet<String> = known.iter().map(|thing| fold::normalize(&thing.title)).collect();
        let others = self.spotify.iter().flat_map(|page| &page.similar);
        let others: Vec<_> = others
            .filter(|one| !names.contains(&fold::normalize(&one.name)))
            .map(|one| (one.name.clone().into(), Entry { name: one.name.clone(), url: one.url() }))
            .collect();
        let part = || div().flex_none().pl(tw(8.0)).mb(tw(6.0));
        let known = (count > 0).then(|| {
            let title = SectionTitle::new(words.t("artistInfoPage.similarArtistsInLibrary"));
            let title = title.when(count > most, |title| {
                let all = Button::new("all-similar").label(words.t("common.showAll")).icon("apps");
                let all = all.on_click(cx.listener(|page, _, _, cx| {
                    page.shows_all_similar = true;
                    cx.notify();
                }));
                title.stacked().meta(count_of(words, "common.artistWithCount", count, most)).control(all)
            });
            part().child(title).child(self.similar.clone())
        });
        let others = (!others.is_empty()).then(|| {
            let title = words.t("artistInfoPage.otherSimilarArtists");
            part().child(about::elsewhere(
                "similar-artist",
                title,
                "artistInfoPage.viewInSpotify",
                others,
                &self.parts,
                cx,
            ))
        });
        known.into_iter().chain(others).collect()
    }

    fn songs(&self, cx: &mut Context<Self>) -> Option<Div> {
        let count = self.songs.read(cx).songs().len();
        if count == 0 {
            return None;
        }
        let most = if self.shows_all_songs { usize::MAX } else { FIRST_SONGS };
        self.songs.update(cx, |list, cx| list.show_first(most, cx));
        let words = cx.global::<Words>();
        let chosen = self.parts.selection.read(cx).ids(Kind::Songs).len();
        let title = SectionTitle::new(words.t("artistInfoPage.appearsInSongs"));
        let title = match chosen {
            0 => title.meta(count_of(words, "common.songWithCount", count, most)),
            chosen => title.chosen(words.count("common.selectionWithCount", chosen)),
        };
        let title = title.when(count > most, |title| {
            let all = Button::new("all-songs").label(words.t("common.showAll")).icon("apps");
            title.control(all.on_click(cx.listener(|page, _, _, cx| {
                page.shows_all_songs = true;
                cx.notify();
            })))
        });
        let (list, parts) = (self.songs.clone(), self.parts.clone());
        let more = Button::new("songs-more")
            .label(words.t("common.moreOptions"))
            .icon("more_horiz")
            .on_open(move |button, window, cx| Menus::show_under_end(more(&list, &parts, cx), button, window, cx));
        let page = cx.weak_entity();
        let sorts = SONG_SORT_OPTIONS.map(|sort| (words.song_sort(sort), sort)).to_vec();
        let sort = Dropdown::new("songs-sort", "swap_vert", words.song_sort(self.sort)).choices(
            sorts,
            self.sort,
            move |sort, _, cx| {
                let _ = page.update(cx, |page, cx| {
                    (page.sort, page.is_stale) = (sort, true);
                    cx.notify();
                });
            },
        );
        Some(section().child(title.control(more).control(sort)).child(self.songs.clone()))
    }

    /// What is written of them, and their pages elsewhere.
    fn about(&self, name: &str, window: &mut Window, cx: &mut Context<Self>) -> Option<Div> {
        let page = cx.weak_entity();
        let turn = move |_: &mut Window, cx: &mut App| {
            let _ = page.update(cx, |page, cx| {
                page.shows_all_about = !page.shows_all_about;
                cx.notify();
            });
        };
        about::of_artist(name, self.spotify.as_ref()?, self.shows_all_about, turn, &self.parts, window, cx)
    }
}

/// A part of the page (`MainContainer`).
fn section() -> Div {
    div().flex_none().pl(css(26.0)).pr(tw(4.0)).pt(tw(4.0)).pb(tw(8.0))
}

/// The largest picture of the artist there is, where the user says.
fn save_picture(artist: &str, parts: &Parts, cx: &mut App) {
    let name = artist.to_owned();
    song_menu::save_picture(artist, parts, cx, move |host, to| {
        let known = commands::online_artists(&host.app().read()).map_err(|error| error.to_string())?;
        let pictures = known.get(&name).ok_or("the artist has no picture")?;
        let url = pictures.picture_xl.as_ref().unwrap_or(&pictures.picture_medium);
        let from = Online::new(&host.app().profile, url).fetched()?;
        let [from, to] = [&from, to].map(|path| path.to_string_lossy().into_owned());
        tags_cmd::artwork_save(host.app(), from, to).map_err(|error| error.to_string())
    });
}

/// How many there are, and how many of them are shown when that is not all.
fn count_of(words: &Words, key: &str, count: usize, most: usize) -> SharedString {
    let all = words.count(key, count);
    if count <= most {
        return all;
    }
    format!("{all} ({})", words.count("common.shownWithCount", most)).into()
}

/// What else may be done with all of the songs.
fn more(list: &Entity<SongList>, parts: &Parts, cx: &App) -> Menu {
    let words = cx.global::<Words>();
    let play = |is_shuffled: bool, key: &str, icon: &'static str| {
        let list = list.clone();
        MenuItem::new(words.t(key), move |_, cx| list.read(cx).play_all(is_shuffled, cx)).icon(icon)
    };
    let is_choosing = parts.selection.read(cx).is_on(Kind::Songs);
    let (key, icon) = if is_choosing { ("common.unselectAll", "remove_done") } else { ("common.select", "checklist") };
    let parts = parts.clone();
    let choose = MenuItem::new(words.t(key), move |_, cx| {
        parts.selection.update(cx, |selection, cx| selection.toggle_mode(Kind::Songs, cx));
    });
    Menu::new()
        .item(play(true, "common.shuffleAndPlay", "shuffle"))
        .item(play(false, "common.playAll", "play_arrow"))
        .item(choose.icon(icon))
}

impl PageView for ArtistPage {
    /// The songs; of the albums, when some are being chosen.
    fn select_all(&mut self, cx: &mut Context<Self>) {
        if self.parts.selection.read(cx).is_on(Kind::Albums) {
            return self.albums.update(cx, |cards, cx| cards.select_all(cx));
        }
        self.songs.update(cx, |list, cx| list.select_all(cx));
    }
}

impl Render for ArtistPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.is_stale {
            self.read(cx);
        }
        let page = div().size_full();
        let Some(thing) = self.thing.clone() else { return page };
        let content = div()
            .flex()
            .flex_col()
            .pl(css(26.0))
            .pr(tw(4.0))
            .pt(tw(4.0))
            .pb(tw(8.0))
            .child(div().flex().flex_none().child(self.hero(&thing, cx)))
            .child(self.suggestions.clone())
            .children(self.albums(window, cx))
            .children(self.songs(cx))
            .children(self.similar(window, cx))
            .children(self.about(&thing.title, window, cx));
        page.child(self.scroll.show("artist-scroll", content, cx))
    }
}
