//! The playlists the user pinned: to the top of their page, the same on every device, and to the
//! sidebar of this one (`other/pinnedPlaylists.ts`), a list of ids among the preferences.

use std::path::PathBuf;

use gpui_kit::{Context, Entity};

use crate::covers::Stock;
use crate::data;
use crate::deck::Deck;
use crate::shelf::{Changed, Shelf};

/// A playlist as a line of a list shows it.
#[derive(Debug, Clone, PartialEq)]
pub struct Pinned {
    pub id: String,
    pub name: String,
    pub cover: Option<PathBuf>,
}

impl Pinned {
    /// The picture of a playlist without its own.
    pub fn stock(&self) -> Stock {
        match self.id.as_str() {
            "Favorites" => Stock::Favorites,
            "History" => Stock::History,
            "Rediscover" => Stock::Rediscover,
            _ => Stock::Playlist,
        }
    }
}

/// Whoever shows the pins or offers to change them observes this entity.
pub struct Pins {
    deck: Entity<Deck>,
    pinned: Vec<Pinned>,
    /// The ids of those at the top of their page.
    first: Vec<String>,
}

impl Pins {
    pub fn new(deck: Entity<Deck>, shelf: &Entity<Shelf>, cx: &mut Context<Self>) -> Self {
        cx.subscribe(shelf, |pins, _, Changed(batch), cx| {
            if batch.refreshes_playlists() {
                pins.read(cx);
            }
        })
        .detach();
        let mut pins = Self { deck, pinned: Vec::new(), first: Vec::new() };
        pins.read(cx);
        pins
    }

    /// Those of the sidebar.
    pub fn pinned(&self) -> &[Pinned] {
        &self.pinned
    }

    /// Whether the playlist stands at the top of their page.
    pub fn is_first(&self, playlist: &str) -> bool {
        self.first.iter().any(|id| id == playlist)
    }

    /// Pins these to the top of their page after the others, or unpins them when all of them are.
    pub fn toggle_first(&mut self, playlists: &[String], cx: &mut Context<Self>) {
        let mut first = std::mem::take(&mut self.first);
        if playlists.iter().all(|id| first.contains(id)) {
            first.retain(|id| !playlists.contains(id));
        } else {
            first.extend(playlists.iter().filter(|id| !first.contains(id)).cloned().collect::<Vec<_>>());
        }
        if let Some(live) = self.deck.read(cx).live() {
            live.pin_first(&first);
        }
        self.read(cx);
    }

    /// One at the top of their page takes the place of another.
    pub fn put_first(&mut self, held: &str, onto: &str, cx: &mut Context<Self>) {
        let place = |id: &str| self.first.iter().position(|pinned| pinned == id);
        let (Some(from), Some(to)) = (place(held), place(onto)) else { return };
        if from == to {
            return;
        }
        let id = self.first.remove(from);
        self.first.insert(to, id);
        if let Some(live) = self.deck.read(cx).live() {
            live.pin_first(&self.first);
        }
        self.read(cx);
    }

    /// Pins the playlist to the sidebar after the others, or unpins it.
    pub fn toggle(&mut self, playlist: &str, cx: &mut Context<Self>) {
        if let Some(live) = self.deck.read(cx).live() {
            live.toggle_pin(playlist);
        }
        self.read(cx);
    }

    fn read(&mut self, cx: &mut Context<Self>) {
        let deck = self.deck.read(cx);
        let pinned = match deck.live() {
            Some(live) => live.pinned(),
            None if deck.profile().as_os_str().is_empty() => Ok(Default::default()),
            None => data::pinned_of(deck.profile()),
        };
        (self.pinned, self.first) = pinned.unwrap_or_else(|error| {
            log::warn!("{error}");
            Default::default()
        });
        cx.notify();
    }
}
