//! The player the application drives (`other/player.ts` of 3.0.5): it keeps what the engine plays as
//! one track with a position, tells the engine which song follows, and takes that song over when the
//! engine has moved on to it by itself, so nothing is lost at the join.
//!
//! It owns no clock, no thread and no sound. The owner passes a [`Host`]: the engine's controls, the
//! time, the song that follows in the queue, and what happens on each [`Media`] event. Work for
//! later waits inside: after every call the owner runs [`Player::wake`] when
//! [`Player::wakes_at`] comes.

/// How long a queued track may play on its own before it has to be taken over, in milliseconds.
const ADOPT_WITHIN: f64 = 5000.0;
/// How long a track taken over keeps sounding while it is decided whether it plays: pausing it at
/// once and resuming a moment later is heard as a fade.
const ADOPT_PLAY_GRACE: f64 = 1500.0;

/// What the engine reports; `token` is the one its track was loaded or queued with.
#[derive(Debug, Clone, PartialEq)]
pub enum EngineEvent {
    Loaded {
        token: u64,
        duration: f64,
    },
    Playing {
        token: u64,
        position: f64,
    },
    Paused {
        token: u64,
        position: f64,
    },
    Position {
        token: u64,
        position: f64,
    },
    Seeked {
        token: u64,
        position: f64,
    },
    /// The track played to its end; `next` is the queued track already playing, if there is one.
    Ended {
        token: u64,
        next: Option<u64>,
    },
    Error {
        token: u64,
        message: String,
    },
}

impl EngineEvent {
    fn token(&self) -> u64 {
        match self {
            EngineEvent::Loaded { token, .. }
            | EngineEvent::Playing { token, .. }
            | EngineEvent::Paused { token, .. }
            | EngineEvent::Position { token, .. }
            | EngineEvent::Seeked { token, .. }
            | EngineEvent::Ended { token, .. }
            | EngineEvent::Error { token, .. } => *token,
        }
    }
}

/// What the player tells the application, as a media element names it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Media {
    /// A new track is being loaded; nothing is known of it yet.
    LoadStart,
    /// The length is known, or has changed.
    DurationChange,
    /// The track can be played and sought.
    Ready,
    Play,
    Pause,
    /// The position has moved by playing.
    Time,
    Seeking,
    Seeked,
    Ended,
    Error,
    SpeedChange,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReverbSize {
    Room,
    Hall,
    Vast,
}

/// The commands of the audio engine. One fails when there is no engine to take it.
pub trait Engine {
    fn load(&mut self, token: u64, source: &str, play: bool, at: f64) -> Result<(), String>;
    /// Answers the source the song will be loaded from, so that it is recognised then; `None` when
    /// there is no such song.
    fn queue_next(&mut self, token: u64, song_id: Option<&str>) -> Result<Option<String>, String>;
    fn play(&mut self) -> Result<(), String>;
    fn pause(&mut self) -> Result<(), String>;
    fn seek(&mut self, seconds: f64) -> Result<(), String>;
    fn stop(&mut self) -> Result<(), String>;
    fn set_speed(&mut self, speed: f64) -> Result<(), String>;
    fn set_varispeed(&mut self, factor: f64) -> Result<(), String>;
    fn set_reverb(&mut self, amount: f64, size: ReverbSize) -> Result<(), String>;
    /// `percent` is the slider's place, 0 to 100; the engine applies the taper.
    fn set_volume(&mut self, percent: f64, muted: bool) -> Result<(), String>;
    /// The gain of each band in dB ([`crate::equalizer::BANDS`]).
    fn set_equalizer(&mut self, gains: [f64; 10]) -> Result<(), String>;
}

/// What the player needs of its owner.
pub trait Host {
    type Engine: Engine;

    fn engine(&mut self) -> &mut Self::Engine;
    /// Milliseconds from a fixed moment.
    fn now(&self) -> f64;
    /// The song after the current one, as it will be chosen when this one ends; the current song
    /// itself when it repeats.
    fn next_song(&self) -> Option<String>;
    fn media(&mut self, player: &mut Player, event: Media);
}

/// The song the engine is told to continue with, and what it has said about it since.
#[derive(Debug, Clone, PartialEq)]
struct Queued {
    token: u64,
    source: String,
    /// The engine has moved on to it: the previous track ended.
    started: bool,
    duration: Option<f64>,
    position: f64,
    position_at: f64,
    playing: bool,
}

#[derive(Debug, Clone, PartialEq)]
enum Task {
    Tell(Media),
    LoadFailed { token: u64, message: String },
    AdoptedReady { token: u64, playing: bool },
    PauseUnlessAsked { token: u64 },
    StopUnadopted { token: u64 },
    QueueNext,
}

#[derive(Debug, Clone, PartialEq)]
struct Later {
    /// `None` runs before anything that has a time.
    due: Option<f64>,
    task: Task,
}

