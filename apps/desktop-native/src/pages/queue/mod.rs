//! `CurrentQueuePage.tsx`: the songs that play one after another, in the order the user gives them.

use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;

use gpui_kit::*;
use nemora_app::queue::PlayQueue;
use nemora_app::smart_shuffle::{Steering, main_reason};
use nemora_i18n::Options;

use super::PageView;
use crate::css::{css, tw};
use crate::deck::Deck;
use crate::layers::{Menu, MenuItem};
use crate::motion;
use crate::parts::Parts;
use crate::player::Press;
use crate::playlists::notice;
use crate::primitives::scrollbar::Scroller;
use crate::primitives::{Button, EmptyState, TitleContainer};
use crate::prompts::why_song;
use crate::selection::Kind;
use crate::shelf::{self, Changed};
use crate::song_list::{Plays, ROW, SongList};
use crate::songs;
use crate::words::Words;

mod source;
mod steering;

use source::Origin;

pub struct QueuePage {
    parts: Parts,
    list: Entity<SongList>,
    /// The queue as it is drawn.
    queue: Arc<PlayQueue>,
    /// The place in the queue of every row: a song that is gone has no row.
    places: Vec<usize>,
    /// The song in the player.
    playing: Option<String>,
    /// What the queue was made from, once it is read.
    origin: Option<Origin>,
    /// Why Smart Shuffle has put the songs where they are, while it steers by `terms`.
    reasons: HashMap<String, SharedString>,
    terms: Option<Steering>,
    /// The list goes along with the songs.
    is_following: bool,
    /// The song that plays is to be brought to the middle.
    is_to_center: bool,
    is_stale: bool,
    is_read: bool,
    reading: Task<()>,
    asking: Task<()>,
    scroll: Scroller,
}

impl QueuePage {
    pub fn new(parts: &Parts, cx: &mut Context<Self>) -> Self {
        cx.subscribe(&parts.shelf, |page, _, Changed(batch), cx| {
            let has_other_source = batch.playlists_general || batch.artists || batch.albums || batch.genres;
            if batch.refreshes_queue() || has_other_source {
                page.is_stale = true;
                cx.notify();
            }
        })
        .detach();
        cx.observe(&parts.selection, |_, _, cx| cx.notify()).detach();
        cx.observe(&parts.deck, |page, deck, cx| page.follow(&deck, cx)).detach();
        let page = cx.weak_entity();
        let list = cx.new(|cx| {
            let (to_play, to_arrange, to_leave) = (page.clone(), page.clone(), page);
            let plays = Plays::Place(Rc::new(move |at, _, cx| {
                let _ = to_play.update(cx, |page, cx| page.play(at, cx));
            }));
            SongList::new(parts, plays, cx)
                .arranged_by(move |from, to, _, cx| {
                    let _ = to_arrange.update(cx, |page, cx| page.arrange(from, to, cx));
                })
                .extra(move |at, chosen, cx| vec![leave(&to_leave, at, chosen, cx)])
        });
        let bar = parts.deck.read(cx).bar();
        Self {
            list,
            queue: bar.queue.clone(),
            places: Vec::new(),
            playing: bar.song.as_ref().map(|song| song.id.clone()),
            origin: None,
            reasons: HashMap::new(),
            terms: None,
            is_following: false,
            is_to_center: true,
            is_stale: true,
            is_read: false,
            reading: Task::ready(()),
            asking: Task::ready(()),
            scroll: Scroller::default(),
            parts: parts.clone(),
        }
    }

    fn follow(&mut self, deck: &Entity<Deck>, cx: &mut Context<Self>) {
        let bar = deck.read(cx).bar();
        let (queue, playing) = (bar.queue.clone(), bar.song.as_ref().map(|song| song.id.clone()));
        let has_moved_on = self.playing != playing || self.queue.current != queue.current;
        let has_changed = !Arc::ptr_eq(&self.queue, &queue);
        if has_changed {
            let was = &self.queue;
            self.is_stale |= was.songs != queue.songs || was.kind != queue.kind || was.id != queue.id;
        }
        let is_steered = self.terms != terms(deck.read(cx));
        if !has_changed && !has_moved_on && !is_steered {
            return;
        }
        (self.queue, self.playing) = (queue, playing);
        self.is_to_center |= has_moved_on && self.is_following;
        if is_steered {
            self.ask_reasons(cx);
        }
        // The rows of a queue that is read anew get theirs with it.
        if !self.is_stale {
            self.tell_rows(cx);
        }
        cx.notify();
    }

    /// Reads the songs again; what is on screen stays there until then.
    fn read(&mut self, cx: &mut Context<Self>) {
        self.is_stale = false;
        let (shelf, queue) = (self.parts.shelf.clone(), self.queue.clone());
        self.reading = shelf::ask(
            self,
            &shelf,
            cx,
            move |reader| {
                let origin = source::read(reader, &queue).unwrap_or_else(|error| {
                    log::warn!("what the queue is made from: {error}");
                    None
                });
                Ok((songs::of_queue(reader, &queue.songs)?, origin))
            },
            |page, found, cx| {
                match found {
                    Ok((songs, origin)) => {
                        let (places, songs) = songs.into_iter().unzip();
                        page.places = places;
                        page.origin = origin;
                        page.list.update(cx, |list, cx| list.show(songs, cx));
                    }
                    Err(error) => log::warn!("the queue: {error}"),
                }
                page.is_read = true;
                page.ask_reasons(cx);
                page.tell_rows(cx);
                cx.notify();
            },
        );
    }

