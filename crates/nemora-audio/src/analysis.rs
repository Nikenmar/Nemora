//! Leading silence, as measured by the web game's silence.ts and audioAnalysis.ts.
//! OfflineAudioContext decodes at 8 kHz, retaining the file's channels. The detector
//! averages them before squaring. Native decoding and the FFT rate converter can
//! produce different samples from Chromium, so the oracle compares identical PCM.

use std::collections::{HashMap, VecDeque};
use std::path::Path;
use std::sync::{Arc, Mutex, mpsc};
use std::time::{Duration, Instant};

use crate::decode::{DecodeError, Decoder};
use crate::resample;

const RATE: u32 = 8000;
const CACHE_LIMIT: usize = 200;
const TIMEOUT: Duration = Duration::from_secs(6);

/// RMS window, gates and safety limits, in seconds and dB as in the web detector.
#[derive(Clone, Copy, Debug, serde::Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Options {
    pub window_seconds: f64,
    pub scan_seconds: f64,
    pub relative_drop_db: f64,
    pub absolute_floor_db: f64,
    pub sustain_windows: f64,
    pub pre_roll_seconds: f64,
    pub max_trim_seconds: f64,
    pub min_remaining_seconds: f64,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            window_seconds: 0.02,
            scan_seconds: 45.0,
            relative_drop_db: 32.0,
            absolute_floor_db: -55.0,
            sustain_windows: 4.0,
            pre_roll_seconds: 0.04,
            max_trim_seconds: 30.0,
            min_remaining_seconds: 20.0,
        }
    }
}

/// Seconds to skip, or zero when the signal is ambiguous or trimming would leave too little music.
/// Empty channels are ignored. Unequal channels end at the shortest one.
pub fn detect_leading_silence(channels: &[&[f32]], rate: f64, duration: f64, options: Options) -> f64 {
    if !rate.is_finite() || rate <= 0.0 || !options.window_seconds.is_finite() || options.window_seconds <= 0.0 {
        return 0.0;
    }
    let channels: Vec<_> = channels.iter().copied().filter(|c| !c.is_empty()).collect();
    let Some(len) = channels.iter().map(|c| c.len()).min() else { return 0.0 };
    let window = (options.window_seconds * rate).round().max(1.0) as usize;
    let scan = len.min(window.max((options.scan_seconds * rate) as usize));
    let mut levels = Vec::with_capacity(scan / window);
    let mut peak: f64 = 0.0;
    for index in 0..scan / window {
        let start = index * window;
        let mut sum = 0.0;
        for sample in start..start + window {
            let mixed = channels.iter().map(|c| f64::from(c[sample])).sum::<f64>() / channels.len() as f64;
            sum += mixed * mixed;
        }
        let rms = (sum / window as f64).sqrt();
        peak = peak.max(rms);
        levels.push(rms);
    }
    if peak <= 1e-6 {
        return 0.0;
    }
    let threshold =
        (peak * 10_f64.powf(-options.relative_drop_db / 20.0)).max(10_f64.powf(options.absolute_floor_db / 20.0));
    let required = options.sustain_windows.round().max(1.0) as usize;
    let mut run = 0;
    for (index, rms) in levels.into_iter().enumerate() {
        run = if rms >= threshold { run + 1 } else { 0 };
        if run < required {
            continue;
        }
        let first = index + 1 - run;
        // The view uses the requested window length even when its sample count was rounded.
        let offset = first as f64 * options.window_seconds - options.pre_roll_seconds;
        let duration = if duration.is_finite() && duration > 0.0 { duration } else { len as f64 / rate };
        if first == 0
            || offset <= 0.0
            || offset > options.max_trim_seconds
            || duration - offset < options.min_remaining_seconds
        {
            return 0.0;
        }
        return offset;
    }
    0.0
}

/// Decodes only the prefix needed to establish a safe trim, even for a file of unknown duration.
pub fn analyse(path: &Path) -> Result<f64, DecodeError> {
    let mut decoder = Decoder::open(path)?;
    let options = Options::default();
    let seconds = options.scan_seconds.max(options.max_trim_seconds + options.min_remaining_seconds);
    let needed = (seconds * f64::from(RATE)) as usize * decoder.channels;
    let mut converter = if decoder.sample_rate == RATE {
        None
    } else {
        Some(resample::Stream::new(decoder.sample_rate, RATE, decoder.channels).map_err(DecodeError::Decode)?)
    };
    let mut pcm = Vec::new();
    let mut block = Vec::new();
    while pcm.len() < needed {
        if !decoder.next_block(&mut block)? {
            if let Some(c) = &mut converter {
                c.finish(&mut pcm).map_err(DecodeError::Decode)?;
            }
            break;
        }
        if let Some(c) = &mut converter {
            c.push(&block, &mut pcm).map_err(DecodeError::Decode)?;
        } else {
            pcm.extend_from_slice(&block);
        }
    }
    let channels: Vec<Vec<f32>> =
        (0..decoder.channels).map(|i| pcm.iter().skip(i).step_by(decoder.channels).copied().collect()).collect();
    let planes: Vec<_> = channels.iter().map(Vec::as_slice).collect();
    Ok(detect_leading_silence(&planes, f64::from(RATE), 0.0, options))
}