#[derive(Debug, Clone)]
pub struct Player {
    token: u64,
    last_token: u64,
    queued: Option<Queued>,
    /// Token and song of the last queue request, so an unchanged queue is not sent again.
    queued_for: Option<(u64, Option<String>)>,
    /// An adopted track nobody asked to play is paused.
    play_requested: bool,
    source: String,
    position: f64,
    position_at: f64,
    duration: Option<f64>,
    paused: bool,
    ended: bool,
    seeking: bool,
    ready: bool,
    error: Option<String>,
    speed: f64,
    varispeed: f64,
    later: Vec<Later>,
}

fn without_query(source: &str) -> &str {
    source.split(['?', '#']).next().unwrap_or(source)
}

impl Default for Player {
    fn default() -> Self {
        Self::new()
    }
}

impl Player {
    pub fn new() -> Self {
        Self {
            token: 0,
            last_token: 0,
            queued: None,
            queued_for: None,
            play_requested: false,
            source: String::new(),
            position: 0.0,
            position_at: 0.0,
            duration: None,
            paused: true,
            ended: false,
            seeking: false,
            ready: false,
            error: None,
            speed: 1.0,
            varispeed: 1.0,
            later: Vec::new(),
        }
    }

    pub fn source(&self) -> &str {
        &self.source
    }

    /// The length in seconds, once the engine has said it.
    pub fn duration(&self) -> Option<f64> {
        self.duration
    }

    pub fn paused(&self) -> bool {
        self.paused
    }

    pub fn ended(&self) -> bool {
        self.ended
    }

    pub fn seeking(&self) -> bool {
        self.seeking
    }

    /// Whether the track can be played and sought.
    pub fn ready(&self) -> bool {
        self.ready
    }

    /// Why the engine refused the track.
    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    pub fn speed(&self) -> f64 {
        self.speed
    }

    pub fn varispeed(&self) -> f64 {
        self.varispeed
    }

    /// Where the track is, in seconds, running on between the engine's reports.
    pub fn position(&self, now: f64) -> f64 {
        if self.paused || self.seeking {
            return self.position;
        }
        let at = self.position + (now - self.position_at) / 1000.0 * self.speed * self.varispeed;
        self.duration.map_or(at, |length| at.min(length))
    }

    fn set_position(&mut self, position: f64, now: f64) {
        self.position = position;
        self.position_at = now;
    }

    fn fail(&mut self, message: String, host: &mut impl Host) {
        self.error = Some(message);
        host.media(self, Media::Error);
    }

    // ----- what the engine says ------------------------------------------------------------------

    pub fn on_engine(&mut self, event: EngineEvent, host: &mut impl Host) {
        let now = host.now();
        if self.queued.as_ref().is_some_and(|queued| queued.token == event.token()) {
            return self.on_queued(&event, now);
        }
        if event.token() != self.token {
            return;
        }
        match event {
            EngineEvent::Loaded { duration, .. } => {
                self.duration = Some(duration).filter(|length| length.is_finite());
                let was_ready = std::mem::replace(&mut self.ready, true);
                host.media(self, Media::DurationChange);
                // A track taken over is ready already; only its length was still unknown.
                if !was_ready {
                    host.media(self, Media::Ready);
                }
                self.queue_next(host);
            }
            EngineEvent::Playing { position, .. } => {
                let was_paused = std::mem::replace(&mut self.paused, false);
                self.ended = false;
                self.set_position(position, now);
                if was_paused {
                    host.media(self, Media::Play);
                }
            }
            EngineEvent::Paused { position, .. } => {
                self.paused = true;
                self.set_position(position, now);
                host.media(self, Media::Pause);
            }
            EngineEvent::Position { position, .. } => {
                if !self.seeking {
                    self.set_position(position, now);
                }
                host.media(self, Media::Time);
            }
            EngineEvent::Seeked { position, .. } => {
                self.seeking = false;
                self.set_position(position, now);
                host.media(self, Media::Seeked);
                host.media(self, Media::Time);
            }
            EngineEvent::Ended { next, .. } => {
                // Marked before anybody hears of the end: a song that repeats rewinds right there.
                if next.is_some() && self.queued.as_ref().map(|queued| queued.token) == next {
                    self.queued_started(now);
                }
                self.paused = true;
                self.ended = true;
                self.set_position(self.duration.unwrap_or(self.position), now);
                host.media(self, Media::Time);
                host.media(self, Media::Pause);
                host.media(self, Media::Ended);
            }
            EngineEvent::Error { message, .. } => self.fail(message, host),
        }
    }

