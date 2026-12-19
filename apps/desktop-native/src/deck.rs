//! The player as every part of the window reaches it: what it shows now and what is asked of it.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use async_channel::Receiver;
use gpui_kit::{App, Context};
use nemora_app::lyrics::SongLyrics;
use nemora_app::sound::{Change, Unit};
use nemora_core::shuffle::Explanation;
use nemora_shell::system::read_power_state;

use crate::data::{self, Library};
use crate::player::{Bar, Live, LyricsLook, Press};

/// Whoever draws the player observes this entity; it changes with the player.
pub struct Deck {
    /// The player, when the profile was opened to play from; without it nothing answers.
    live: Option<Live>,
    bar: Bar,
    profile: PathBuf,
    /// Where a song that was asked for is to begin, once it is the one that plays.
    begins: Option<Begins>,
}

struct Begins {
    song: String,
    seconds: f64,
    asked: Instant,
}

/// A song that has not come by then is not waited for.
const BEGINS_WITHIN: Duration = Duration::from_secs(4);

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
        Self { live, bar, profile: library.profile.clone(), begins: None }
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

    /// What the player would say next, for the stand, whose window has none: `play`, `like`, or the
    /// title of the song that plays now.
    #[cfg(feature = "parity")]
    pub fn pretend(&mut self, says: &str, cx: &mut Context<Self>) {
        match says {
            "play" => self.bar.is_playing = !self.bar.is_playing,
            "like" => self.bar.is_liked = !self.bar.is_liked,
            title => match data::load(&self.profile, &Default::default(), Some(title), 0.0) {
                Ok(library) => {
                    let Bar { song, is_liked, is_known, .. } = Bar::saved(&library);
                    self.bar = Bar { song, is_liked, is_known, ..self.bar.clone() };
                }
                Err(message) => eprintln!("--input player:{title}: {message}"),
            },
        }
        cx.notify();
    }

    /// Whether the user prefers that nothing moves, with the power there is now.
    pub fn is_still(&self) -> bool {
        let preferences = self.bar.preferences;
        preferences.reduces_motion
            || preferences.reduces_motion_on_battery && read_power_state().is_ok_and(|power| power.is_on_battery_power)
    }

    pub fn live(&self) -> Option<&Live> {
        self.live.as_ref()
    }

    pub fn profile(&self) -> &Path {
        &self.profile
    }

    /// The place in the song at this moment, in seconds; the bar's goes by steps.
    pub fn position(&self) -> f64 {
        let saved = || self.bar.song.as_ref().map_or(0.0, |song| song.position_ms as f64 / 1000.0);
        self.live.as_ref().map_or_else(saved, Live::position)
    }

    /// The lyrics of the playing song, and then the same lyrics translated into `language` and in
    /// Latin letters, if the user prefers so. None for a song without a file.
    pub fn lyrics(&self, language: String, cx: &App) -> Option<Receiver<Option<SongLyrics>>> {
        let song = self.bar.song.as_ref()?;
        let path = song.path.as_deref()?;
        Some(match &self.live {
            Some(live) => live.lyrics(song.title.clone(), path, self.bar.preferences, language, cx),
            None => self.read_lyrics(&song.title, path),
        })
    }

    /// The lyrics the library keeps for a song, or those beside its file.
    pub fn saved_lyrics(&self, title: &str, path: &Path, cx: &App) -> Receiver<Option<SongLyrics>> {
        match &self.live {
            Some(live) => live.find_lyrics(title.to_owned(), path, LyricsLook::Saved, cx),
            None => self.read_lyrics(title, path),
        }
    }

    fn read_lyrics(&self, title: &str, path: &Path) -> Receiver<Option<SongLyrics>> {
        let (answer, asked) = async_channel::bounded(1);
        let found = data::lyrics(&self.profile, title, path).unwrap_or_else(|error| {
            log::warn!("{error}");
            None
        });
        let _ = answer.try_send(found);
        asked
    }

    /// Why Smart Shuffle plays these songs where it does; one nothing is known of is left out.
    pub fn explain(&self, songs: Vec<String>) -> Receiver<HashMap<String, Explanation>> {
        if let Some(live) = &self.live {
            return live.explain(songs);
        }
        let (answer, asked) = async_channel::bounded(1);
        let found = data::explain(&self.profile, &songs).unwrap_or_else(|error| {
            log::warn!("{error}");
            Vec::new()
        });
        let _ = answer.try_send(songs.into_iter().zip(found).collect());
        asked
    }

    /// Takes the player's state as it is now.
    pub fn follow(&mut self, cx: &mut Context<Self>) {
        if let Some(live) = &self.live {
            self.bar = live.bar();
            cx.notify();
        }
        let is_late = |begins: &mut Begins| begins.asked.elapsed() > BEGINS_WITHIN;
        self.begins.take_if(is_late);
        let is_ready = self.bar.is_playing && !self.bar.is_stalled;
        let song = self.bar.song.as_ref().filter(|_| is_ready).map(|song| song.id.as_str());
        if let Some(begins) = self.begins.take_if(|begins| song == Some(begins.song.as_str())) {
            self.seek(begins.seconds, cx);
        }
    }

    /// Plays a song from this place in it, the queue as it is.
    pub fn play_from(&mut self, song: String, seconds: f64, cx: &mut Context<Self>) {
        if self.bar.song.as_ref().is_some_and(|playing| playing.id == song) {
            self.seek(seconds, cx);
            if !self.bar.is_playing {
                self.press(Press::PlayPause);
            }
            return;
        }
        self.press(Press::Play(song.clone()));
        self.begins = Some(Begins { song, seconds, asked: Instant::now() });
    }

    pub fn press(&self, press: Press) {
        if let Some(live) = &self.live {
            live.press(press);
        }
    }

    /// Jumps within the song; the bar shows the new place at once, before the player answers.
    pub fn seek(&mut self, seconds: f64, cx: &mut Context<Self>) {
        if let Some(song) = &mut self.bar.song {
            song.position_ms = (seconds * 1000.0).round() as i64;
            cx.notify();
        }
        self.press(Press::Seek(seconds));
    }

    /// Moves the volume by so many points of 100.
    pub fn turn_volume(&mut self, by: f64, cx: &mut Context<Self>) {
        let volume = (self.bar.volume + by).clamp(0.0, 100.0);
        if volume.is_finite() {
            self.bar.volume = volume;
            cx.notify();
            self.press(Press::Volume(volume));
        }
    }

    /// Moves the place in the song by so many seconds, within its length.
    pub fn seek_by(&mut self, seconds: f64, cx: &mut Context<Self>) {
        let Some(song) = &self.bar.song else { return };
        let to = song.position_ms as f64 / 1000.0 + seconds;
        // As 3.0.5: forward only while that stays in the song, back as far as its start.
        if to < song.duration_ms as f64 / 1000.0 {
            self.seek(to.max(0.0), cx);
        }
    }

    /// Plays everything at this speed, from a quarter to four times its own; returns the speed taken.
    pub fn set_rate(&mut self, rate: f64, cx: &mut Context<Self>) -> f64 {
        let rate = (rate.clamp(0.25, 4.0) * 100.0).round() / 100.0;
        self.bar.rate = rate;
        cx.notify();
        self.press(Press::Rate(rate));
        rate
    }

    /// Changes the sound heard now; the panel shows it at once.
    pub fn set_sound(&mut self, change: Change, cx: &mut Context<Self>) {
        self.bar.sound.set(change);
        cx.notify();
        self.press(Press::Sound(change));
    }

    pub fn set_sound_unit(&mut self, unit: Unit, cx: &mut Context<Self>) {
        self.bar.sound.unit = unit;
        cx.notify();
        self.press(Press::SoundUnit(unit));
    }

    /// Stops the player and waits until it has kept everything.
    pub fn stop(&mut self) {
        self.live = None;
    }
}
