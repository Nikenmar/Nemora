//! Short-lived synthetic WAVs, written without an encoder or a playback device.
use std::path::PathBuf;

pub struct Wav(pub PathBuf);

impl Wav {
    pub fn new(name: &str, rate: u32, channels: u16, pcm: &[f32]) -> Self {
        let path = std::env::temp_dir().join(format!("nemora-game-{}-{name}.wav", std::process::id()));
        let size = std::mem::size_of_val(pcm) as u32;
        let mut bytes = Vec::with_capacity(44 + size as usize);
        bytes.extend(b"RIFF");
        bytes.extend((size + 36).to_le_bytes());
        bytes.extend(b"WAVEfmt ");
        bytes.extend(16u32.to_le_bytes());
        bytes.extend(3u16.to_le_bytes());
        bytes.extend(channels.to_le_bytes());
        bytes.extend(rate.to_le_bytes());
        bytes.extend((rate * u32::from(channels) * 4).to_le_bytes());
        bytes.extend((channels * 4).to_le_bytes());
        bytes.extend(32u16.to_le_bytes());
        bytes.extend(b"data");
        bytes.extend(size.to_le_bytes());
        for sample in pcm {
            bytes.extend(sample.to_le_bytes());
        }
        std::fs::write(&path, bytes).unwrap();
        Self(path)
    }
}

impl Drop for Wav {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}
