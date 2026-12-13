//! Zero-allocation, lock-free audio path telemetry (A1).
//!
//! Every counter and timestamp is updated via atomics against a single monotonic `Instant` origin
//! without locking, allocating, logging, or formatting on the real-time audio callback thread.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Instant;

/// Upper bounds in microseconds for the 14-bucket callback duration histogram (last bucket is overflow).
pub const HIST_BOUNDS_US: [u64; 13] =
    [25, 50, 100, 200, 500, 1_000, 2_000, 4_000, 8_000, 10_000, 16_000, 32_000, 64_000];
pub const HIST_BUCKETS: usize = HIST_BOUNDS_US.len() + 1;

/// Point-in-time snapshot of audio callback counters and the latest track-start trace.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TelemetrySnapshot {
    pub callbacks_total: u64,
    pub requested_frames: u64,
    pub taken_frames: u64,
    pub paused_callbacks: u64,
    pub paused_frames: u64,
    pub intentional_silence_events: u64,
    pub partial_underrun_events: u64,
    pub empty_underrun_events: u64,
    pub lock_timeout_events: u64,
    pub missing_frames_underrun: u64,
    pub missing_frames_lock_timeout: u64,
    pub callback_dur_max_ns: u64,
    pub callback_dur_sum_ns: u64,
    pub callback_gap_max_ns: u64,
    pub histogram: [u64; HIST_BUCKETS],
    pub reopen_count: u64,
    pub trace: TrackStartTrace,
}

/// Monotonic timestamps (nanoseconds since engine telemetry origin) for the most recent `Load`.
/// A value of `0` means that milestone has not occurred yet for `token`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct TrackStartTrace {
    pub token: u64,
    pub target_start_frame: u64,
    pub cmd_enqueued_ns: u64,
    pub cmd_received_ns: u64,
    pub source_opened_ns: u64,
    pub first_decoded_ns: u64,
    pub first_buffered_ns: u64,
    pub first_callback_taken_ns: u64,
}

impl TrackStartTrace {
    /// Total time from `Player::load` call until the device callback pulled the first frame of this track.
    pub fn total_to_first_callback_us(&self) -> Option<u64> {
        if self.cmd_enqueued_ns > 0 && self.first_callback_taken_ns >= self.cmd_enqueued_ns {
            Some((self.first_callback_taken_ns - self.cmd_enqueued_ns) / 1_000)
        } else {
            None
        }
    }
}

pub struct Telemetry {
    origin: Instant,
    /// True while active playback expects audio frames from the buffer (not paused, not drained/stopped).
    pub expecting_audio: AtomicBool,
    pub callbacks_total: AtomicU64,
    pub requested_frames: AtomicU64,
    pub taken_frames: AtomicU64,
    pub paused_callbacks: AtomicU64,
    pub paused_frames: AtomicU64,
    pub intentional_silence_events: AtomicU64,
    pub partial_underrun_events: AtomicU64,
    pub empty_underrun_events: AtomicU64,
    pub lock_timeout_events: AtomicU64,
    pub missing_frames_underrun: AtomicU64,
    pub missing_frames_lock_timeout: AtomicU64,
    pub callback_dur_max_ns: AtomicU64,
    pub callback_dur_sum_ns: AtomicU64,
    pub callback_gap_max_ns: AtomicU64,
    last_callback_start_ns: AtomicU64,
    histogram: [AtomicU64; HIST_BUCKETS],
    pub reopen_count: AtomicU64,

    // Track-start milestone trace (written on load/top_up, completed once by callback on first taken frame).
    pending_enqueued_token: AtomicU64,
    pending_enqueued_ns: AtomicU64,
    trace_token: AtomicU64,
    trace_target_start_frame: AtomicU64,
    trace_armed: AtomicBool,
    trace_cmd_enqueued_ns: AtomicU64,
    trace_cmd_received_ns: AtomicU64,
    trace_source_opened_ns: AtomicU64,
    trace_first_decoded_ns: AtomicU64,
    trace_first_buffered_ns: AtomicU64,
    trace_first_callback_taken_ns: AtomicU64,
}

