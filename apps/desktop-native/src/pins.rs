//! The playlists pinned to the sidebar (`other/pinnedPlaylists.ts`): a list of ids among the
//! preferences of the profile, so it goes where the profile goes.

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
}

impl Pins {
    pub fn new(deck: Entity<Deck>, shelf: &Entity<Shelf>, cx: &mut Context<Self>) -> Self {
        cx.subscribe(shelf, |pins, _, Changed(batch), cx| {
            if batch.refreshes_playlists() {
                pins.read(cx);
            }
        })
        .detach();
        let mut pins = Self { deck, pinned: Vec::new() };
        pins.read(cx);
        pins
    }

    pub fn pinned(&self) -> &[Pinned] {
        &self.pinned
    }

    /// Pins the playlist after the others, or unpins it.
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
            None if deck.profile().as_os_str().is_empty() => Ok(Vec::new()),
            None => data::pinned_of(deck.profile()),
        };
        self.pinned = pinned.unwrap_or_else(|error| {
            log::warn!("{error}");
            Vec::new()
        });
        cx.notify();
    }
}
