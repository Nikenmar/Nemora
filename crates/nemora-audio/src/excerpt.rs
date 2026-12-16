//! The games' independent voice. Only the device format and source decoder are shared
//! with the main player. The caller owns the courtesy pause and the two volume settings.

use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, TryLockError, mpsc};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use cpal::traits::{DeviceTrait, StreamTrait};

use crate::decode::DecodeError;
use crate::dsp::perceptual_gain;
use crate::source::Source;

/// The web timer cuts the element five milliseconds after the release reaches zero.
pub const STOP_EPSILON: f64 = 0.005;
const ATTACK: f64 = 0.008;
const RELEASE: f64 = 0.015;

/// Times in seconds, relative to the actual seek point except for start_at (file time).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Envelope {
    pub lead_in: f64,
    pub ramp_in: f64,
    pub fade_out_at: f64,
    pub duration: f64,
    pub start_at: f64,
}

fn positive(value: f64) -> f64 {
    if value.is_finite() && value > 0.0 { value } else { 0.0 }
}

impl Envelope {
    /// Places the ramps outside the unlocked rung wherever there is room for a lead-in.
    pub fn snippet(offset: f64, length: f64) -> Self {
        let (offset, length) = (positive(offset), positive(length));
        let lead_in = ATTACK.min(offset);
        let ramp_in = if lead_in > 0.0 { lead_in } else { ATTACK.min(length) };
        Self {
            lead_in,
            ramp_in,
            fade_out_at: lead_in + length,
            duration: lead_in + length + RELEASE,
            start_at: offset - lead_in,
        }
    }

    /// Linear gain at a point on the audio clock.
    pub fn gain(&self, seconds: f64) -> f64 {
        if seconds >= self.fade_out_at {
            ((self.duration - seconds) / RELEASE).clamp(0.0, 1.0)
        } else {
            (seconds / self.ramp_in.max(0.001)).clamp(0.0, 1.0)
        }
    }
}

/// A bounded Song Guessr play includes both ramps. An unbounded duel plays dry to EOF.
#[derive(Debug)]
pub enum Command {
    Start {
        token: u64,
        path: PathBuf,
        start: f64,
        length: Option<f64>,
    },
    /// Absolute file seconds, confined to the original excerpt.
    Seek(f64),
    Volume {
        percent: f64,
        muted: bool,
    },
    Stop,
}

/// Times are absolute file seconds and tokens belong to the play that produced the event.
#[derive(Debug, PartialEq)]
pub enum Event {
    Started { token: u64, position: f64 },
    Seeked { token: u64, position: f64 },
    Position { token: u64, position: f64 },
    Stopped { token: u64 },
    Ended { token: u64 },
    Error { token: u64, message: String },
}

struct Buffer {
    pcm: VecDeque<f32>,
    consumed: u64,
    gain: f64,
    // A replacement or stop can arrive while the producer is still seeking the previous song.
    pending: usize,
}

/// The whole device callback. It never decodes, allocates, blocks, emits events or touches telemetry.
pub struct Renderer {
    buffer: Arc<Mutex<Buffer>>,
    channels: usize,
}

impl Renderer {
    /// Fills one interleaved output block. Any shortage leaves silence and does not advance time.
    pub fn fill(&mut self, out: &mut [f32]) {
        out.fill(0.0);
        let start = Instant::now();
        let mut b = loop {
            match self.buffer.try_lock() {
                Ok(b) => break b,
                Err(TryLockError::WouldBlock) if start.elapsed() < crate::output::LOCK_WAIT => std::hint::spin_loop(),
                Err(_) => return,
            }
        };
        if b.pending != 0 {
            return;
        }
        let frames = out.len().min(b.pcm.len()) / self.channels;
        let gain = b.gain;
        for (out, sample) in out.iter_mut().zip(b.pcm.drain(..frames * self.channels)) {
            *out = (f64::from(sample) * gain).clamp(-1.0, 1.0) as f32;
        }
        b.consumed += frames as u64;
    }
}

struct Play {
    token: u64,
    source: Source,
    start: f64,
    envelope: Option<Envelope>,
    origin: f64,
    decoded: u64,
    reported: u64,
    finished: bool,
}