impl Telemetry {
    pub fn new() -> Self {
        Self {
            origin: Instant::now(),
            expecting_audio: AtomicBool::new(false),
            callbacks_total: AtomicU64::new(0),
            requested_frames: AtomicU64::new(0),
            taken_frames: AtomicU64::new(0),
            paused_callbacks: AtomicU64::new(0),
            paused_frames: AtomicU64::new(0),
            intentional_silence_events: AtomicU64::new(0),
            partial_underrun_events: AtomicU64::new(0),
            empty_underrun_events: AtomicU64::new(0),
            lock_timeout_events: AtomicU64::new(0),
            missing_frames_underrun: AtomicU64::new(0),
            missing_frames_lock_timeout: AtomicU64::new(0),
            callback_dur_max_ns: AtomicU64::new(0),
            callback_dur_sum_ns: AtomicU64::new(0),
            callback_gap_max_ns: AtomicU64::new(0),
            last_callback_start_ns: AtomicU64::new(0),
            histogram: std::array::from_fn(|_| AtomicU64::new(0)),
            reopen_count: AtomicU64::new(0),
            pending_enqueued_token: AtomicU64::new(0),
            pending_enqueued_ns: AtomicU64::new(0),
            trace_token: AtomicU64::new(0),
            trace_target_start_frame: AtomicU64::new(0),
            trace_armed: AtomicBool::new(false),
            trace_cmd_enqueued_ns: AtomicU64::new(0),
            trace_cmd_received_ns: AtomicU64::new(0),
            trace_source_opened_ns: AtomicU64::new(0),
            trace_first_decoded_ns: AtomicU64::new(0),
            trace_first_buffered_ns: AtomicU64::new(0),
            trace_first_callback_taken_ns: AtomicU64::new(0),
        }
    }

    #[inline]
    pub fn now_ns(&self) -> u64 {
        // Never returns 0 so 0 remains a clean sentinel for "not yet recorded".
        (self.origin.elapsed().as_nanos() as u64).max(1)
    }

    /// Marks the start of a callback and records inter-callback gap. Returns start timestamp in ns.
    #[inline]
    pub fn on_callback_start(&self) -> u64 {
        let now = self.now_ns();
        let prev = self.last_callback_start_ns.swap(now, Ordering::Relaxed);
        if prev > 0 && now > prev {
            self.callback_gap_max_ns.fetch_max(now - prev, Ordering::Relaxed);
        }
        self.callbacks_total.fetch_add(1, Ordering::Relaxed);
        now
    }

    /// Records callback duration into max, sum and fixed histogram buckets.
    #[inline]
    pub fn on_callback_end(&self, start_ns: u64) {
        let dur_ns = self.now_ns().saturating_sub(start_ns);
        self.callback_dur_sum_ns.fetch_add(dur_ns, Ordering::Relaxed);
        self.callback_dur_max_ns.fetch_max(dur_ns, Ordering::Relaxed);
        let dur_us = dur_ns / 1_000;
        let bucket = HIST_BOUNDS_US.iter().position(|&b| dur_us < b).unwrap_or(HIST_BUCKETS - 1);
        self.histogram[bucket].fetch_add(1, Ordering::Relaxed);
    }

    /// Records the first time the device callback pulls at least one frame belonging to the armed track.
    #[inline]
    pub fn on_frames_consumed(&self, consumed_after: u64, taken_frames: u64) {
        if taken_frames == 0 || !self.trace_armed.load(Ordering::Acquire) {
            return;
        }
        let target = self.trace_target_start_frame.load(Ordering::Acquire);
        if consumed_after > target && self.trace_armed.swap(false, Ordering::AcqRel) {
            self.trace_first_callback_taken_ns.store(self.now_ns(), Ordering::Release);
        }
    }

    /// Records the caller-side timestamp when `Player::load` enqueues a track.
    pub fn record_load_enqueued(&self, token: u64) {
        let now = self.now_ns();
        self.pending_enqueued_ns.store(now, Ordering::Relaxed);
        self.pending_enqueued_token.store(token, Ordering::Release);
    }

