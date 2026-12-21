//! The player: one thread that keeps the device buffer topped up from the current track, takes
//! commands, and reports what is heard. Positions are counted in frames the device has actually
//! taken, so they describe what the listener hears, not what was decoded.
//!
//! Gapless: the owner may queue the track that follows. Once the current track is decoded to its
//! end, the following one continues in the same buffer from the very next frame, and its events
//! begin when the device plays its first frame.

use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use crate::decode::DecodeError;
use crate::dsp::perceptual_gain;
use crate::output::{Control, Output};
use crate::source::Source;
use crate::stretch::SPEED_RANGE;
use crate::telemetry::{Telemetry, TelemetrySnapshot};
use crate::vari;

/// About how much audio waits in the device buffer.
const BUFFER_SECONDS: f64 = 0.2;
/// 1.x faded play and pause over 250 ms.
const FADE_SECONDS: f64 = 0.25;
/// The dip around a rebuilt stream (a varispeed change that cannot glide).
const DIP_SECONDS: f64 = 0.008;
const POSITION_EVERY: Duration = Duration::from_millis(250);
/// How often the player looks at the buffer: a fifth of it is played meanwhile.
const TURN: Duration = Duration::from_millis(40);
/// The same near the end of a track, whose moment its owner is told.
const LAST_TURN: Duration = Duration::from_millis(10);
/// How long a player with nothing to be heard keeps the device stream running before it stops it,
/// so a short pause resumes on a running stream. A resting device costs no wakeups at all.
const REST_AFTER: Duration = Duration::from_secs(30);

/// What the player tells its owner. `token` is the one given with the track's `Load`, so events of
/// a track replaced in the meantime can be told apart.
#[derive(Debug, Clone, PartialEq)]
pub enum Event {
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
    /// The track played to its end. `next` is the queued track that follows from the very next
    /// frame; its own `Loaded` and `Playing` come right after.
    Ended {
        token: u64,
        next: Option<u64>,
    },
    Error {
        token: u64,
        message: String,
    },
}

enum Command {
    Load { token: u64, path: PathBuf, play: bool, at: f64 },
    QueueNext { token: u64, path: Option<PathBuf> },
    Play,
    Pause,
    Seek(f64),
    Stop,
    Volume { percent: f64, muted: bool },
    Equalizer([f64; 10]),
    Speed(f64),
    Varispeed(f64),
    Reverb { amount: f64, size: crate::reverb::Size },
    Correction(Option<crate::parametric::Profile>),
    Shutdown,
}

pub struct Player {
    commands: Sender<Command>,
    telemetry: Arc<Telemetry>,
    thread: Option<JoinHandle<()>>,
}

impl Player {
    /// Opens the default device and starts the player thread.
    pub fn start(on_event: impl Fn(Event) + Send + 'static) -> Result<Self, String> {
        let telemetry = Arc::new(Telemetry::new());
        let output = Output::open_with_telemetry(Arc::clone(&telemetry))?;
        let (commands, receiver) = channel();
        let thread = std::thread::Builder::new()
            .name("nemora-player".into())
            .spawn(move || Engine::new(output, Box::new(on_event)).run(receiver))
            .map_err(|e| e.to_string())?;
        Ok(Self { commands, telemetry, thread: Some(thread) })
    }

    /// Starts a headless player thread backed by a detached output callback for deterministic tests.
    #[doc(hidden)]
    pub fn start_detached(
        sample_rate: u32,
        channels: usize,
        on_event: impl Fn(Event) + Send + 'static,
    ) -> Result<(Self, crate::output::Callback), String> {
        let telemetry = Arc::new(Telemetry::new());
        let (output, callback) = Output::detached_with_telemetry(sample_rate, channels, Arc::clone(&telemetry));
        let (commands, receiver) = channel();
        let thread = std::thread::Builder::new()
            .name("nemora-player-detached".into())
            .spawn(move || Engine::new(output, Box::new(on_event)).run(receiver))
            .map_err(|e| e.to_string())?;
        Ok((Self { commands, telemetry, thread: Some(thread) }, callback))
    }

    /// Reads the current lock-free telemetry snapshot without blocking the audio callback.
    pub fn telemetry_snapshot(&self) -> TelemetrySnapshot {
        self.telemetry.snapshot()
    }

    fn send(&self, command: Command) {
        let _ = self.commands.send(command);
    }