struct Pending {
    deadline: Instant,
    waiters: Vec<mpsc::Sender<f64>>,
}

#[derive(Default)]
struct Entries {
    results: VecDeque<(String, f64)>,
    loading: HashMap<String, Pending>,
}

/// Per-session FIFO of measured offsets. Requests for a song share one decode and one deadline.
#[derive(Default, Clone)]
pub struct OffsetCache(Arc<Mutex<Entries>>);

impl OffsetCache {
    /// Call from a background task. Failure returns zero. A timeout leaves the song eligible for retry.
    pub fn get(&self, id: &str, path: &Path) -> f64 {
        let path = path.to_owned();
        self.measure(id, TIMEOUT, move || analyse(&path).unwrap_or_default())
    }

    /// Forgets completed and pending requests.
    pub fn clear(&self) {
        *self.0.lock().unwrap() = Entries::default();
    }

    fn measure(&self, id: &str, timeout: Duration, decode: impl FnOnce() -> f64 + Send + 'static) -> f64 {
        let (tx, rx) = mpsc::channel();
        let mut entries = self.0.lock().unwrap();
        if let Some((_, offset)) = entries.results.iter().find(|(key, _)| key == id) {
            return *offset;
        }
        let deadline = if let Some(pending) = entries.loading.get_mut(id) {
            pending.waiters.push(tx);
            pending.deadline
        } else {
            let deadline = Instant::now() + timeout;
            entries.loading.insert(id.to_owned(), Pending { deadline, waiters: vec![tx] });
            let cache = self.clone();
            let key = id.to_owned();
            let spawned = std::thread::Builder::new().name("nemora-offset".into()).spawn(move || {
                let n = decode();
                let offset = if n.is_finite() && n > 0.0 { n } else { 0.0 };
                let mut entries = cache.0.lock().unwrap();
                if !entries.loading.get(&key).is_some_and(|p| p.deadline == deadline) {
                    return;
                }
                let pending = entries.loading.remove(&key).unwrap();
                if Instant::now() > deadline {
                    return;
                }
                entries.results.push_back((key, offset));
                if entries.results.len() > CACHE_LIMIT {
                    entries.results.pop_front();
                }
                for waiter in pending.waiters {
                    let _ = waiter.send(offset);
                }
            });
            if spawned.is_err() {
                entries.loading.remove(id);
                return 0.0;
            }
            deadline
        };
        drop(entries);
        match rx.recv_timeout(deadline.saturating_duration_since(Instant::now())) {
            Ok(offset) => offset,
            Err(_) => {
                let mut entries = self.0.lock().unwrap();
                if entries.loading.get(id).is_some_and(|p| p.deadline == deadline) {
                    entries.loading.remove(id);
                }
                0.0
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn completed_failures_are_cached_but_timeouts_can_retry() {
        let cache = OffsetCache::default();
        assert_eq!(cache.measure("a", TIMEOUT, || f64::NAN), 0.0);
        assert_eq!(cache.measure("a", TIMEOUT, || 1.0), 0.0);
        cache.clear();
        assert_eq!(cache.measure("a", Duration::ZERO, || 2.0), 0.0);
        assert_eq!(cache.measure("a", TIMEOUT, || 3.0), 3.0);
        assert_eq!(cache.measure("a", TIMEOUT, || 4.0), 3.0);
    }

    #[test]
    fn eviction_is_in_insertion_order() {
        let cache = OffsetCache::default();
        for i in 0..CACHE_LIMIT {
            cache.0.lock().unwrap().results.push_back((i.to_string(), 1.0));
        }
        assert_eq!(cache.measure("0", TIMEOUT, || 2.0), 1.0);
        assert_eq!(cache.measure("new", TIMEOUT, || 2.0), 2.0);
        assert_eq!(cache.measure("0", TIMEOUT, || 3.0), 3.0);
    }
}
