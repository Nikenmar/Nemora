//! The playing song's loudness and bands at the place it is at (`useAudioVisual.ts`), for whatever
//! moves with the music. The song is analysed on the first ask, and the profile keeps what came of it.

use gpui_kit::{AppContext, Context, Entity};
use nemora_app::outside::visuals::{Cache, Load};
use nemora_shell::visuals::envelope;

use crate::deck::Deck;

/// Whoever draws with it observes it: it changes when a song has been analysed.
pub struct Visuals {
    deck: Entity<Deck>,
    cache: Cache,
}

impl Visuals {
    pub fn new(deck: Entity<Deck>) -> Self {
        Self { deck, cache: Cache::default() }
    }

    /// The loudness, then the bands from low to high, each 0 to 1; none until the song is analysed,
    /// and for one that cannot be.
    pub fn frame(&mut self, cx: &mut Context<Self>) -> Option<Vec<f32>> {
        let deck = self.deck.read(cx);
        let song = deck.bar().song.as_ref()?;
        let path = song.path.clone()?;
        let (position, varispeed) = (deck.position(), deck.bar().sound.heard().applied().varispeed);
        let (track, load) = self.cache.get(&song.id);
        if let Some(load) = load {
            // A profile that is only read keeps nothing.
            let (profile, is_kept) = (deck.profile().to_owned(), deck.live().is_some());
            let read = {
                let song = load.song_id.clone();
                move || envelope(&profile, &song, &path.to_string_lossy(), is_kept)
            };
            Self::load(load, read, cx);
        }
        let mut frame = Vec::new();
        track.result()??.frame_at(position, varispeed, &mut frame);
        Some(frame)
    }

    fn load(load: Load, read: impl FnOnce() -> Vec<u8> + Send + 'static, cx: &mut Context<Self>) {
        cx.spawn(async move |visuals, cx| {
            let bytes = cx.background_spawn(async move { read() }).await;
            load.finish(Some(bytes));
            let _ = visuals.update(cx, |_, cx| cx.notify());
        })
        .detach();
    }
}

/// Moves `current` towards `goal`: quickly when it rises (`attack` seconds), slowly when it falls
/// (`release`). The first step, with no time before it, is there at once.
pub fn follow(current: f64, goal: f64, elapsed: f64, attack: f64, release: f64) -> f64 {
    if elapsed <= 0.0 {
        return goal;
    }
    let time = if goal > current { attack } else { release };
    current + (goal - current) * (1.0 - (-elapsed / time).exp())
}

/// The recent range of a band, so its bar uses its whole height: the peak falls and the floor rises
/// over a few seconds. A quiet song moves as much as a loud one.
#[derive(Debug, Clone, Copy)]
pub struct Range {
    floor: f64,
    peak: f64,
}

impl Default for Range {
    fn default() -> Self {
        Self { floor: 1.0, peak: 0.0 }
    }
}

impl Range {
    /// In seconds.
    const SETTLE: f64 = 3.0;

    /// Where `value` is between the floor and the peak, 0 to 1.
    pub fn read(&mut self, value: f64, elapsed: f64) -> f64 {
        let pull = if elapsed > 0.0 { 1.0 - (-elapsed / Self::SETTLE).exp() } else { 0.0 };
        self.peak = value.max(self.peak - (self.peak - value) * pull);
        self.floor = value.min(self.floor + (value - self.floor) * pull);
        let span = self.peak - self.floor;
        if span < 0.02 { 0.5 } else { (value - self.floor) / span }
    }
}

#[cfg(test)]
mod tests {
    use super::{Range, follow};

    #[test]
    fn it_rises_quickly_and_falls_slowly() {
        assert_eq!(follow(0.0, 1.0, 0.0, 0.03, 0.18), 1.0);
        let rise = follow(0.0, 1.0, 0.03, 0.03, 0.18);
        let fall = 1.0 - follow(1.0, 0.0, 0.03, 0.03, 0.18);
        assert!((rise - 0.632).abs() < 0.001 && (fall - 0.154).abs() < 0.001, "{rise} {fall}");
    }

    #[test]
    fn a_band_is_read_in_its_own_range() {
        let mut range = Range::default();
        assert_eq!(range.read(0.4, 0.0), 0.5);
        assert_eq!(range.read(0.6, 0.0), 1.0);
        assert_eq!(range.read(0.4, 0.0), 0.0);
        assert!((range.read(0.5, 0.0) - 0.5).abs() < 1e-9);
        // The peak comes down to a song that has gone quiet.
        for _ in 0..100 {
            range.read(0.41, 0.25);
        }
        assert_eq!(range.read(0.41, 0.25), 0.5);
    }
}
