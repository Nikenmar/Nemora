//! What the games ask of the player behind the window: the duels the user has earned, and a voice.

use std::path::Path;
use std::sync::Arc;

use gpui_kit::{AppContext, RenderImage, Task};
use nemora_app::duels::{Found, Search, use_up};
use nemora_app::model::Model;
use nemora_shell::music::Keys;
use nemora_shell::native::Native;

use super::Live;
use crate::covers::{CoverCache, Stock};
use crate::duels::{self, Pair};
use crate::games::voice::OpenVoice;
use crate::shelf::{Reader, Store};

/// A duel with the covers of its songs, as large as they are shown.
pub type Dealt = (Pair, [Option<Arc<RenderImage>>; 2]);

impl Live {
    /// The voice of the games is opened so, not on the default device.
    pub fn with_games_voice(mut self, open: OpenVoice) -> Self {
        self.games_voice = open;
        self
    }

    pub fn games_voice(&self) -> OpenVoice {
        Arc::clone(&self.games_voice)
    }

    /// The next duel: the first of those earned that can still be played, or else one of any songs,
    /// which may teach Smart Shuffle. The covers are made ready with sides of so many pixels.
    pub fn next_duel(&self, side: u32, cx: &gpui_kit::App) -> Task<Result<Option<Dealt>, String>> {
        let (keys, store) = (self.music.keys(), Store::Live(self.host.clone()));
        let teaches = !self.bar().settings.is_on("isTeachingDuelsDisabled");
        cx.background_spawn(async move {
            let found = store.read(|reader| match earned(&keys, reader) {
                Some(pair) => Ok(Some(pair)),
                None => duels::draw(reader, None, teaches),
            })?;
            let cover = |file: Option<&Path>| CoverCache::shrunk(file, Stock::Song, side);
            Ok(found.map(|pair| {
                let covers = [0, 1].map(|at: usize| cover(pair.sides[at].cover.as_deref()));
                (pair, covers)
            }))
        })
    }

    /// The duel made for this song is played or skipped.
    pub fn duel_is_over(&self, song: String) {
        self.music.act(move |playback, desk| playback.with_model(|model| use_up(model, &song), desk));
    }
}

/// The first duel earned that can still be played.
fn earned(keys: &Keys<Native>, reader: &Reader) -> Option<Pair> {
    let mut search = with_model(keys, Search::begin)??;
    loop {
        let pair = duels::draw(reader, Some(search.song()), false);
        if let Err(error) = &pair {
            log::warn!("an earned duel: {error}");
        }
        match with_model(keys, move |model| search.answered(pair, model))? {
            Found::Duel(pair) => return Some(pair),
            Found::Next(next) => search = next,
            Found::Nothing => return None,
        }
    }
}

/// Does this with the saved state on the player's thread and waits for it.
fn with_model<T: Send + 'static>(keys: &Keys<Native>, act: impl FnOnce(&mut Model) -> T + Send + 'static) -> Option<T> {
    let (answer, asked) = async_channel::bounded(1);
    keys.act(move |playback, desk| {
        let _ = answer.try_send(playback.with_model(act, desk));
    });
    asked.recv_blocking().ok()
}