impl Play {
    fn seek(&mut self, seconds: f64) -> Result<(), DecodeError> {
        let mut target = positive(seconds).max(self.start);
        if let Some(env) = self.envelope {
            target = target.min(self.start + env.duration + STOP_EPSILON);
        }
        self.origin = self.source.seek(target)?;
        self.decoded = 0;
        self.reported = 0;
        self.finished = false;
        Ok(())
    }

    fn decode(&mut self, out: &mut Vec<f32>, frames: usize, rate: f64, channels: usize) -> Result<(), DecodeError> {
        let elapsed = (self.origin - self.start).max(0.0);
        let limit =
            self.envelope.map_or(u64::MAX, |env| ((env.duration + STOP_EPSILON - elapsed) * rate).round() as u64);
        let frames = limit.saturating_sub(self.decoded).min(frames as u64) as usize;
        out.clear();
        if frames == 0 || !self.source.fill(out, frames)? {
            self.finished = true;
            return Ok(());
        }
        if let Some(env) = self.envelope {
            for (i, frame) in out.chunks_exact_mut(channels).enumerate() {
                let gain = env.gain(elapsed + (self.decoded + i as u64) as f64 / rate);
                for sample in frame {
                    *sample = (f64::from(*sample) * gain) as f32;
                }
            }
        }
        self.decoded += (out.len() / channels) as u64;
        self.finished = self.decoded >= limit || out.len() / channels < frames;
        Ok(())
    }
}

/// The control and decode side. Tests drive it by hand, the device driver pumps it on a worker.
pub struct Voice {
    rate: u32,
    channels: usize,
    buffer: Arc<Mutex<Buffer>>,
    scratch: Vec<f32>,
    play: Option<Play>,
    notify: Box<dyn Fn(Event) + Send>,
}

impl Voice {
    /// Creates the two sides without opening a device.
    pub fn detached(rate: u32, channels: usize, notify: impl Fn(Event) + Send + 'static) -> (Self, Renderer) {
        assert!(rate > 0 && channels > 0);
        let capacity = (rate as usize / 5).max(1) * channels;
        let buffer =
            Arc::new(Mutex::new(Buffer { pcm: VecDeque::with_capacity(capacity), consumed: 0, gain: 1.0, pending: 0 }));
        let renderer = Renderer { buffer: buffer.clone(), channels };
        (
            Self {
                rate,
                channels,
                buffer,
                scratch: Vec::with_capacity(capacity),
                play: None,
                notify: Box::new(notify),
            },
            renderer,
        )
    }

    fn flush(&mut self) {
        let mut b = self.buffer.lock().unwrap();
        b.pcm.clear();
        b.consumed = 0;
    }

    fn stop(&mut self) {
        self.flush();
        if let Some(p) = self.play.take() {
            (self.notify)(Event::Stopped { token: p.token });
        }
    }

    fn fail(&mut self, token: u64, message: String) {
        self.flush();
        self.play = None;
        (self.notify)(Event::Error { token, message });
    }

    /// Applies a command on the producer thread. A seek completes before any new samples are queued.
    pub fn command(&mut self, command: Command) {
        match command {
            Command::Volume { percent, muted } => {
                self.buffer.lock().unwrap().gain = if muted { 0.0 } else { perceptual_gain(percent) };
            }
            Command::Stop => self.stop(),
            Command::Start { token, path, start, length } => {
                self.stop();
                let envelope = length.map(|len| Envelope::snippet(start, len));
                let target = envelope.map_or(positive(start), |e| e.start_at);
                let opened = Source::open(&path, self.rate, self.channels).and_then(|mut source| {
                    let origin = if target > 0.0 { source.seek(target)? } else { 0.0 };
                    Ok(Play {
                        token,
                        source,
                        start: origin,
                        envelope,
                        origin,
                        decoded: 0,
                        reported: 0,
                        finished: false,
                    })
                });
                match opened {
                    Ok(play) => {
                        let position = play.origin;
                        self.play = Some(play);
                        (self.notify)(Event::Started { token, position });
                    }
                    Err(e) => self.fail(token, e.to_string()),
                }
            }
            Command::Seek(seconds) => {
                self.flush();
                if let Some(play) = &mut self.play {
                    let token = play.token;
                    match play.seek(seconds) {
                        Ok(()) => (self.notify)(Event::Seeked { token, position: play.origin }),
                        Err(e) => self.fail(token, e.to_string()),
                    }
                }
            }
        }
    }