    /// The engine moved on to the queued track, from the frame after the last one of this track.
    fn queued_started(&mut self, now: f64) {
        let playing = !self.paused;
        let Some(queued) = self.queued.as_mut() else { return };
        queued.started = true;
        queued.playing = playing;
        queued.position = 0.0;
        queued.position_at = now;
        let token = queued.token;
        // An application that does not move on (its queue changed at the very end) must not leave
        // the engine playing a song nobody chose.
        self.forget_unadopted();
        self.later.push(Later { due: Some(now + ADOPT_WITHIN), task: Task::StopUnadopted { token } });
    }

    fn forget_unadopted(&mut self) {
        self.later.retain(|later| !matches!(later.task, Task::StopUnadopted { .. }));
    }

    fn on_queued(&mut self, event: &EngineEvent, now: f64) {
        let Some(queued) = self.queued.as_mut() else { return };
        match *event {
            EngineEvent::Loaded { duration, .. } => {
                queued.duration = Some(duration).filter(|length| length.is_finite())
            }
            EngineEvent::Playing { position, .. }
            | EngineEvent::Paused { position, .. }
            | EngineEvent::Position { position, .. }
            | EngineEvent::Seeked { position, .. } => {
                match event {
                    EngineEvent::Playing { .. } => queued.playing = true,
                    EngineEvent::Paused { .. } => queued.playing = false,
                    _ => {}
                }
                queued.position = position;
                queued.position_at = now;
            }
            EngineEvent::Ended { .. } | EngineEvent::Error { .. } => self.queued = None,
        }
    }

    // ----- the song that follows -----------------------------------------------------------------

    /// Keeps the engine's queued track in step with the application's queue. To be called whenever
    /// what [`Host::next_song`] answers may have changed.
    pub fn queue_next(&mut self, host: &mut impl Host) {
        // Between an end and the move on, the queue already names the song after the next.
        if !self.ready || self.ended || self.queued.as_ref().is_some_and(|queued| queued.started) {
            return;
        }
        let song = if self.source.is_empty() || self.error.is_some() { None } else { host.next_song() };
        let wanted = (self.token, song);
        if self.queued_for.as_ref() == Some(&wanted) {
            return;
        }
        let song = wanted.1.clone();
        self.queued_for = Some(wanted);
        let Some(song) = song else {
            if self.queued.take().is_some() {
                let _ = host.engine().queue_next(0, None);
            }
            return;
        };
        self.last_token += 1;
        let token = self.last_token;
        self.queued = host.engine().queue_next(token, Some(&song)).ok().flatten().map(|source| Queued {
            token,
            source: without_query(&source).to_owned(),
            started: false,
            duration: None,
            position: 0.0,
            position_at: host.now(),
            playing: false,
        });
    }

    /// Takes over the queued track the engine already plays, if the application moves to it.
    ///
    /// A rewind (a song that repeats) keeps playing, as a seek does. A new source goes through the
    /// steps of a load: nothing is ready and nothing plays until [`Media::Ready`], where the
    /// application asks for play. The engine keeps sounding meanwhile; when nobody asks, the track
    /// is paused.
    fn adopt(&mut self, source: &str, rewind: bool, now: f64) -> bool {
        let Some(queued) = self.queued.take_if(|queued| queued.started && queued.source == without_query(source))
        else {
            return false;
        };
        self.forget_unadopted();
        self.token = queued.token;
        self.source = source.to_owned();
        self.duration = queued.duration;
        self.error = None;
        self.ended = false;
        self.seeking = false;
        let elapsed = if queued.playing { (now - queued.position_at) / 1000.0 } else { 0.0 };
        self.set_position(queued.position + elapsed, now);
        self.tell_later(Media::LoadStart, now);
        if rewind {
            self.ready = true;
            self.paused = !queued.playing;
            self.tell_later(Media::DurationChange, now);
            self.tell_later(Media::Ready, now);
            if queued.playing {
                self.tell_later(Media::Play, now);
            }
        } else {
            self.ready = false;
            self.paused = true;
            let task = Task::AdoptedReady { token: queued.token, playing: queued.playing };
            self.later.push(Later { due: Some(now), task });
        }
        self.later.push(Later { due: Some(now), task: Task::QueueNext });
        true
    }

    // ----- what the application asks -------------------------------------------------------------

    /// Plays from another source; an empty one stops.
    pub fn set_source(&mut self, source: &str, host: &mut impl Host) {
        let now = host.now();
        if !source.is_empty() && self.adopt(source, false, now) {
            return;
        }
        self.last_token += 1;
        self.token = self.last_token;
        self.queued = None;
        self.forget_unadopted();
        self.source = source.to_owned();
        self.duration = None;
        self.ready = false;
        self.error = None;
        self.ended = false;
        self.paused = true;
        self.set_position(0.0, now);
        if source.is_empty() {
            let _ = host.engine().stop();
            return;
        }
        self.tell_later(Media::LoadStart, now);
        self.load(false, 0.0, host);
    }

