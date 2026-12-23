//! The device side: a WASAPI shared stream (through cpal) at the device's own mix format, fed from a
//! short buffer. The user's sound settings (equalizer, volume, fades) are applied here, as samples
//! leave, so a change is heard at once instead of after the buffered audio.
//!
//! The device is never taken: shared mode only, so other programs (a DAW included) keep playing.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex, TryLockError};
use std::time::{Duration, Instant};

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};

use crate::dsp::Chain;
use crate::telemetry::Telemetry;

/// Settings sent to the device callback.
pub enum Control {
    Volume(f64),
    Equalizer([f64; 10]),
    /// PLAN/18 D5: headphone correction, `None` off.
    Correction(Option<crate::parametric::Profile>),
    /// PLAN/18: the reverb's amount (0..1) and size.
    Reverb {
        amount: f64,
        size: crate::reverb::Size,
    },
    /// Ramp the gain to `to` over `frames`; with `pause_after`, stop consuming once silent.
    Fade {
        to: f64,
        frames: u64,
        pause_after: bool,
    },
    Resume,
}

/// What the renderer and the player share with the callback.
/// Set when the clipper caught a sample past 0 dBFS (reverb on a loud song, an over the speed or a
/// resampling made); the peak lamp of the web build's panel reads and clears it (PLAN/18).
pub static CLIPPED: AtomicBool = AtomicBool::new(false);

pub struct Shared {
    pub buffer: Mutex<VecDeque<f32>>,
    /// Frames the device has taken from the buffer since the stream started.
    pub consumed: AtomicU64,
    /// Set by the callback when a pausing fade has finished; cleared by `Resume`.
    pub paused: AtomicBool,
    /// Set by the player while what it buffers is not the file as decoded (another speed,
    /// varispeed, a resampling to the device's rate): the clipper then keeps it within full scale.
    pub upstream_processing: AtomicBool,
    /// Zero-alloc lock-free diagnostic counters and track-start timestamps (A1).
    pub telemetry: Arc<Telemetry>,
}

pub struct Output {
    /// `None` only for an output a test drives by hand.
    stream: Option<cpal::Stream>,
    /// The device stream is stopped: it opens so, and the player stops it again after a while of
    /// silence, so a player with nothing to play costs the device's thread no wakeups.
    resting: bool,
    pub sample_rate: u32,
    pub channels: usize,
    pub shared: Arc<Shared>,
    control: Sender<Control>,
    pub failed: Arc<AtomicBool>,
}

/// Both independent streams use the same shared device format.
pub(crate) fn default_device() -> Result<(cpal::Device, cpal::StreamConfig), String> {
    let device = cpal::default_host().default_output_device().ok_or("no output device")?;
    let config = device.default_output_config().map_err(|e| e.to_string())?;
    if config.sample_format() != cpal::SampleFormat::F32 {
        return Err(format!("the device mixes in {:?}, not float", config.sample_format()));
    }
    Ok((device, config.into()))
}

impl Output {
    /// Opens the default output device at its mix format with a fresh telemetry block.
    pub fn open() -> Result<Self, String> {
        Self::open_with_telemetry(Arc::new(Telemetry::new()))
    }

    /// Opens the default output device at its mix format, sharing `telemetry` across reopens.
    pub fn open_with_telemetry(telemetry: Arc<Telemetry>) -> Result<Self, String> {
        let (device, stream_config) = default_device()?;
        let sample_rate = stream_config.sample_rate;
        let channels = stream_config.channels as usize;
        let shared = Arc::new(Shared {
            buffer: Mutex::new(VecDeque::new()),
            consumed: AtomicU64::new(0),
            paused: AtomicBool::new(true),
            upstream_processing: AtomicBool::new(false),
            telemetry,
        });
        let (control, controls) = channel();
        let failed = Arc::new(AtomicBool::new(false));
        let mut callback = Callback::new(Arc::clone(&shared), controls, sample_rate, channels);
        let failure = Arc::clone(&failed);
        let stream = device
            .build_output_stream(
                stream_config,
                move |data: &mut [f32], _: &cpal::OutputCallbackInfo| callback.fill(data),
                move |error| {
                    eprintln!("[nemora-audio] output stream: {error}");
                    failure.store(true, Ordering::SeqCst);
                },
                None,
            )
            .map_err(|e| e.to_string())?;
        Ok(Self { stream: Some(stream), resting: true, sample_rate, channels, shared, control, failed })
    }

    /// Starts the device stream if it rests. A device that cannot start is marked failed, for the
    /// player to open it again.
    pub fn wake(&mut self) {
        if !self.resting {
            return;
        }
        match self.stream.as_ref().map_or(Ok(()), |stream| stream.play()) {
            Ok(()) => self.resting = false,
            Err(error) => {
                eprintln!("[nemora-audio] starting the output: {error}");
                self.failed.store(true, Ordering::SeqCst);
            }
        }
    }