    pub fn load(&self, token: u64, path: PathBuf, play: bool, at: f64) {
        self.telemetry.record_load_enqueued(token);
        self.send(Command::Load { token, path, play, at });
    }
    /// The track to continue with when the current one ends; `None` withdraws it. A track whose
    /// first frames are already heard can no longer be withdrawn.
    pub fn queue_next(&self, token: u64, path: Option<PathBuf>) {
        self.send(Command::QueueNext { token, path });
    }
    pub fn play(&self) {
        self.send(Command::Play);
    }
    pub fn pause(&self) {
        self.send(Command::Pause);
    }
    pub fn seek(&self, seconds: f64) {
        self.send(Command::Seek(seconds));
    }
    pub fn stop(&self) {
        self.send(Command::Stop);
    }
    pub fn set_volume(&self, percent: f64, muted: bool) {
        self.send(Command::Volume { percent, muted });
    }
    pub fn set_equalizer(&self, gains_db: [f64; 10]) {
        self.send(Command::Equalizer(gains_db));
    }
    /// Playback speed with the pitch kept, within `stretch::SPEED_RANGE`.
    pub fn set_speed(&self, speed: f64) {
        self.send(Command::Speed(speed));
    }
    /// Varispeed (PLAN/18): the speed with the pitch going with it, a factor within
    /// `vari::RANGE` (1 is off); see `vari::factor_of_semitones`.
    pub fn set_varispeed(&self, factor: f64) {
        self.send(Command::Varispeed(factor));
    }
    /// Whether a sample left the chain past 0 dBFS since the last call (the panel's peak lamp).
    pub fn take_clipped(&self) -> bool {
        crate::output::CLIPPED.swap(false, Ordering::Relaxed)
    }
    /// The reverb (PLAN/18): `amount` 0..1 (0 is off), `size` room, hall or vast.
    pub fn set_reverb(&self, amount: f64, size: crate::reverb::Size) {
        self.send(Command::Reverb { amount, size });
    }
    /// Headphone correction (PLAN/18 D5): a parsed profile, or `None` for off.
    pub fn set_correction(&self, profile: Option<crate::parametric::Profile>) {
        self.send(Command::Correction(profile));
    }
}

