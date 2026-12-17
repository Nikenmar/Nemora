//! `SongInfoPage.tsx`: a song, how it was listened to, and what its file says about itself.
//!
//! The songs like it came from Last.fm, which answers no more (docs/gpui/04-logic-to-rust.md, L3):
//! they are shown again with what replaces it.

use std::path::Path;

use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use nemora_app::events::Batch;
use nemora_core::stats::{self, SongTotals};
use nemora_core::tags::{FileDetails, read_details};
use nemora_core::time::parse_day;
use nemora_shell::commands::rows_for;
use nemora_shell::{Host, tags_cmd};

mod details;
mod featuring;
mod listening;

use super::PageView;
use super::suggestions::ignored_in;
use crate::covers::Stock;
use crate::css::{ZOOM, css, tw};
use crate::layers::{Menu, MenuItem, Menus};
use crate::navigation::Page;
use crate::parts::Parts;
use crate::primitives::link::{cut, link};
use crate::primitives::scrollbar::{ROOM, Scroller};
use crate::primitives::{Hero, text};
use crate::shelf::{self, Changed};
use crate::shell::Size;
use crate::song_list::artist_of;
use crate::song_menu;
use crate::songs::SongItem;
use crate::theme::Tokens;
use crate::words::Words;
use featuring::{Featuring, named_in};
use listening::{NUMBERS, activity, numbers};

/// A song with what its page tells of it.
struct Song {
    item: SongItem,
    added_ms: i64,
    /// The days it was played on, by their number since 1970, with the plays of each.
    days: Vec<(i64, i64)>,
    totals: SongTotals,
    /// The artists its title names who are not its own, unless the user ignored it.
    featured: Vec<String>,
}

pub struct SongPage {
    parts: Parts,
    id: String,
    /// None until it is read, and when the library has it no more.
    song: Option<Song>,
    /// What the library does not keep of the file, once it was read.
    file: Option<FileDetails>,
    featuring: Entity<Featuring>,
    are_details_open: bool,
    /// The library has changed since it was read.
    is_stale: bool,
    reading: Task<()>,
    opening: Task<()>,
    scroll: Scroller,
}

impl SongPage {
    pub fn new(id: &str, parts: &Parts, cx: &mut Context<Self>) -> Self {
        cx.subscribe(&parts.shelf, |page, _, Changed(batch), cx| {
            if is_about_songs(batch) {
                page.is_stale = true;
                cx.notify();
            }
        })
        .detach();
        Self {
            parts: parts.clone(),
            id: id.to_owned(),
            song: None,
            file: None,
            featuring: cx.new(|_| Featuring::new(id, parts)),
            are_details_open: false,
            is_stale: true,
            reading: Task::ready(()),
            opening: Task::ready(()),
            scroll: Scroller::steady(),
        }
    }

    /// Reads it again; what is on screen stays there until then.
    fn read(&mut self, cx: &mut Context<Self>) {
        self.is_stale = false;
        let (id, shelf) = (self.id.clone(), self.parts.shelf.clone());
        let mut ignored = shelf.read(cx).ignored(featuring::IGNORED);
        self.reading = shelf::ask(
            self,
            &shelf,
            cx,
            move |reader| {
                let Some(row) = reader.db(|db| rows_for(db, std::slice::from_ref(&id)))?.into_iter().next() else {
                    return Ok(None);
                };
                let (days, totals, state) = reader.db(|db| {
                    let (days, totals) = (stats::song_days(db, &row.song_id)?, stats::song_totals(db, &row.song_id)?);
                    Ok((days, totals, nemora_app::store::read(db)?.state))
                })?;
                let days = days.into_iter().filter_map(|(day, plays)| Some((parse_day(&day)?, plays))).collect();
                let item = SongItem::large(&row, reader);
                ignored.extend(ignored_in(&state, (featuring::IGNORED, None)));
                let featured = if ignored.contains(&id) { Vec::new() } else { named_in(&item.title, &item.artists) };
                Ok(Some(Song { item, added_ms: row.added_at, days, totals, featured }))
            },
            |page, song: Result<Option<Song>, String>, cx| {
                match song {
                    Ok(song) => page.show(song, cx),
                    Err(error) => log::warn!("a song: {error}"),
                }
                cx.notify();
            },
        );
    }

    fn show(&mut self, song: Option<Song>, cx: &mut Context<Self>) {
        if let Some(song) = &song {
            self.featuring.update(cx, |featuring, cx| featuring.show(song.featured.clone(), cx));
            if let Some(path) = song.item.path.clone() {
                let file = cx.background_spawn(async move { read_details(&path) });
                self.opening = cx.spawn(async move |page, cx| {
                    let file = file.await.inspect_err(|error| log::info!("what a file says: {error}"));
                    let _ = page.update(cx, |page, cx| {
                        page.file = file.ok();
                        cx.notify();
                    });
                });
            }
        }
        self.song = song;
    }