    /// Stops the device stream until `wake`. What waits in the buffer stays there.
    pub fn rest(&mut self) {
        self.resting = self.resting || self.stream.as_ref().is_none_or(|stream| stream.pause().is_ok());
    }

    pub fn is_resting(&self) -> bool {
        self.resting
    }

    /// An output with no device behind it: a test pulls periods through the returned callback.
    #[doc(hidden)]
    pub fn detached(sample_rate: u32, channels: usize) -> (Self, Callback) {
        Self::detached_with_telemetry(sample_rate, channels, Arc::new(Telemetry::new()))
    }

    #[doc(hidden)]
    pub fn detached_with_telemetry(sample_rate: u32, channels: usize, telemetry: Arc<Telemetry>) -> (Self, Callback) {
        let shared = Arc::new(Shared {
            buffer: Mutex::new(VecDeque::new()),
            consumed: AtomicU64::new(0),
            paused: AtomicBool::new(true),
            upstream_processing: AtomicBool::new(false),
            telemetry,
        });
        let (control, controls) = channel();
        let callback = Callback::new(Arc::clone(&shared), controls, sample_rate, channels);
        let failed = Arc::new(AtomicBool::new(false));
        (Self { stream: None, resting: false, sample_rate, channels, shared, control, failed }, callback)
    }

    pub fn send(&self, control: Control) {
        let _ = self.control.send(control);
    }
}

enum TakeOutcome {
    Taken(usize),
    LockTimeout,
}

/// How long the callback waits for the renderer to let go of the buffer. A top-up holds it for
/// microseconds; giving up at once played the whole period (10 ms) as silence whenever the device
/// asked during one, an audible dropout every few tens of seconds.
pub(crate) const LOCK_WAIT: Duration = Duration::from_millis(1);

/// The device callback's state. It never allocates after the first call of a given size, and takes
/// the buffer lock only briefly; if the lock stays busy past `LOCK_WAIT` it plays silence for that
/// period rather than wait longer.
#[doc(hidden)]
pub struct Callback {
    shared: Arc<Shared>,
    controls: Receiver<Control>,
    chain: Chain,
    channels: usize,
    pause_after_fade: bool,
    /// `LOCK_WAIT`; a test widens it so a loaded machine cannot fail it by descheduling the holder.
    lock_wait: Duration,
}

impl Callback {
    pub(crate) fn new(shared: Arc<Shared>, controls: Receiver<Control>, sample_rate: u32, channels: usize) -> Self {
        Self {
            shared,
            controls,
            chain: Chain::new(sample_rate, channels),
            channels,
            pause_after_fade: false,
            lock_wait: LOCK_WAIT,
        }
    }

    #[doc(hidden)]
    pub fn fill(&mut self, data: &mut [f32]) {
        let cb_start = self.shared.telemetry.on_callback_start();
        while let Ok(control) = self.controls.try_recv() {
            match control {
                Control::Volume(gain) => self.chain.set_volume(gain),
                Control::Equalizer(gains) => self.chain.equalizer.set_gains(gains),
                Control::Correction(profile) => self.chain.correction.set(profile),
                Control::Reverb { amount, size } => self.chain.reverb.set(amount, size),
                Control::Fade { to, frames, pause_after } => {
                    self.chain.start_fade(to, frames);
                    self.pause_after_fade = pause_after;
                }
                Control::Resume => self.shared.paused.store(false, Ordering::SeqCst),
            }
        }
        let req_frames = (data.len() / self.channels) as u64;
        self.shared.telemetry.requested_frames.fetch_add(req_frames, Ordering::Relaxed);
        if self.shared.paused.load(Ordering::SeqCst) {
            data.fill(0.0);
            self.shared.telemetry.paused_callbacks.fetch_add(1, Ordering::Relaxed);
            self.shared.telemetry.paused_frames.fetch_add(req_frames, Ordering::Relaxed);
            self.shared.telemetry.on_callback_end(cb_start);
            return;
        }
        let (taken, timed_out) = match self.take(data) {
            TakeOutcome::Taken(n) => (n, false),
            TakeOutcome::LockTimeout => (0, true),
        };
        let taken_frames = (taken / self.channels) as u64;
        self.shared.telemetry.taken_frames.fetch_add(taken_frames, Ordering::Relaxed);
        if timed_out {
            self.shared.telemetry.lock_timeout_events.fetch_add(1, Ordering::Relaxed);
            self.shared.telemetry.missing_frames_lock_timeout.fetch_add(req_frames, Ordering::Relaxed);
        } else if taken_frames < req_frames {
            if self.shared.telemetry.expecting_audio.load(Ordering::Acquire) {
                if taken_frames == 0 {
                    self.shared.telemetry.empty_underrun_events.fetch_add(1, Ordering::Relaxed);
                } else {
                    self.shared.telemetry.partial_underrun_events.fetch_add(1, Ordering::Relaxed);
                }
                self.shared.telemetry.missing_frames_underrun.fetch_add(req_frames - taken_frames, Ordering::Relaxed);
            } else {
                self.shared.telemetry.intentional_silence_events.fetch_add(1, Ordering::Relaxed);
            }
        }
        data[taken..].fill(0.0);
        let consumed_after = self.shared.consumed.fetch_add(taken_frames, Ordering::SeqCst) + taken_frames;
        self.shared.telemetry.on_frames_consumed(consumed_after, taken_frames);
        self.chain.process(&mut data[..taken]);
        // The clipper: only where the sound was processed, so the file as decoded passes untouched
        // (the transparency rule); there, a sample past full scale is set to it and nothing else
        // changes (`dsp::clip_to_full_scale`).
        let processed = !self.chain.is_neutral() || self.shared.upstream_processing.load(Ordering::Relaxed);
        if processed && crate::dsp::clip_to_full_scale(&mut data[..taken]) {
            CLIPPED.store(true, Ordering::Relaxed);
        }
        if self.pause_after_fade && !self.chain.is_fading() && self.chain.fade_target() == 0.0 {
            self.pause_after_fade = false;
            self.shared.paused.store(true, Ordering::SeqCst);
        }
        self.shared.telemetry.on_callback_end(cb_start);
    }

