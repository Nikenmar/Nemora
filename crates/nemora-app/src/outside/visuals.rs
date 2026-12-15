//! The visual envelope read by the player bars (other/trackVisuals.ts, 3.0.5).
use std::collections::VecDeque;
use std::sync::{Arc, OnceLock};

/// The unscaled frames. Each starts with loudness followed by bands from low to high.
#[derive(Debug)]
pub struct Envelope {
    pub fps: u8,
    pub bands: u8,
    pub frames: usize,
    data: Vec<u8>,
}

impl Envelope {
    /// Reads the version-one header. An incomplete final frame doesn't count.
    pub fn parse(bytes: Vec<u8>) -> Option<Self> {
        if bytes.len() <= 4 || bytes[0] != 1 {
            return None;
        }
        let (fps, bands) = (bytes[1], bytes[2]);
        Some(Self { fps, bands, frames: (bytes.len() - 4) / (1 + usize::from(bands)), data: bytes })
    }

    /// Fills one frame at the player's position, with frequencies shifted by varispeed.
    /// Like the view's Float32Array, a missing sample reads as NaN.
    pub fn frame_at(&self, seconds: f64, factor: f64, out: &mut Vec<f32>) {
        let bands = usize::from(self.bands);
        let stride = 1 + bands;
        out.resize(stride, 0.0);
        let index = ((seconds * f64::from(self.fps)).floor().max(0.0) as usize).min(self.frames.saturating_sub(1));
        let base = 4 + index * stride;
        let sample = |i: usize| {
            if self.frames == 0 || seconds.is_nan() { f64::NAN } else { f64::from(self.data[base + i]) / 255.0 }
        };
        out[0] = sample(0) as f32;
        let shift = factor.ln() / ((16_000_f64 / 40.0).ln() / 12.0);
        let at = |k: f64| if k < 0.0 || k >= bands as f64 { 0.0 } else { sample(1 + k as usize) };
        for (b, value) in out[1..].iter_mut().enumerate() {
            let from = b as f64 - shift;
            let i = from.floor();
            let t = from - i;
            *value = if shift == 0.0 { sample(1 + b) } else { at(i) * (1.0 - t) + at(i + 1.0) * t } as f32;
        }
    }
}

/// A shared result, still usable if the song leaves the cache while it is loading.
#[derive(Clone, Default)]
pub struct Track(Arc<OnceLock<Option<Envelope>>>);
impl Track {
    /// None while pending, Some(None) when reading or decoding failed.
    pub fn result(&self) -> Option<Option<&Envelope>> {
        self.0.get().map(Option::as_ref)
    }
}

/// A request for the shell's track_visuals bytes.
pub struct Load {
    pub song_id: String,
    track: Track,
}
impl Load {
    /// Resolves every outstanding read of this particular cache entry, including a failed read.
    pub fn finish(self, bytes: Option<Vec<u8>>) {
        let _ = self.track.0.set(bytes.and_then(Envelope::parse));
    }
}

/// The last eight distinct insertions. A hit does not move an entry to the back.
#[derive(Default)]
pub struct Cache(VecDeque<(String, Track)>);
impl Cache {
    /// Returns the shared result and, only on a miss, a request to be answered once.
    pub fn get(&mut self, id: &str) -> (Track, Option<Load>) {
        if let Some((_, track)) = self.0.iter().find(|(key, _)| key == id) {
            return (track.clone(), None);
        }
        let track = Track::default();
        self.0.push_back((id.to_owned(), track.clone()));
        if self.0.len() > 8 {
            self.0.pop_front();
        }
        (track.clone(), Some(Load { song_id: id.to_owned(), track }))
    }
}
