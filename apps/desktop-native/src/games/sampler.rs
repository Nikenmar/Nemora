//! A song heard for a game: one at a time, whatever the player does meanwhile
//! (`nemora_app::excerpt`). The player is paused when a song starts here and is not taken up again.

use std::path::PathBuf;

use async_channel::Receiver;
use gpui_kit::{Context, Entity};
use nemora_app::excerpt::{Audition, Effect, Phase};
use nemora_audio::excerpt::Event;

use super::voice::{Order, Voice};
use crate::deck::Deck;
use crate::player::Press;

pub struct Sampler {
    audition: Audition,
    deck: Entity<Deck>,
    /// None over a profile that is only read.
    voice: Option<Voice>,
    /// The song asked for last, and its file.
    song: String,
    file: Option<PathBuf>,
    /// The player's, 0 to 100, and whether it is muted.
    volume: (f64, bool),
    events: Option<Receiver<Event>>,
}

impl Sampler {
    pub fn new(deck: Entity<Deck>, cx: &mut Context<Self>) -> Self {
        let (voice, events) = deck.read(cx).live().map(|live| Voice::new(live.games_voice())).unzip();
        cx.observe(&deck, |sampler, deck, cx| {
            let bar = deck.read(cx).bar();
            let volume = (bar.volume, bar.is_muted);
            if std::mem::replace(&mut sampler.volume, volume) != volume {
                let effect = sampler.audition.volume(volume.0, volume.1);
                sampler.act(effect, cx);
            }
        })
        .detach();
        let bar = deck.read(cx).bar();
        let volume = (bar.volume, bar.is_muted);
        Self { audition: Audition::default(), deck, voice, song: String::new(), file: None, volume, events }
    }

    /// Hears of the voice for as long as both are there.
    pub fn keep_up(&self, cx: &mut Context<Self>) {
        let Some(events) = self.events.clone() else { return };
        cx.spawn(async move |sampler, cx| {
            while let Ok(event) = events.recv().await {
                if sampler.update(cx, |sampler, cx| sampler.hear(event, cx)).is_err() {
                    return;
                }
            }
        })
        .detach();
    }

    /// Takes what the voice has told of so far.
    pub fn follow(&mut self, cx: &mut Context<Self>) {
        while let Some(event) = self.events.as_ref().and_then(|events| events.try_recv().ok()) {
            self.hear(event, cx);
        }
    }

    /// The song heard, or about to be.
    pub fn heard(&self) -> Option<&str> {
        matches!(self.audition.phase(), Phase::Preparing | Phase::Playing).then_some(self.song.as_str())
    }

    pub fn audition(&self) -> &Audition {
        &self.audition
    }

    /// The song, from the recognizable part of it, or silence when it is heard already.
    pub fn toggle(&mut self, song: &str, file: Option<PathBuf>, seconds: f64, cx: &mut Context<Self>) {
        (self.song, self.file) = (song.to_owned(), file);
        let effect = self.audition.duel(song, seconds);
        self.act(effect, cx);
    }

    /// A round of Song Guessr with this song. Its plays wait for [`measured`](Self::measured), which is
    /// given the number of the round back.
    pub fn begin(&mut self, song: &str, file: Option<PathBuf>, cx: &mut Context<Self>) -> u64 {
        (self.song, self.file) = (song.to_owned(), file);
        let (round, effect) = self.audition.begin_round(song);
        self.act(effect, cx);
        round
    }

    /// The seconds of silence the song begins with, and the moment of it to begin at, if it has one.
    pub fn measured(&mut self, round: u64, silence: f64, moment_ms: Option<i64>, cx: &mut Context<Self>) {
        let effect = self.audition.analysed(round, silence, moment_ms);
        self.act(effect, cx);
    }

    /// As much of the round's song as is open, from its beginning.
    pub fn play(&mut self, cx: &mut Context<Self>) {
        let effect = self.audition.play();
        self.act(effect, cx);
    }

    /// After so many attempts more of the song is open.
    pub fn attempted(&mut self, count: usize, cx: &mut Context<Self>) {
        let effect = self.audition.attempts(count);
        self.act(effect, cx);
    }

    /// The round is over.
    pub fn dismiss(&mut self, cx: &mut Context<Self>) {
        let effect = self.audition.dismiss();
        self.act(effect, cx);
    }

    pub fn stop(&mut self, cx: &mut Context<Self>) {
        let effect = self.audition.stop();
        self.act(effect, cx);
    }

    fn act(&mut self, effect: Effect, cx: &mut Context<Self>) {
        cx.notify();
        match effect {
            Effect::None => {}
            Effect::Stop => self.order(Order::Stop),
            Effect::Volume { percent, muted } => self.order(Order::Volume(percent, muted)),
            Effect::Start { token, start, length, pause_main, .. } => {
                let Some(path) = self.file.clone().filter(|_| self.voice.is_some()) else {
                    return self.audition.ended(token, true);
                };
                let deck = self.deck.read(cx);
                if pause_main && deck.bar().is_playing {
                    deck.press(Press::PlayPause);
                }
                self.order(Order::Volume(self.volume.0, self.volume.1));
                self.order(Order::Start { token, path, start, length });
            }
        }
    }

    fn order(&self, order: Order) {
        if let Some(voice) = &self.voice {
            voice.order(order);
        }
    }

    fn hear(&mut self, event: Event, cx: &mut Context<Self>) {
        match event {
            Event::Started { token, position }
            | Event::Position { token, position }
            | Event::Seeked { token, position } => self.audition.progress(token, position),
            Event::Ended { token } => self.audition.ended(token, false),
            Event::Stopped { token } => self.audition.ended(token, true),
            Event::Error { token, message } => {
                log::warn!("a song of a game cannot be heard: {message}");
                self.audition.ended(token, true);
            }
        }
        cx.notify();
    }
}
