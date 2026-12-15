//! The player as every part of the window reaches it: what it shows now and what is asked of it.

use gpui_kit::Context;

use crate::data::Library;
use crate::player::{Bar, Live, Press};

/// Whoever draws the player observes this entity; it changes with the player.
pub struct Deck {
    /// The player, when the profile was opened to play from; without it nothing answers.
    live: Option<Live>,
    bar: Bar,
}

impl Deck {
    /// Shows this player, or the profile's saved song at rest without one. The player stops, with
    /// everything kept, as the application quits or the window goes.
    pub fn new(library: &Library, live: Option<Live>, cx: &mut Context<Self>) -> Self {
        let bar = live.as_ref().map_or_else(|| Bar::saved(library), Live::bar);
        cx.on_app_quit(|deck, _| {
            deck.stop();
            async {}
        })
        .detach();
        Self { live, bar }
    }

    /// Follows the player for as long as both are there.
    pub fn keep_up(&self, cx: &mut Context<Self>) {
        let Some(changed) = self.live.as_ref().map(Live::changed) else { return };
        cx.spawn(async move |deck, cx| while changed.recv().await.is_ok() && deck.update(cx, Self::follow).is_ok() {})
            .detach();
    }

    pub fn bar(&self) -> &Bar {
        &self.bar
    }

    pub fn live(&self) -> Option<&Live> {
        self.live.as_ref()
    }

    /// Takes the player's state as it is now.
    pub fn follow(&mut self, cx: &mut Context<Self>) {
        if let Some(live) = &self.live {
            self.bar = live.bar();
            cx.notify();
        }
    }

    pub fn press(&self, press: Press) {
        if let Some(live) = &self.live {
            live.press(press);
        }
    }

    /// Jumps within the song; the bar shows the new place at once, before the player answers.
    pub fn seek(&mut self, seconds: f64, cx: &mut Context<Self>) {
        if let Some(song) = &mut self.bar.song {
            song.position_ms = (seconds * 1000.0) as i64;
            cx.notify();
        }
        self.press(Press::Seek(seconds));
    }

    /// Stops the player and waits until it has kept everything.
    pub fn stop(&mut self) {
        self.live = None;
    }
}