    /// Begins tracing a newly received `Load` command on the player thread.
    pub fn begin_load_trace(&self, token: u64, starts_at_frame: u64) {
        let now = self.now_ns();
        let enqueued_ns = if self.pending_enqueued_token.load(Ordering::Acquire) == token {
            self.pending_enqueued_ns.load(Ordering::Relaxed)
        } else {
            now
        };
        self.trace_armed.store(false, Ordering::Release);
        self.trace_token.store(token, Ordering::Relaxed);
        self.trace_target_start_frame.store(starts_at_frame, Ordering::Release);
        self.trace_cmd_enqueued_ns.store(enqueued_ns, Ordering::Relaxed);
        self.trace_cmd_received_ns.store(now, Ordering::Relaxed);
        self.trace_source_opened_ns.store(0, Ordering::Relaxed);
        self.trace_first_decoded_ns.store(0, Ordering::Relaxed);
        self.trace_first_buffered_ns.store(0, Ordering::Relaxed);
        self.trace_first_callback_taken_ns.store(0, Ordering::Relaxed);
    }

    pub fn mark_source_opened(&self, token: u64) {
        if self.trace_token.load(Ordering::Relaxed) == token {
            self.trace_source_opened_ns.store(self.now_ns(), Ordering::Relaxed);
        }
    }

    /// Arms callback detection once the first decoded chunk of `token` enters the device buffer.
    pub fn mark_first_buffered(&self, token: u64, decoded_ns: u64) {
        if self.trace_token.load(Ordering::Relaxed) == token
            && self.trace_first_buffered_ns.load(Ordering::Relaxed) == 0
        {
            self.trace_first_decoded_ns.store(decoded_ns, Ordering::Relaxed);
            self.trace_first_buffered_ns.store(self.now_ns(), Ordering::Release);
            self.trace_armed.store(true, Ordering::Release);
        }
    }

    pub fn snapshot(&self) -> TelemetrySnapshot {
        TelemetrySnapshot {
            callbacks_total: self.callbacks_total.load(Ordering::Relaxed),
            requested_frames: self.requested_frames.load(Ordering::Relaxed),
            taken_frames: self.taken_frames.load(Ordering::Relaxed),
            paused_callbacks: self.paused_callbacks.load(Ordering::Relaxed),
            paused_frames: self.paused_frames.load(Ordering::Relaxed),
            intentional_silence_events: self.intentional_silence_events.load(Ordering::Relaxed),
            partial_underrun_events: self.partial_underrun_events.load(Ordering::Relaxed),
            empty_underrun_events: self.empty_underrun_events.load(Ordering::Relaxed),
            lock_timeout_events: self.lock_timeout_events.load(Ordering::Relaxed),
            missing_frames_underrun: self.missing_frames_underrun.load(Ordering::Relaxed),
            missing_frames_lock_timeout: self.missing_frames_lock_timeout.load(Ordering::Relaxed),
            callback_dur_max_ns: self.callback_dur_max_ns.load(Ordering::Relaxed),
            callback_dur_sum_ns: self.callback_dur_sum_ns.load(Ordering::Relaxed),
            callback_gap_max_ns: self.callback_gap_max_ns.load(Ordering::Relaxed),
            histogram: std::array::from_fn(|i| self.histogram[i].load(Ordering::Relaxed)),
            reopen_count: self.reopen_count.load(Ordering::Relaxed),
            trace: TrackStartTrace {
                token: self.trace_token.load(Ordering::Relaxed),
                target_start_frame: self.trace_target_start_frame.load(Ordering::Acquire),
                cmd_enqueued_ns: self.trace_cmd_enqueued_ns.load(Ordering::Relaxed),
                cmd_received_ns: self.trace_cmd_received_ns.load(Ordering::Relaxed),
                source_opened_ns: self.trace_source_opened_ns.load(Ordering::Relaxed),
                first_decoded_ns: self.trace_first_decoded_ns.load(Ordering::Relaxed),
                first_buffered_ns: self.trace_first_buffered_ns.load(Ordering::Acquire),
                first_callback_taken_ns: self.trace_first_callback_taken_ns.load(Ordering::Acquire),
            },
        }
    }
}

impl Default for Telemetry {
    fn default() -> Self {
        Self::new()
    }
}