    fn hero(&self, song: &SongItem, window: &mut Window, cx: &mut Context<Self>) -> Hero {
        let (words, t) = (cx.global::<Words>().clone(), cx.global::<Tokens>().clone());
        let covers = &self.parts.covers;
        let cover = covers.picture(song.cover.as_deref(), Stock::Song, px(0.0));
        let backdrop = covers.backdrop(None, song.cover.as_deref(), Stock::Song);
        let album = match &song.album {
            Some(album) => {
                let (parts, page) = (self.parts.clone(), Page::Album { id: album.to_string() });
                let name = cut(text(album.clone(), 12.0, 16.0, 500.0, t.ink));
                link("song-album", name, move |_, cx| parts.open(page.clone(), cx), window, cx).into_any_element()
            }
            None => text(words.t("common.unknownAlbum"), 12.0, 16.0, 400.0, t.ink_dim).into_any_element(),
        };
        let file = self.file.clone().unwrap_or_default();
        Hero::new(words.t("common.song_one"), song.title.clone(), cover, backdrop)
            .scrolled_by(self.scroll.handle())
            .subtitle(self.artists(song, window, cx))
            .fact_of(album)
            .when(!song.year.is_empty(), |hero| hero.fact(song.year.clone()))
            .when_some(file.publisher.clone(), Hero::fact)
            .fact(words.length(song.duration_ms))
            .when_some(file.sample_rate, |hero, rate| hero.fact(format!("{} kHz", f64::from(rate) / 1000.0)))
            .when_some(file.bitrate_kbps, |hero, rate| hero.fact(format!("{rate} kbps")))
            .when_some(song.cover.clone(), |hero, cover| {
                let (parts, title) = (self.parts.clone(), song.title.clone());
                hero.on_menu(move |at, window, cx| {
                    let (parts, title, cover) = (parts.clone(), title.clone(), cover.clone());
                    let label = cx.global::<Words>().t("common.saveArtwork");
                    let save = move |_: &mut Window, cx: &mut App| save_cover(&title, &cover, &parts, cx);
                    Menus::show(Menu::new().item(MenuItem::new(label, save).icon("image")), at, window, cx);
                })
            })
    }

    fn artists(&self, song: &SongItem, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let (words, t) = (cx.global::<Words>().clone(), cx.global::<Tokens>().clone());
        let line = div().flex().min_w_0().overflow_hidden();
        if song.artists.is_empty() {
            return line.child(text(words.t("common.unknownArtist"), 12.0, 16.0, 400.0, t.ink));
        }
        song.artists.iter().enumerate().fold(line, |line, (at, name)| {
            let comma = (at > 0).then(|| text(",", 13.5, 18.0, 400.0, t.ink).mr(tw(1.0)));
            let look = text(name.clone(), 13.5, 18.0, 400.0, t.ink);
            line.children(comma).child(artist_of(("song-artist", at), name, look, &self.parts, window, cx))
        })
    }
}

/// The song itself, its plays or its heart may have changed.
fn is_about_songs(batch: &Batch) -> bool {
    batch.songs_structural || batch.song_listening || batch.song_likes
}

fn save_cover(title: &str, cover: &Path, parts: &Parts, cx: &mut App) {
    let cover = cover.to_path_buf();
    song_menu::save_picture(title, parts, cx, move |host, to| {
        let [cover, to] = [cover.as_path(), to].map(|path| path.to_string_lossy().into_owned());
        tags_cmd::artwork_save(host.app(), cover, to).map_err(|error| error.to_string())
    });
}

impl PageView for SongPage {}

impl Render for SongPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.is_stale {
            self.read(cx);
        }
        let page = div().size_full();
        let Some(song) = self.song.take() else { return page };
        // `xl`: under 1280 px of the window the numbers stand over the months.
        let is_stacked = Size::of(window).is_medium();
        let today = parse_day(&nemora_shell::clock::local_day()).unwrap_or(0);
        // What the paddings and the scrollbar leave of the page, in CSS pixels.
        let room = f32::from(Size::of(window).page() - px(ROOM)) / ZOOM - 26.0 - 16.0 - 16.0 - 16.0;
        let numbers = numbers(&song, today, is_stacked, cx);
        let listening = div().w_full().flex().gap(tw(4.0)).py(tw(4.0)).pr(tw(4.0));
        let listening = if is_stacked {
            let graph = activity(&song.days, today, room, cx);
            listening.flex_col().items_center().child(numbers).child(graph)
        } else {
            listening.child(activity(&song.days, today, room - 16.0 - NUMBERS, cx)).child(numbers)
        };
        let open = cx.listener(|page, _, _, cx| {
            page.are_details_open = !page.are_details_open;
            cx.notify();
        });
        let details = details::card(&song.item, song.added_ms, self.file.as_ref(), self.are_details_open, open, cx);
        let content = div()
            .flex()
            .flex_col()
            .pl(css(26.0))
            .pr(tw(4.0))
            .pt(tw(8.0))
            .pb(tw(8.0))
            .child(div().flex().flex_none().child(self.hero(&song.item, window, cx)))
            .child(self.featuring.clone())
            .child(div().p(tw(2.0)).child(listening).child(div().mt(tw(4.0)).pr(tw(4.0)).child(details)));
        self.song = Some(song);
        page.child(self.scroll.show("song-scroll", content, cx))
    }
}