    fn load(&mut self, play: bool, at: f64, host: &mut impl Host) {
        let token = self.token;
        if let Err(message) = host.engine().load(token, &self.source, play, at) {
            self.later.push(Later { due: None, task: Task::LoadFailed { token, message } });
        }
    }

    /// Loads an ended track again: it has left the engine.
    fn reload(&mut self, at: f64, play: bool, host: &mut impl Host) {
        self.ended = false;
        // A load replaces whatever the engine had queued or moved on to.
        self.queued = None;
        self.queued_for = None;
        self.forget_unadopted();
        self.load(play, at, host);
    }

    pub fn play(&mut self, host: &mut impl Host) -> Result<(), String> {
        if self.source.is_empty() {
            return Err("No source".to_owned());
        }
        self.play_requested = true;
        if self.ended {
            self.reload(0.0, true, host);
            return Ok(());
        }
        host.engine().play()
    }

    pub fn pause(&mut self, host: &mut impl Host) -> Result<(), String> {
        host.engine().pause()
    }

    pub fn seek(&mut self, seconds: f64, host: &mut impl Host) {
        if self.source.is_empty() || !seconds.is_finite() {
            return;
        }
        let now = host.now();
        let target = seconds.max(0.0);
        // A song that repeats rewinds when it has ended: the engine already plays it again.
        if target < 1.0 && self.ended {
            let source = self.source.clone();
            if self.adopt(&source, true, now) {
                return;
            }
        }
        self.seeking = true;
        self.set_position(target, now);
        self.tell_later(Media::Seeking, now);
        if self.ended {
            self.reload(target, false, host);
            self.seeking = false;
            self.tell_later(Media::Seeked, now);
            self.tell_later(Media::Time, now);
            return;
        }
        let _ = host.engine().seek(target);
    }

    /// Speed with the pitch kept, 0.25 to 4.
    pub fn set_speed(&mut self, speed: f64, host: &mut impl Host) {
        let speed = if speed.is_finite() { speed.clamp(0.25, 4.0) } else { 1.0 };
        if speed == self.speed {
            return;
        }
        let now = host.now();
        // The position runs on at the new speed from here.
        self.set_position(self.position(now), now);
        self.speed = speed;
        let _ = host.engine().set_speed(speed);
        self.tell_later(Media::SpeedChange, now);
    }

    /// Speed with the pitch going with it.
    pub fn set_varispeed(&mut self, factor: f64, host: &mut impl Host) {
        let factor = if factor.is_finite() { factor.clamp(0.5, 2.0) } else { 1.0 };
        if factor == self.varispeed {
            return;
        }
        let now = host.now();
        self.set_position(self.position(now), now);
        self.varispeed = factor;
        let _ = host.engine().set_varispeed(factor);
        self.tell_later(Media::SpeedChange, now);
    }

    /// `amount` from 0 (off) to 1.
    pub fn set_reverb(&self, amount: f64, size: ReverbSize, host: &mut impl Host) {
        let _ = host.engine().set_reverb(amount.clamp(0.0, 1.0), size);
    }

    // ----- later ---------------------------------------------------------------------------------

    fn tell_later(&mut self, event: Media, now: f64) {
        self.later.push(Later { due: Some(now), task: Task::Tell(event) });
    }

    /// When [`Player::wake`] has something to do; a moment that has passed means at once.
    pub fn wakes_at(&self) -> Option<f64> {
        self.later.iter().map(|later| later.due.unwrap_or(f64::MIN)).min_by(f64::total_cmp)
    }

    /// Does what has waited for this moment, in the order it was due.
    pub fn wake(&mut self, host: &mut impl Host) {
        let now = host.now();
        while let Some(at) = self.wakes_at().filter(|at| *at <= now) {
            let first = self.later.iter().position(|later| later.due.unwrap_or(f64::MIN) == at);
            let Some(first) = first else { return };
            match self.later.remove(first).task {
                Task::Tell(event) => host.media(self, event),
                Task::LoadFailed { token, message } => self.on_engine(EngineEvent::Error { token, message }, host),
                Task::AdoptedReady { token, playing } => {
                    if self.token != token {
                        continue;
                    }
                    self.ready = true;
                    self.play_requested = false;
                    host.media(self, Media::DurationChange);
                    host.media(self, Media::Ready);
                    if playing {
                        let due = Some(host.now() + ADOPT_PLAY_GRACE);
                        self.later.push(Later { due, task: Task::PauseUnlessAsked { token } });
                    }
                }
                Task::PauseUnlessAsked { token } => {
                    if self.token == token && !self.play_requested {
                        let _ = host.engine().pause();
                    }
                }
                Task::StopUnadopted { token } => {
                    if self.queued.take_if(|queued| queued.token == token).is_some() {
                        let _ = host.engine().stop();
                    }
                }
                Task::QueueNext => self.queue_next(host),
            }
        }
    }
}
