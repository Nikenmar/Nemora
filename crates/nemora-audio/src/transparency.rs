//! The transparency rule, checked end to end without a device: at full volume, a flat equalizer, no
//! fade and the file's own rate, the samples the device would receive are bit-identical to the
//! decoded PCM, for every format the player reads.

use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, AtomicU64};
use std::sync::mpsc::channel;
use std::sync::{Arc, Mutex};

use crate::decode::Decoder;
use crate::output::{Callback, Control, Shared};
use crate::source::Source;

pub(crate) fn ffmpeg(args: &[&str]) -> bool {
    Command::new("ffmpeg")
        .args(["-hide_banner", "-loglevel", "error", "-y"])
        .args(args)
        .status()
        .is_ok_and(|s| s.success())
}

fn generated(dir: &Path, name: &str, codec_args: &[&str]) -> Option<PathBuf> {
    let path = dir.join(name);
    let mut args = vec!["-f", "lavfi", "-i", "sine=frequency=997:duration=3:sample_rate=44100", "-ac", "2"];
    args.extend_from_slice(codec_args);
    let target = path.to_string_lossy().into_owned();
    args.push(&target);
    ffmpeg(&args).then_some(path)
}

/// Everything a decoder gives for a file.
pub(crate) fn decoded(path: &Path) -> (Vec<f32>, u32, usize) {
    let mut decoder = Decoder::open(path).unwrap();
    let (rate, channels) = (decoder.sample_rate, decoder.channels);
    let (mut all, mut block) = (Vec::new(), Vec::new());
    while decoder.next_block(&mut block).unwrap() {
        all.extend_from_slice(&block);
    }
    (all, rate, channels)
}

/// Everything the device callback would hand out, pulled in device-sized periods.
fn through_the_engine(path: &Path, rate: u32, channels: usize) -> Vec<f32> {
    let mut source = Source::open(path, rate, channels).unwrap();
    assert!(source.is_direct(), "same rate and channels: no conversion in the way");
    let shared = Arc::new(Shared {
        buffer: Mutex::new(VecDeque::new()),
        consumed: AtomicU64::new(0),
        paused: AtomicBool::new(false),
        upstream_processing: AtomicBool::new(false),
        telemetry: Arc::new(crate::telemetry::Telemetry::new()),
    });
    let (_tx, rx) = channel();
    let mut callback = Callback::new(Arc::clone(&shared), rx, rate, channels);
    let mut out = Vec::new();
    let mut period = vec![0.0f32; 480 * channels];
    loop {
        let mut block = Vec::new();
        let more = source.fill(&mut block, 4096).unwrap();
        shared.buffer.lock().unwrap().extend(block);
        while shared.buffer.lock().unwrap().len() >= period.len() {
            callback.fill(&mut period);
            out.extend_from_slice(&period);
        }
        if !more {
            let rest = shared.buffer.lock().unwrap().len();
            if rest > 0 {
                let mut tail = vec![0.0f32; rest];
                callback.fill(&mut tail);
                out.extend_from_slice(&tail);
            }
            return out;
        }
    }
}