    /// Tops up at most 200 ms and reports only frames actually consumed by the callback.
    pub fn pump(&mut self) {
        let Some(play) = &mut self.play else { return };
        let (buffered, consumed) = {
            let b = self.buffer.lock().unwrap();
            (b.pcm.len() / self.channels, b.consumed)
        };
        let token = play.token;
        if play.reported != consumed {
            play.reported = consumed;
            (self.notify)(Event::Position { token, position: play.origin + consumed as f64 / f64::from(self.rate) });
        }
        let capacity = (self.rate as usize / 5).max(1);
        if !play.finished && buffered < capacity {
            if let Err(e) = play.decode(&mut self.scratch, capacity - buffered, f64::from(self.rate), self.channels) {
                self.fail(token, e.to_string());
                return;
            }
            self.buffer.lock().unwrap().pcm.extend(&self.scratch);
        }
        if play.finished && consumed == play.decoded {
            self.play = None;
            (self.notify)(Event::Ended { token });
        }
    }
}

/// A live voice with its own WASAPI shared stream and decode thread.
pub struct Player {
    commands: mpsc::Sender<Option<Command>>,
    buffer: Arc<Mutex<Buffer>>,
    thread: Option<JoinHandle<()>>,
    /// None where a test takes the sound away.
    _stream: Option<cpal::Stream>,
}

impl Player {
    /// Opens an independent output at the device mix format. Notifications run on the decode thread.
    pub fn open(notify: impl Fn(Event) + Send + 'static) -> Result<Self, String> {
        let (device, config) = crate::output::default_device()?;
        let (voice, mut renderer) = Voice::detached(config.sample_rate, config.channels as usize, notify);
        let (errors, failed) = mpsc::channel();
        let stream = device
            .build_output_stream(
                config,
                move |out: &mut [f32], _| renderer.fill(out),
                move |e| {
                    let _ = errors.send(e.to_string());
                },
                None,
            )
            .map_err(|e| e.to_string())?;
        stream.play().map_err(|e| e.to_string())?;
        Self::run(voice, failed, Some(stream))
    }

    /// The same without a device: what is heard is taken from the renderer.
    #[doc(hidden)]
    pub fn open_detached(
        rate: u32,
        channels: usize,
        notify: impl Fn(Event) + Send + 'static,
    ) -> Result<(Self, Renderer), String> {
        let (voice, renderer) = Voice::detached(rate, channels, notify);
        let (_, never) = mpsc::channel();
        Ok((Self::run(voice, never, None)?, renderer))
    }

    /// The thread of the voice; `failed` tells of a device that is gone.
    fn run(mut voice: Voice, failed: mpsc::Receiver<String>, stream: Option<cpal::Stream>) -> Result<Self, String> {
        let buffer = voice.buffer.clone();
        let (commands, rx) = mpsc::channel();
        let thread = std::thread::Builder::new()
            .name("nemora-excerpt".into())
            .spawn(move || {
                loop {
                    match rx.recv_timeout(Duration::from_millis(5)) {
                        Ok(None) | Err(mpsc::RecvTimeoutError::Disconnected) => break,
                        Ok(Some(command)) => {
                            let replaces = !matches!(command, Command::Volume { .. });
                            voice.command(command);
                            if replaces {
                                voice.buffer.lock().unwrap().pending -= 1;
                            }
                        }
                        Err(mpsc::RecvTimeoutError::Timeout) => {}
                    }
                    if let Ok(error) = failed.try_recv() {
                        voice.fail(voice.play.as_ref().map_or(0, |p| p.token), error);
                        break;
                    }
                    if voice.buffer.lock().unwrap().pending == 0 {
                        voice.pump();
                    }
                }
            })
            .map_err(|e| e.to_string())?;
        Ok(Self { commands, buffer, thread: Some(thread), _stream: stream })
    }

    /// Queues control without doing file I/O on the caller.
    pub fn send(&self, command: Command) -> Result<(), String> {
        if !matches!(command, Command::Volume { .. }) {
            self.buffer.lock().unwrap().pending += 1;
        }
        self.commands.send(Some(command)).map_err(|_| "excerpt output closed".to_owned())
    }
}

impl Drop for Player {
    fn drop(&mut self) {
        self.buffer.lock().unwrap().pending += 1;
        let _ = self.commands.send(None);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}
