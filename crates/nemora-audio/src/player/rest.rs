//! The device stream stops after a while of silence and starts again with the music, which goes on
//! from the very frame it stopped at.

use std::path::PathBuf;

use super::*;

const RATE: u32 = 48_000;
/// The left channel counts frames in 16-bit steps, so any frame lost or repeated is seen.
const FRAMES: usize = RATE as usize * 2;

fn counting_wav(name: &str) -> PathBuf {
    let path = std::env::temp_dir().join(format!("nemora-rest-{name}-{}.wav", std::process::id()));
    let data = (FRAMES * 4) as u32;
    let mut bytes = Vec::with_capacity(44 + data as usize);
    bytes.extend_from_slice(b"RIFF");
    bytes.extend_from_slice(&(36 + data).to_le_bytes());
    bytes.extend_from_slice(b"WAVEfmt ");
    bytes.extend_from_slice(&16u32.to_le_bytes());
    bytes.extend_from_slice(&1u16.to_le_bytes());
    bytes.extend_from_slice(&2u16.to_le_bytes());
    bytes.extend_from_slice(&RATE.to_le_bytes());
    bytes.extend_from_slice(&(RATE * 4).to_le_bytes());
    bytes.extend_from_slice(&4u16.to_le_bytes());
    bytes.extend_from_slice(&16u16.to_le_bytes());
    bytes.extend_from_slice(b"data");
    bytes.extend_from_slice(&data.to_le_bytes());
    for frame in 0..FRAMES {
        let sample = (frame % 16_000) as i16;
        bytes.extend_from_slice(&sample.to_le_bytes());
        bytes.extend_from_slice(&sample.to_le_bytes());
    }
    std::fs::write(&path, bytes).unwrap();
    path
}

/// One turn of the player's loop at `now`, then one device period if the stream runs.
fn turn(engine: &mut Engine, callback: &mut crate::output::Callback, now: Instant) -> Vec<f32> {
    engine.top_up();
    engine.report();
    engine.rest_when_silent(now);
    let mut period = vec![0.0f32; 480 * 2];
    if !engine.output.is_resting() {
        callback.fill(&mut period);
    }
    period
}

#[test]
fn the_stream_rests_after_a_long_pause_and_goes_on_from_the_same_frame() {
    let path = counting_wav("pause");
    let (output, mut callback) = Output::detached(RATE, 2);
    let mut engine = Engine::new(output, Box::new(|_| {}));
    engine.apply_volume();
    let start = Instant::now();

    engine.handle(Command::Load { token: 1, path: path.clone(), play: true, at: 0.0 });
    for _ in 0..50 {
        turn(&mut engine, &mut callback, start);
    }
    assert!(!engine.output.is_resting(), "a playing player keeps its stream");
    turn(&mut engine, &mut callback, start + REST_AFTER * 3);
    assert!(!engine.output.is_resting(), "however long it plays");

    engine.handle(Command::Pause);
    let paused = start + REST_AFTER * 4;
    for _ in 0..50 {
        turn(&mut engine, &mut callback, paused);
    }
    turn(&mut engine, &mut callback, paused + REST_AFTER / 2);
    assert!(!engine.output.is_resting(), "a short pause resumes on a running stream");
    let consumed = engine.output.shared.consumed.load(Ordering::SeqCst);
    turn(&mut engine, &mut callback, paused + REST_AFTER);
    assert!(engine.output.is_resting(), "a long one stops it");

    engine.handle(Command::Play);
    assert!(!engine.output.is_resting(), "playing starts it again");
    let mut heard = Vec::new();
    for _ in 0..60 {
        heard.extend(turn(&mut engine, &mut callback, paused + REST_AFTER * 2));
    }
    // The fade in is over well before the last period, so its samples are the file's own.
    let last = &heard[heard.len() - 480 * 2..];
    let expected = (consumed as usize + 59 * 480) % 16_000;
    let got = (last[0] * 32_768.0).round() as usize;
    assert_eq!(got, expected, "no frame lost or played twice around the rest");
    let _ = std::fs::remove_file(path);
}

#[test]
fn a_player_with_nothing_to_play_rests_and_a_song_loaded_then_starts_it() {
    let path = counting_wav("empty");
    let (output, mut callback) = Output::detached(RATE, 2);
    let mut engine = Engine::new(output, Box::new(|_| {}));
    let start = Instant::now();
    turn(&mut engine, &mut callback, start);
    turn(&mut engine, &mut callback, start + REST_AFTER);
    assert!(engine.output.is_resting());

    // The last session's song waits, paused: that is no reason to start the device.
    engine.handle(Command::Load { token: 1, path: path.clone(), play: false, at: 1.0 });
    turn(&mut engine, &mut callback, start + REST_AFTER);
    assert!(engine.output.is_resting());

    engine.handle(Command::Play);
    let mut peak = 0.0f32;
    for _ in 0..60 {
        let period = turn(&mut engine, &mut callback, start + REST_AFTER * 2);
        peak = period.iter().fold(peak, |peak, sample| peak.max(sample.abs()));
    }
    assert!(!engine.output.is_resting());
    assert!(peak > 0.0, "the song is heard");
    let _ = std::fs::remove_file(path);
}