    fn play(&self, row: usize, cx: &App) {
        if let Some(place) = self.places.get(row) {
            self.parts.deck.read(cx).press(Press::GoTo(*place));
        }
    }

    /// The row of the song that plays.
    fn current_row(&self) -> Option<usize> {
        let song = self.playing.as_ref()?;
        let is_it = |place: &usize| self.queue.songs.get(*place) == Some(song);
        let current = self.queue.current.filter(is_it);
        let current = current.or_else(|| self.queue.songs.iter().position(|other| other == song))?;
        self.places.binary_search(&current).ok()
    }

    /// Tells the rows which of them plays and why the ones after it come.
    fn tell_rows(&self, cx: &mut Context<Self>) {
        let current = self.current_row();
        let reasons = self.terms.is_some().then(|| {
            let is_ahead = |place: usize| self.queue.current.is_some_and(|current| place > current);
            let reason = |place: &usize| {
                let song = self.queue.songs.get(*place).filter(|_| is_ahead(*place));
                song.and_then(|song| self.reasons.get(song)).cloned().unwrap_or_default()
            };
            self.places.iter().map(reason).collect()
        });
        self.list.update(cx, |list, cx| {
            list.show_current(current, cx);
            list.show_reasons(reasons, cx);
        });
    }

    /// Asks why the songs are where they are, if that is shown.
    fn ask_reasons(&mut self, cx: &mut Context<Self>) {
        let deck = self.parts.deck.read(cx);
        self.terms = terms(deck);
        if self.terms.is_none() || self.queue.songs.is_empty() {
            self.reasons.clear();
            self.asking = Task::ready(());
            return;
        }
        let asked = deck.explain(self.queue.songs.clone());
        self.asking = cx.spawn(async move |page, cx| {
            let Ok(found) = asked.recv().await else { return };
            let _ = page.update(cx, |page, cx| {
                let (words, now) = (cx.global::<Words>(), nemora_core::time::now_ms());
                let said = |(song, why)| (song, why_song::said(&main_reason(&why, now).kind, words));
                page.reasons = found.into_iter().map(said).collect();
                page.tell_rows(cx);
            });
        });
    }

    /// Puts the song of one row in the place of another.
    fn arrange(&mut self, from: usize, to: usize, cx: &mut Context<Self>) {
        let (Some(&from_place), Some(&to_place)) = (self.places.get(from), self.places.get(to)) else { return };
        let Some(song) = self.queue.songs.get(from_place).cloned() else { return };
        let deck = self.parts.deck.read(cx);
        if deck.live().is_none() {
            return;
        }
        deck.press(Press::MoveInQueue { song, from: from_place, to: to_place });
        // At once, and not as the player answers: the row would be seen in its old place meanwhile.
        if self.places.len() == self.queue.songs.len() {
            let mut queue = PlayQueue::clone(&self.queue);
            queue.move_song(from_place, to_place);
            self.queue = Arc::new(queue);
            self.list.update(cx, |list, cx| {
                let mut songs = list.songs().to_vec();
                let song = songs.remove(from);
                songs.insert(to, song);
                list.show(songs, cx);
            });
            self.tell_rows(cx);
        }
        cx.notify();
    }

    /// Takes the song of this row out of the queue, or all the chosen ones.
    fn remove(&self, row: usize, chosen: &[String], cx: &mut Context<Self>) {
        let songs = self.queue.songs.iter().enumerate().map(|(at, song)| (at, song.clone()));
        let gone = match self.places.get(row) {
            // A song that is there twice leaves the place it was asked at.
            Some(place) if chosen.len() < 2 => songs.filter(|(at, _)| at == place).collect(),
            _ => songs.filter(|(_, song)| chosen.contains(song)).collect(),
        };
        self.parts.deck.read(cx).press(Press::RemoveFromQueue(gone));
        self.parts.selection.update(cx, |selection, cx| selection.clear(cx));
    }

    fn clear(&self, cx: &mut Context<Self>) {
        self.parts.deck.read(cx).press(Press::ClearQueue);
        let said = cx.global::<Words>().t("currentQueuePage.queueCleared");
        self.parts.tell(notice("clearQueue", said).icon("check"), cx);
    }

    fn mix(&self, cx: &mut Context<Self>) {
        self.parts.deck.read(cx).press(Press::MixQueue);
        self.scroll.to_top();
        let said = cx.global::<Words>().t("currentQueuePage.queueShuffleSuccess");
        self.parts.tell(notice("shuffleQueue", said).icon("shuffle"), cx);
    }