impl Drop for Player {
    fn drop(&mut self) {
        self.send(Command::Shutdown);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

struct Current {
    token: u64,
    source: Source,
    /// The device frame count at which this track's first pushed frame plays.
    starts_at: u64,
    /// Track position (seconds) of that first pushed frame.
    start_position: f64,
    /// Frames pushed since `starts_at`.
    pushed: u64,
    drained: bool,
    /// The pushed frames in runs of equal pace: (end, as a count of pushed frames; music seconds
    /// per device frame). The pace changes with the speed and with varispeed, which glides while
    /// earlier frames still wait in the buffer, so the position is summed run by run (PLAN/18).
    runs: VecDeque<(u64, f64)>,
}

impl Current {
    fn new(token: u64, source: Source) -> Self {
        Self { token, source, starts_at: 0, start_position: 0.0, pushed: 0, drained: false, runs: VecDeque::new() }
    }

    /// Starts over at `start_position`, heard from device frame `starts_at`.
    fn restart(&mut self, starts_at: u64, start_position: f64) {
        self.starts_at = starts_at;
        self.start_position = start_position;
        self.pushed = 0;
        self.drained = false;
        self.runs.clear();
    }

    /// `frames` more pushed, each `pace` music seconds long.
    fn record(&mut self, frames: u64, pace: f64) {
        self.pushed += frames;
        match self.runs.back_mut() {
            Some(last) if last.1 == pace => last.0 = self.pushed,
            _ => self.runs.push_back((self.pushed, pace)),
        }
    }

    /// Music seconds in the first `played` pushed frames.
    fn music(&self, played: u64) -> f64 {
        let (mut seconds, mut from) = (0.0, 0);
        for &(end, pace) in &self.runs {
            let to = end.min(played);
            if to <= from {
                break;
            }
            seconds += (to - from) as f64 * pace;
            from = to;
        }
        seconds
    }

    /// Folds the runs the device has finished playing into the start, so the list stays short.
    fn compact(&mut self, consumed: u64) {
        let played = consumed.saturating_sub(self.starts_at).min(self.pushed);
        while self.runs.len() > 1 && self.runs[0].0 <= played {
            let (end, pace) = self.runs.pop_front().unwrap_or_default();
            self.start_position += end as f64 * pace;
            self.starts_at += end;
            self.pushed -= end;
            for run in &mut self.runs {
                run.0 -= end;
            }
        }
    }
}

struct Engine {
    output: Output,
    on_event: Box<dyn Fn(Event) + Send>,
    current: Option<Current>,
    /// The queued track; its `starts_at` is set when its first frame is pushed.
    next: Option<Current>,
    playing: bool,
    volume: (f64, bool),
    equalizer: [f64; 10],
    speed: f64,
    /// Varispeed (PLAN/18): 1 is off.
    factor: f64,
    /// The reverb (PLAN/18): amount 0..1 and size.
    reverb: (f64, crate::reverb::Size),
    /// Headphone correction (PLAN/18 D5).
    correction: Option<crate::parametric::Profile>,
    last_position: Instant,
    /// Since when nothing is to be heard (see `rest_when_silent`).
    silent_since: Option<Instant>,
}

impl Engine {
    fn new(output: Output, on_event: Box<dyn Fn(Event) + Send>) -> Self {
        Self {
            output,
            on_event,
            current: None,
            next: None,
            playing: false,
            volume: (100.0, false),
            equalizer: [0.0; 10],
            speed: 1.0,
            factor: 1.0,
            reverb: (0.0, crate::reverb::Size::Hall),
            correction: None,
            last_position: Instant::now(),
            silent_since: None,
        }
    }

    fn emit(&self, event: Event) {
        (self.on_event)(event);
    }

    fn frames(&self, seconds: f64) -> u64 {
        (seconds * self.output.sample_rate as f64) as u64
    }

    fn position(&self) -> f64 {
        let Some(c) = &self.current else { return 0.0 };
        let consumed = self.output.shared.consumed.load(Ordering::SeqCst);
        let played = consumed.saturating_sub(c.starts_at).min(c.pushed);
        c.start_position + c.music(played)
    }

    fn open(&self, path: &Path) -> Result<Source, DecodeError> {
        let mut source = Source::open(path, self.output.sample_rate, self.output.channels)?;
        source.set_speed(self.speed);
        if self.factor != 1.0 {
            source.set_factor(self.factor)?;
        }
        Ok(source)
    }

    fn clear_buffer(&self) -> u64 {
        let mut buffer = self.output.shared.buffer.lock().unwrap_or_else(|e| e.into_inner());
        buffer.clear();
        self.output.shared.consumed.load(Ordering::SeqCst)
    }

    fn fade(&self, to: f64, pause_after: bool) {
        let frames = self.frames(FADE_SECONDS);
        self.output.send(Control::Fade { to, frames, pause_after });
    }

    fn apply_volume(&self) {
        let (percent, muted) = self.volume;
        self.output.send(Control::Volume(if muted { 0.0 } else { perceptual_gain(percent) }));
    }

    fn sync_expecting_audio(&self) {
        let active = self.playing
            && (self.current.as_ref().is_some_and(|c| !c.drained) || self.next.as_ref().is_some_and(|n| !n.drained));
        self.output.shared.telemetry.expecting_audio.store(active, Ordering::Release);
    }

    fn run(mut self, commands: Receiver<Command>) {
        self.apply_volume();
        loop {
            // A resting device has nothing to top up or report: the thread waits to be told. A
            // failed one is tried again every turn, as before.
            let command = if self.output.is_resting() && !self.output.failed.load(Ordering::SeqCst) {
                commands.recv().map_err(|_| RecvTimeoutError::Disconnected)
            } else {
                let is_ending = self.current.as_ref().is_some_and(|track| track.drained);
                commands.recv_timeout(if is_ending { LAST_TURN } else { TURN })
            };
            if matches!(command, Ok(Command::Shutdown) | Err(RecvTimeoutError::Disconnected)) {
                return;
            }
            // Before the command: a device that changed while the stream rested must not be the one
            // that starts to play.
            if self.output.failed.load(Ordering::SeqCst) {
                self.reopen();
            }
            if let Ok(command) = command {
                self.handle(command);
            }
            self.top_up();
            self.report();
            self.rest_when_silent(Instant::now());
        }
    }

    /// Stops the device stream once nothing has been heard for `REST_AFTER`: not playing, and the
    /// pausing fade done or nothing left to play. `start_playing` starts it again.
    fn rest_when_silent(&mut self, now: Instant) {
        let shared = &self.output.shared;
        let silent = !self.playing
            && (shared.paused.load(Ordering::SeqCst) || shared.buffer.lock().is_ok_and(|buffer| buffer.is_empty()));
        if !silent {
            self.silent_since = None;
            return;
        }
        let since = *self.silent_since.get_or_insert(now);
        if now.saturating_duration_since(since) >= REST_AFTER {
            self.output.rest();
        }
    }

    fn handle(&mut self, command: Command) {
        match command {
            Command::Load { token, path, play, at } => {
                self.next = None;
                let starts_at = self.clear_buffer();
                self.output.shared.telemetry.begin_load_trace(token, starts_at);
                match self.open(&path) {
                    Ok(mut source) => {
                        let start_position = if at > 0.0 { source.seek(at).unwrap_or(0.0) } else { 0.0 };
                        let duration = source.duration().unwrap_or(0.0);
                        self.output.shared.telemetry.mark_source_opened(token);
                        let mut current = Current::new(token, source);
                        current.restart(starts_at, start_position);
                        self.current = Some(current);
                        self.emit(Event::Loaded { token, duration });
                        if play {
                            self.start_playing();
                        }
                    }
                    Err(error) => {
                        self.current = None;
                        self.emit(Event::Error { token, message: error.to_string() });
                    }
                }
                self.sync_expecting_audio();
            }
            Command::QueueNext { token, path } => {
                if path.is_some() && self.next.as_ref().is_some_and(|n| n.token == token) {
                    return;
                }
                if !self.withdraw_next() {
                    return;
                }
                if let Some(path) = path {
                    match self.open(&path) {
                        Ok(source) => self.next = Some(Current::new(token, source)),
                        // The owner hears of it when it loads the track itself.
                        Err(error) => eprintln!("[nemora-audio] queueing {}: {error}", path.display()),
                    }
                }
            }
            Command::Play => self.start_playing(),
            Command::Pause => {
                if self.playing {
                    self.playing = false;
                    self.sync_expecting_audio();
                    self.fade(0.0, true);
                    if let Some(c) = &self.current {
                        self.emit(Event::Paused { token: c.token, position: self.position() });
                    }
                }
            }
            Command::Seek(seconds) => {
                let position = self.position();
                let starts_at = self.clear_buffer();
                if let Some(c) = &mut self.current {
                    match c.source.seek(seconds) {
                        Ok(landed) => {
                            c.restart(starts_at, landed);
                            let token = c.token;
                            self.rewind_next();
                            self.emit(Event::Seeked { token, position: landed });
                        }
                        Err(error) => {
                            let token = c.token;
                            self.emit(Event::Error { token, message: error.to_string() });
                            let _ = position;
                        }
                    }
                }
            }
            Command::Stop => {
                self.playing = false;
                self.clear_buffer();
                self.current = None;
                self.next = None;
                self.sync_expecting_audio();
                self.fade(0.0, true);
            }
            Command::Volume { percent, muted } => {
                self.volume = (percent, muted);
                self.apply_volume();
            }
            Command::Speed(speed) => {
                let speed = speed.clamp(SPEED_RANGE.0, SPEED_RANGE.1);
                if speed == self.speed {
                    return;
                }
                // What is buffered was made at the old speed: start over from what is heard now.
                let position = self.position();
                self.speed = speed;
                let starts_at = self.clear_buffer();
                if let Some(c) = &mut self.current {
                    c.source.set_speed(speed);
                    match c.source.seek(position) {
                        Ok(landed) => {
                            c.restart(starts_at, landed);
                        }
                        Err(error) => {
                            let token = c.token;
                            self.emit(Event::Error { token, message: error.to_string() });
                        }
                    }
                }
                if let Some(next) = &mut self.next {
                    next.source.set_speed(speed);
                }
                self.rewind_next();
            }
            Command::Varispeed(factor) => {
                let factor = factor.clamp(vari::RANGE.0, vari::RANGE.1);
                if (factor - self.factor).abs() < 1e-12 {
                    return;
                }
                self.factor = factor;
                // A queued track not yet heard is simply rebuilt at the new factor.
                if let Some(next) = &mut self.next
                    && next.pushed == 0
                    && let Err(error) = next.source.set_factor(factor)
                {
                    eprintln!("[nemora-audio] varispeed on the queued track: {error}");
                }
                // Gliding: the pitch moves from the next chunk on; the runs keep the position exact.
                if self.current.as_mut().is_none_or(|c| c.source.change_factor(factor)) {
                    return;
                }
                // Otherwise the stream is rebuilt from what is heard now, behind a dip of a few
                // milliseconds so the cut is not a click.
                let position = self.position();
                let dip = self.frames(DIP_SECONDS);
                if self.playing {
                    self.output.send(Control::Fade { to: 0.0, frames: dip, pause_after: false });
                    std::thread::sleep(Duration::from_secs_f64(DIP_SECONDS * 1.5));
                }
                let starts_at = self.clear_buffer();
                if let Some(c) = &mut self.current {
                    match c.source.seek(position) {
                        Ok(landed) => c.restart(starts_at, landed),
                        Err(error) => {
                            let token = c.token;
                            self.emit(Event::Error { token, message: error.to_string() });
                        }
                    }
                }
                self.rewind_next();
                if self.playing {
                    self.top_up();
                    self.output.send(Control::Fade { to: 1.0, frames: dip, pause_after: false });
                }
            }
            Command::Reverb { amount, size } => {
                self.reverb = (amount, size);
                self.output.send(Control::Reverb { amount, size });
            }
            Command::Equalizer(gains) => {
                self.equalizer = gains;
                self.output.send(Control::Equalizer(gains));
            }
            Command::Correction(profile) => {
                self.correction = profile.clone();
                self.output.send(Control::Correction(profile));
            }
            Command::Shutdown => {}
        }
    }

    fn start_playing(&mut self) {
        let Some(c) = &self.current else { return };
        let token = c.token;
        self.playing = true;
        self.sync_expecting_audio();
        self.output.wake();
        self.output.send(Control::Resume);
        self.fade(1.0, false);
        self.emit(Event::Playing { token, position: self.position() });
    }

    /// Takes the queued track back, with any of its frames still waiting in the buffer. Returns
    /// false when the device has already played some of them: it is playing by now.
    fn withdraw_next(&mut self) -> bool {
        let Some(next) = &self.next else { return true };
        if next.pushed > 0 {
            let mut buffer = self.output.shared.buffer.lock().unwrap_or_else(|e| e.into_inner());
            if self.output.shared.consumed.load(Ordering::SeqCst) > next.starts_at {
                return false;
            }
            let keep = buffer.len().saturating_sub(next.pushed as usize * self.output.channels);
            buffer.truncate(keep);
        }
        self.next = None;
        true
    }

    /// The buffer was cleared under a queued track that had begun: start it over.
    fn rewind_next(&mut self) {
        let Some(next) = &self.next else { return };
        if next.pushed == 0 && !next.drained {
            return;
        }
        let (token, path) = (next.token, next.source.path().to_owned());
        self.next = self.open(&path).ok().map(|source| Current::new(token, source));
    }

    /// Keeps about `BUFFER_SECONDS` waiting for the device: the current track, then the queued one
    /// from the frame right after the current track's last.
    fn top_up(&mut self) {
        let channels = self.output.channels;
        let speed = self.speed;
        let pace = speed / self.output.sample_rate as f64;
        let consumed = self.output.shared.consumed.load(Ordering::SeqCst);
        if let Some(c) = &mut self.current {
            c.compact(consumed);
        }
        let target = self.frames(BUFFER_SECONDS) as usize * channels;
        let waiting = self.output.shared.buffer.lock().map_or(0, |b| b.len());
        if waiting >= target {
            return;
        }
        let Some(current) = &mut self.current else { return };
        let (track, is_next) = if !current.drained {
            (current, false)
        } else if let Some(next) = &mut self.next {
            if next.pushed == 0 {
                next.starts_at = current.starts_at + current.pushed;
            }
            (next, true)
        } else {
            return;
        };
        if track.drained {
            return;
        }
        let mut block = Vec::with_capacity(target - waiting);
        let was_first_push = !is_next && track.pushed == 0;
        let track_token = track.token;
        match track.source.fill(&mut block, (target - waiting) / channels) {
            Ok(more) => {
                let decoded_ns =
                    if was_first_push && !block.is_empty() { self.output.shared.telemetry.now_ns() } else { 0 };
                let factor = track.source.factor();
                track.record((block.len() / channels) as u64, pace * factor);
                track.drained = !more;
                // Not the file as decoded: the output's clipper keeps it within full scale.
                let processed = !track.source.is_direct() || speed != 1.0 || factor != 1.0;
                self.output.shared.upstream_processing.store(processed, Ordering::Relaxed);
                self.output.shared.buffer.lock().unwrap_or_else(|e| e.into_inner()).extend(block);
                if decoded_ns > 0 {
                    self.output.shared.telemetry.mark_first_buffered(track_token, decoded_ns);
                }
                self.sync_expecting_audio();
            }
            Err(error) if is_next => {
                // What of it was pushed stays; the owner hears of the fault when it loads it.
                eprintln!("[nemora-audio] decoding the queued track: {error}");
                track.drained = true;
                self.sync_expecting_audio();
            }
            Err(error) => {
                track.drained = true;
                let token = track.token;
                self.sync_expecting_audio();
                self.emit(Event::Error { token, message: error.to_string() });
            }
        }
    }

    /// Positions while playing, and the end once the device has played the last frame; a queued
    /// track takes over at that frame.
    fn report(&mut self) {
        let Some(c) = &self.current else { return };
        let token = c.token;
        let end = c.starts_at + c.pushed;
        let consumed = self.output.shared.consumed.load(Ordering::SeqCst);
        if c.drained && consumed >= end {
            self.emit(Event::Ended { token, next: self.next.as_ref().map(|n| n.token) });
            match self.next.take() {
                Some(mut next) => {
                    if next.pushed == 0 {
                        next.starts_at = end;
                    }
                    let (token, duration) = (next.token, next.source.duration().unwrap_or(0.0));
                    self.current = Some(next);
                    self.emit(Event::Loaded { token, duration });
                    if self.playing {
                        self.emit(Event::Playing { token, position: self.position() });
                    }
                    self.last_position = Instant::now();
                }
                None => {
                    self.current = None;
                    self.playing = false;
                }
            }
            return;
        }
        if self.playing && self.last_position.elapsed() >= POSITION_EVERY {
            self.last_position = Instant::now();
            self.emit(Event::Position { token, position: self.position() });
        }
    }

    /// The device went away or changed format: open the current default device and carry on from
    /// where the listener was.
    fn reopen(&mut self) {
        let position = self.position();
        let telemetry = Arc::clone(&self.output.shared.telemetry);
        let output = match Output::open_with_telemetry(Arc::clone(&telemetry)) {
            Ok(output) => output,
            Err(error) => {
                eprintln!("[nemora-audio] reopening the output failed: {error}");
                std::thread::sleep(Duration::from_millis(500));
                return;
            }
        };
        telemetry.reopen_count.fetch_add(1, Ordering::Relaxed);
        self.output = output;
        self.apply_volume();
        self.output.send(Control::Equalizer(self.equalizer));
        self.output.send(Control::Correction(self.correction.clone()));
        let (amount, size) = self.reverb;
        self.output.send(Control::Reverb { amount, size });
        let next = self.next.take().map(|n| (n.token, n.source.path().to_owned()));
        if let Some(c) = self.current.take() {
            let (token, path) = (c.token, c.source.path().to_owned());
            self.handle(Command::Load { token, path, play: self.playing, at: position });
        }
        if let Some((token, path)) = next {
            self.handle(Command::QueueNext { token, path: Some(path) });
        }
    }
}

#[cfg(test)]
mod gapless;
#[cfg(test)]
mod rest;
#[cfg(test)]
mod speed;
#[cfg(test)]
mod varispeed;

#[cfg(test)]
mod telemetry_tests {
    use super::*;
    use std::sync::Mutex;

    fn write_wav(path: &Path, sample_rate: u32, seconds: f64, silent: bool, half_period: usize) {
        let frames = (sample_rate as f64 * seconds) as usize;
        let data_bytes = (frames * 4) as u32;
        let mut buf = Vec::with_capacity(44 + data_bytes as usize);
        buf.extend_from_slice(b"RIFF");
        buf.extend_from_slice(&(36 + data_bytes).to_le_bytes());
        buf.extend_from_slice(b"WAVEfmt ");
        buf.extend_from_slice(&16u32.to_le_bytes());
        buf.extend_from_slice(&1u16.to_le_bytes());
        buf.extend_from_slice(&2u16.to_le_bytes());
        buf.extend_from_slice(&sample_rate.to_le_bytes());
        buf.extend_from_slice(&(sample_rate * 4).to_le_bytes());
        buf.extend_from_slice(&4u16.to_le_bytes());
        buf.extend_from_slice(&16u16.to_le_bytes());
        buf.extend_from_slice(b"data");
        buf.extend_from_slice(&data_bytes.to_le_bytes());
        let period = half_period.max(2);
        for i in 0..frames {
            let v: i16 = if silent {
                0
            } else if (i / period).is_multiple_of(2) {
                8000
            } else {
                -8000
            };
            buf.extend_from_slice(&v.to_le_bytes());
            buf.extend_from_slice(&v.to_le_bytes());
        }
        std::fs::write(path, buf).unwrap();
    }

    #[test]
    fn a1_headless_player_traces_silent_track_overlap_and_missing_file() {
        let dir = std::env::temp_dir().join(format!("nemora-a1-player-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let track_a = dir.join("a.wav");
        let track_b = dir.join("b.wav");
        let track_silent = dir.join("silent.wav");
        write_wav(&track_a, 48_000, 1.0, false, 20);
        write_wav(&track_b, 48_000, 1.0, false, 35);
        write_wav(&track_silent, 48_000, 1.0, true, 10);

        let events: Arc<Mutex<Vec<Event>>> = Arc::new(Mutex::new(Vec::new()));
        let sink = Arc::clone(&events);
        let (player, mut cb) = Player::start_detached(48_000, 2, move |ev| {
            sink.lock().unwrap().push(ev);
        })
        .unwrap();

        // 1. Direct load of a digital-silence track (0.0f32): first_callback_taken MUST still stamp!
        player.load(101, track_silent.clone(), true, 0.0);
        let deadline = Instant::now() + Duration::from_secs(3);
        let mut period = [0.0f32; 960];
        while Instant::now() < deadline {
            cb.fill(&mut period);
            let snap = player.telemetry_snapshot();
            if snap.trace.token == 101 && snap.trace.first_callback_taken_ns > 0 {
                break;
            }
            std::thread::sleep(Duration::from_millis(2));
        }
        let s1 = player.telemetry_snapshot();
        assert_eq!(s1.trace.token, 101);
        assert!(s1.trace.cmd_enqueued_ns > 0);
        assert!(s1.trace.cmd_received_ns >= s1.trace.cmd_enqueued_ns);
        assert!(s1.trace.source_opened_ns >= s1.trace.cmd_received_ns);
        assert!(s1.trace.first_decoded_ns >= s1.trace.source_opened_ns);
        assert!(s1.trace.first_buffered_ns >= s1.trace.first_decoded_ns);
        assert!(
            s1.trace.first_callback_taken_ns >= s1.trace.first_buffered_ns,
            "digital-silence track must still stamp first_callback_taken based on buffer ownership"
        );

        // 2. Rapid overlap A -> B -> C: final trace belongs strictly to token 104, never old tail!
        player.load(102, track_a.clone(), true, 0.0);
        player.load(103, track_b.clone(), true, 0.0);
        player.load(104, track_a.clone(), true, 0.0);
        let deadline = Instant::now() + Duration::from_secs(3);
        while Instant::now() < deadline {
            cb.fill(&mut period);
            let snap = player.telemetry_snapshot();
            if snap.trace.token == 104 && snap.trace.first_callback_taken_ns > 0 {
                break;
            }
            std::thread::sleep(Duration::from_millis(2));
        }
        let s2 = player.telemetry_snapshot();
        assert_eq!(s2.trace.token, 104);
        assert!(s2.trace.first_callback_taken_ns >= s2.trace.first_buffered_ns);
        assert!(s2.trace.total_to_first_callback_us().is_some());

        // 3. Missing file emits Event::Error and does not trigger active underruns.
        player.load(105, dir.join("missing.wav"), true, 0.0);
        let deadline = Instant::now() + Duration::from_secs(3);
        while Instant::now() < deadline {
            if events.lock().unwrap().iter().any(|e| matches!(e, Event::Error { token: 105, .. })) {
                break;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(events.lock().unwrap().iter().any(|e| matches!(e, Event::Error { token: 105, .. })));

        drop(player);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