#[test]
fn every_format_leaves_the_engine_bit_identical() {
    if !ffmpeg(&["-version"]) {
        eprintln!("SKIPPED: ffmpeg is not on PATH");
        return;
    }
    let dir = std::env::temp_dir().join(format!("nemora-transparency-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let cases: [(&str, &[&str]); 6] = [
        ("s16.flac", &["-sample_fmt", "s16"]),
        ("s24.flac", &["-sample_fmt", "s32", "-bits_per_raw_sample", "24"]),
        ("s16.wav", &["-c:a", "pcm_s16le"]),
        ("a.mp3", &["-c:a", "libmp3lame", "-b:a", "192k"]),
        ("a.m4a", &["-c:a", "aac", "-b:a", "192k"]),
        ("a.ogg", &["-c:a", "libvorbis", "-q:a", "5"]),
    ];
    let mut checked = 0;
    for (name, args) in cases {
        let Some(path) = generated(&dir, name, args) else {
            eprintln!("SKIPPED {name}: this ffmpeg cannot encode it");
            continue;
        };
        let (reference, rate, channels) = decoded(&path);
        assert!(reference.len() > rate as usize, "{name}: decoded only {} samples", reference.len());
        let engine = through_the_engine(&path, rate, channels);
        assert_eq!(engine.len(), reference.len(), "{name}: length");
        let differing = reference.iter().zip(&engine).filter(|(a, b)| a.to_bits() != b.to_bits()).count();
        assert_eq!(differing, 0, "{name}: {differing} samples changed on the way");
        checked += 1;
    }
    assert!(checked >= 3, "only {checked} formats could be checked");
    let _ = std::fs::remove_dir_all(&dir);
}

/// The clipper acts on processed sound only: the file as decoded keeps even its overs (a lossy
/// decode can have them), and processed sound past full scale is held at it and lights the lamp.
#[test]
fn the_clipper_holds_processed_sound_at_full_scale_and_leaves_the_file_as_decoded() {
    let run = |processing: bool| {
        let shared = Arc::new(Shared {
            buffer: Mutex::new(VecDeque::from(vec![1.5f32, -2.0, 0.25, -0.5])),
            consumed: AtomicU64::new(0),
            paused: AtomicBool::new(false),
            upstream_processing: AtomicBool::new(processing),
            telemetry: Arc::new(crate::telemetry::Telemetry::new()),
        });
        let (_tx, rx) = channel();
        let mut callback = Callback::new(Arc::clone(&shared), rx, 48_000, 2);
        crate::output::CLIPPED.store(false, std::sync::atomic::Ordering::Relaxed);
        let mut period = vec![0.0f32; 4];
        callback.fill(&mut period);
        (period, crate::output::CLIPPED.swap(false, std::sync::atomic::Ordering::Relaxed))
    };
    assert_eq!(run(false), (vec![1.5, -2.0, 0.25, -0.5], false), "as decoded: untouched");
    assert_eq!(run(true), (vec![1.0, -1.0, 0.25, -0.5], true), "processed: held at full scale");
}

/// A boosted band is heard in full and a headphone profile's preamp turns nothing down; only what
/// goes past full scale is cut on the way out.
#[test]
fn the_equalizer_and_the_correction_keep_the_level_and_the_clipper_takes_the_rest() {
    let profile = crate::parametric::parse("Preamp: -6 dB\nFilter 1: ON PK Fc 1000 Hz Gain 6 dB Q 1").unwrap();
    let peak = |control: Control, level: f32| {
        let sine =
            (0..48_000).map(|i| (2.0 * std::f64::consts::PI * 1000.0 * i as f64 / 48_000.0).sin() as f32 * level);
        let shared = Arc::new(Shared {
            buffer: Mutex::new(sine.collect()),
            consumed: AtomicU64::new(0),
            paused: AtomicBool::new(false),
            upstream_processing: AtomicBool::new(false),
            telemetry: Arc::new(crate::telemetry::Telemetry::new()),
        });
        let (tx, rx) = channel();
        tx.send(control).unwrap();
        let mut callback = Callback::new(shared, rx, 48_000, 1);
        let mut period = vec![0.0f32; 48_000];
        callback.fill(&mut period);
        period[24_000..].iter().fold(0.0f32, |peak, s| peak.max(s.abs()))
    };
    let equalizer = || Control::Equalizer([0.0, 0.0, 0.0, 0.0, 0.0, 6.0, 0.0, 0.0, 0.0, 0.0]);
    let correction = || Control::Correction(Some(profile.clone()));
    for control in [&equalizer as &dyn Fn() -> Control, &correction] {
        let quiet = peak(control(), 0.25);
        assert!((quiet - 0.25 * 10f32.powf(0.3)).abs() < 1e-3, "a quiet sound gets its 6 dB: {quiet}");
        assert_eq!(peak(control(), 1.0), 1.0, "a loud one is held at full scale");
    }
}

#[test]
fn a_seek_lands_on_the_requested_frame() {
    if !ffmpeg(&["-version"]) {
        eprintln!("SKIPPED: ffmpeg is not on PATH");
        return;
    }
    let dir = std::env::temp_dir().join(format!("nemora-seek-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    // Not on any packet boundary.
    let target = 1.234_567;
    let cases: [(&str, &[&str]); 3] = [
        ("s16.flac", &["-sample_fmt", "s16"]),
        ("s16.wav", &["-c:a", "pcm_s16le"]),
        ("a.mp3", &["-c:a", "libmp3lame"]),
    ];
    for (name, args) in cases {
        let Some(path) = generated(&dir, name, args) else {
            eprintln!("SKIPPED {name}: this ffmpeg cannot encode it");
            continue;
        };
        let (reference, rate, channels) = decoded(&path);
        let mut decoder = Decoder::open(&path).unwrap();
        let landed = decoder.seek(target).unwrap();
        let frame = (landed * rate as f64).round() as usize;
        assert!((landed - target).abs() * rate as f64 <= 1.0, "{name}: landed at {landed}, not {target}");
        let mut block = Vec::new();
        assert!(decoder.next_block(&mut block).unwrap());
        let expected = &reference[frame * channels..frame * channels + block.len().min(256)];
        let got = &block[..expected.len()];
        if name.ends_with(".mp3") {
            // A lossy decoder restarted mid-stream converges within a frame; the timing is what counts.
            let error = expected.iter().zip(got).map(|(a, b)| (a - b).abs()).fold(0.0f32, f32::max);
            assert!(error < 0.05, "{name}: {error} off the reference after the seek");
        } else {
            assert_eq!(got, expected, "{name}: different samples after the seek");
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
}