    /// Moves what the buffer holds, up to a period, into `data`; reports lock timeout separately.
    fn take(&self, data: &mut [f32]) -> TakeOutcome {
        let started = Instant::now();
        let mut buffer = loop {
            match self.shared.buffer.try_lock() {
                Ok(buffer) => break buffer,
                Err(TryLockError::Poisoned(poisoned)) => break poisoned.into_inner(),
                Err(TryLockError::WouldBlock) if started.elapsed() < self.lock_wait => std::hint::spin_loop(),
                Err(TryLockError::WouldBlock) => return TakeOutcome::LockTimeout,
            }
        };
        let n = data.len().min(buffer.len()) / self.channels * self.channels;
        for (out, sample) in data.iter_mut().zip(buffer.drain(..n)) {
            *out = sample;
        }
        TakeOutcome::Taken(n)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn callback() -> (Callback, Arc<Shared>, Sender<Control>) {
        let shared = Arc::new(Shared {
            buffer: Mutex::new(VecDeque::new()),
            consumed: AtomicU64::new(0),
            paused: AtomicBool::new(false),
            upstream_processing: AtomicBool::new(false),
            telemetry: Arc::new(Telemetry::new()),
        });
        let (tx, rx) = channel();
        (Callback::new(Arc::clone(&shared), rx, 48_000, 2), shared, tx)
    }

    #[test]
    fn samples_leave_untouched_at_neutral_settings() {
        let (mut cb, shared, _tx) = callback();
        let input: Vec<f32> = (0..2048).map(|i| ((i * 7919) % 2001) as f32 / 1000.0 - 1.0).collect();
        shared.buffer.lock().unwrap().extend(&input);
        let mut out = vec![9.0f32; 2048];
        cb.fill(&mut out);
        assert!(input.iter().zip(&out).all(|(a, b)| a.to_bits() == b.to_bits()));
        assert_eq!(shared.consumed.load(Ordering::SeqCst), 1024);
    }

    #[test]
    fn a_pausing_fade_stops_consuming_once_silent() {
        let (mut cb, shared, tx) = callback();
        shared.buffer.lock().unwrap().extend(std::iter::repeat_n(0.5f32, 48_000));
        tx.send(Control::Fade { to: 0.0, frames: 100, pause_after: true }).unwrap();
        let mut out = vec![0.0f32; 400];
        cb.fill(&mut out);
        assert!(shared.paused.load(Ordering::SeqCst));
        let consumed = shared.consumed.load(Ordering::SeqCst);
        cb.fill(&mut out);
        assert_eq!(shared.consumed.load(Ordering::SeqCst), consumed, "a paused stream keeps its place");
        assert!(out.iter().all(|s| *s == 0.0));
        tx.send(Control::Resume).unwrap();
        tx.send(Control::Fade { to: 1.0, frames: 100, pause_after: false }).unwrap();
        cb.fill(&mut out);
        assert!(shared.consumed.load(Ordering::SeqCst) > consumed);
    }

    #[test]
    fn a_period_waits_for_a_top_up_in_progress() {
        const ROUNDS: usize = 50;
        let (mut cb, shared, _tx) = callback();
        // The mechanism, not the timing: with room to spare, a holder descheduled by a loaded
        // machine (a CI runner once held it past 1 ms in 31 of 50 rounds) still lets go in time.
        // Giving up at once, as before the fix, loses every round whatever the wait.
        cb.lock_wait = Duration::from_secs(5);
        // Enough for every period up front: a short period can only be the lock's.
        shared.buffer.lock().unwrap().extend(std::iter::repeat_n(0.25f32, ROUNDS * 960));
        let mut out = vec![0.0f32; 960];
        let mut short = 0;
        for _ in 0..ROUNDS {
            // The device asks while a top-up holds the buffer, for 200 µs here.
            let held = Arc::new(std::sync::Barrier::new(2));
            let producer = {
                let (shared, held) = (Arc::clone(&shared), Arc::clone(&held));
                std::thread::spawn(move || {
                    let guard = shared.buffer.lock().unwrap();
                    held.wait();
                    let since = Instant::now();
                    while since.elapsed() < Duration::from_micros(200) {
                        std::hint::spin_loop();
                    }
                    drop(guard);
                })
            };
            held.wait();
            let before = shared.consumed.load(Ordering::SeqCst);
            cb.fill(&mut out);
            if shared.consumed.load(Ordering::SeqCst) - before < 480 {
                short += 1;
            }
            producer.join().unwrap();
        }
        assert_eq!(short, 0, "periods played as silence while a top-up held the buffer");
    }

    #[test]
    fn a1_telemetry_separates_lock_timeout_partial_empty_pause_and_intentional_silence() {
        let (mut cb, shared, _tx) = callback();
        cb.lock_wait = Duration::from_millis(2);
        let mut out = vec![0.0f32; 960]; // 480 stereo frames (10ms @ 48kHz)

        // 1. Paused callback -> counted as paused, NEVER as underrun or lock timeout.
        shared.paused.store(true, Ordering::SeqCst);
        shared.telemetry.expecting_audio.store(false, Ordering::Release);
        cb.fill(&mut out);
        let s1 = shared.telemetry.snapshot();
        assert_eq!(s1.paused_callbacks, 1);
        assert_eq!(s1.paused_frames, 480);
        assert_eq!(s1.empty_underrun_events, 0);
        assert_eq!(s1.missing_frames_underrun, 0);

        // 2. Intentional silence (not paused, but track drained / expecting_audio = false).
        shared.paused.store(false, Ordering::SeqCst);
        cb.fill(&mut out);
        let s2 = shared.telemetry.snapshot();
        assert_eq!(s2.intentional_silence_events, 1);
        assert_eq!(s2.empty_underrun_events, 0);
        assert_eq!(s2.missing_frames_underrun, 0);

        // 3. Active playback: empty buffer -> empty_underrun_events == 1, missing == 480.
        shared.telemetry.expecting_audio.store(true, Ordering::Release);
        cb.fill(&mut out);
        let s3 = shared.telemetry.snapshot();
        assert_eq!(s3.empty_underrun_events, 1);
        assert_eq!(s3.missing_frames_underrun, 480);
        assert_eq!(s3.partial_underrun_events, 0);

        // 4. Active playback: half-buffer (240 frames = 480 samples) -> partial_underrun_events == 1, missing += 240.
        shared.buffer.lock().unwrap().extend(std::iter::repeat_n(0.25f32, 480));
        cb.fill(&mut out);
        let s4 = shared.telemetry.snapshot();
        assert_eq!(s4.partial_underrun_events, 1);
        assert_eq!(s4.taken_frames, 240);
        assert_eq!(s4.missing_frames_underrun, 720);
        assert_eq!(s4.lock_timeout_events, 0);

        // 5. Lock held past `lock_wait` while buffer has plenty of frames -> lock_timeout_events == 1.
        shared.buffer.lock().unwrap().extend(std::iter::repeat_n(0.5f32, 960));
        let held = Arc::new(std::sync::Barrier::new(2));
        let release = Arc::new(std::sync::Barrier::new(2));
        let holder = {
            let (shared, held, release) = (Arc::clone(&shared), Arc::clone(&held), Arc::clone(&release));
            std::thread::spawn(move || {
                let _guard = shared.buffer.lock().unwrap();
                held.wait();
                release.wait();
            })
        };
        held.wait();
        cb.fill(&mut out);
        release.wait();
        holder.join().unwrap();

        let s5 = shared.telemetry.snapshot();
        assert_eq!(s5.lock_timeout_events, 1);
        assert_eq!(s5.missing_frames_lock_timeout, 480);
        assert_eq!(s5.empty_underrun_events, 1, "lock timeout must NOT be miscounted as empty underrun");
        assert!(s5.histogram.iter().sum::<u64>() == s5.callbacks_total);
    }
}