    /// Brings the song that plays to the middle, as soon as the list has a place on the screen.
    fn center(&mut self, window: &mut Window) {
        if !self.is_to_center || !self.is_read {
            return;
        }
        let Some(row) = self.current_row() else {
            self.is_to_center = false;
            return;
        };
        self.is_to_center = !self.scroll.center(css(ROW) * row as f32, css(ROW));
        if self.is_to_center {
            window.request_animation_frame();
        }
    }

    /// The length of the songs from this row on.
    fn length(&self, from: usize, cx: &App) -> i64 {
        self.list.read(cx).songs().iter().skip(from).map(|song| song.duration_ms).sum()
    }

    fn header(&self, cx: &mut Context<Self>) -> TitleContainer {
        let words = cx.global::<Words>();
        let is_empty = self.queue.songs.is_empty();
        let is_choosing = self.parts.selection.read(cx).is_on(Kind::Songs);
        let shuffle = Button::new("queue-shuffle")
            .label(words.t("currentQueuePage.shuffleQueue"))
            .icon("shuffle")
            .disabled(is_empty)
            .on_click(cx.listener(|page, _, _, cx| page.mix(cx)));
        let select = Button::new("songs-select")
            .icon(if is_choosing { "remove_done" } else { "checklist" })
            .active(is_choosing)
            .disabled(is_empty)
            .tooltip(words.t(if is_choosing { "common.unselectAll" } else { "common.select" }))
            .on_click(cx.listener(|page, _, _, cx| {
                page.parts.selection.update(cx, |selection, cx| selection.toggle_mode(Kind::Songs, cx));
            }));
        let (sign, said) = if self.is_following {
            ("flash_off", "currentQueuePage.disableAutoScrolling")
        } else {
            ("flash_on", "currentQueuePage.enableAutoScrolling")
        };
        let follow = Button::new("queue-follow")
            .icon(sign)
            .active(self.is_following)
            .disabled(is_empty)
            .tooltip(words.t(said))
            .on_click(cx.listener(|page, _, _, cx| {
                page.is_following = !page.is_following;
                page.is_to_center = page.is_following;
                cx.notify();
            }));
        let header = TitleContainer::new(words.t("currentQueuePage.queue"));
        let header = header.button(shuffle).icon_button(select).icon_button(follow);
        if is_empty {
            return header;
        }
        let left = words.length(self.length(self.current_row().unwrap_or(0), cx));
        let left = words.with("currentQueuePage.durationRemaining", &Options::new().text("duration", &*left));
        let count = words.count("common.songWithCount", self.list.read(cx).songs().len());
        let page = cx.weak_entity();
        header.meta(format!("{count}, {left}")).overflow(move |cx| menu(&page, cx))
    }
}

/// The acts without a button of their own.
fn menu(page: &WeakEntity<QueuePage>, cx: &App) -> Menu {
    let words = cx.global::<Words>();
    let (to_center, to_clear) = (page.clone(), page.clone());
    let center = MenuItem::new(words.t("currentQueuePage.scrollToCurrentPlayingSong"), move |_, cx| {
        let _ = to_center.update(cx, |page, cx| {
            page.is_to_center = true;
            cx.notify();
        });
    });
    let clear = MenuItem::new(words.t("currentQueuePage.clearQueue"), move |_, cx| {
        let _ = to_clear.update(cx, |page, cx| page.clear(cx));
    });
    Menu::new().item(center.icon("vertical_align_center")).item(clear.icon("clear_all").danger())
}

fn leave(page: &WeakEntity<QueuePage>, row: usize, chosen: &[String], cx: &App) -> MenuItem {
    let (page, chosen) = (page.clone(), chosen.to_vec());
    let item = MenuItem::new(cx.global::<Words>().t("common.removeFromQueue"), move |_, cx| {
        let _ = page.update(cx, |page, cx| page.remove(row, &chosen, cx));
    });
    item.icon("remove_circle_outline")
}

/// What the reasons depend on; none while they are not shown.
fn terms(deck: &Deck) -> Option<Steering> {
    let bar = deck.bar();
    bar.shows_reasons().then(|| bar.steering.clone())
}

impl PageView for QueuePage {
    fn select_all(&mut self, cx: &mut Context<Self>) {
        self.list.update(cx, |list, cx| list.select_all(cx));
    }
}

impl Render for QueuePage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.is_stale {
            self.read(cx);
        }
        self.center(window);
        if self.list.read(cx).is_carrying(cx) {
            self.scroll.pull(window);
        }
        let page = div()
            .flex()
            .flex_col()
            .size_full()
            .pl(css(26.0))
            .pr(tw(4.0))
            .pt(tw(5.0))
            .child(self.header(cx).settled(motion::settled(self.scroll.handle(), cx)));
        if self.queue.songs.is_empty() {
            let empty = EmptyState::new("queue_music", cx.global::<Words>().t("currentQueuePage.empty"));
            return page.child(div().flex_1().min_h_0().mt(tw(5.0)).flex().flex_col().justify_center().child(empty));
        }
        let length = self.length(0, cx);
        page.child(source::panel(self.origin.as_ref(), length, &self.parts, cx))
            .children(steering::chips(&self.parts, window, cx))
            .child(div().flex_1().min_h_0().child(self.scroll.show("queue-scroll", self.list.clone(), cx)))
    }
}
