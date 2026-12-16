//! The real control path and callback with synthetic files and no output device.
mod common;

use common::Wav;
use nemora_audio::dsp::perceptual_gain;
use nemora_audio::excerpt::{Command, Event, Voice};

fn start(wav: &Wav, token: u64, start: f64, length: Option<f64>) -> Command {
    Command::Start { token, path: wav.0.clone(), start, length }
}

#[test]
fn the_paused_main_song_and_its_counters_stay_untouched() {
    use std::sync::atomic::Ordering;
    let (main, mut callback) = nemora_audio::output::Output::detached(48000, 2);
    main.shared.buffer.lock().unwrap().extend([0.125; 960]);
    let mut out = [0.0; 960];
    callback.fill(&mut out);
    let before = main.shared.telemetry.snapshot();
    let wav = Wav::new("isolated", 48000, 1, &[0.75; 7200]);
    let (mut voice, mut renderer) = Voice::detached(48000, 2, |_| {});
    voice.command(start(&wav, 1, 0.02, Some(0.1)));
    voice.pump();
    renderer.fill(&mut out);
    assert_eq!(out[959], 0.75);
    voice.command(Command::Stop);
    assert!(main.shared.paused.load(Ordering::SeqCst));
    assert_eq!(main.shared.consumed.load(Ordering::SeqCst), 0);
    assert_eq!(*main.shared.buffer.lock().unwrap(), [0.125; 960]);
    assert_eq!(main.shared.telemetry.snapshot(), before);
}

#[test]
fn the_thread_of_a_voice_plays_stops_and_ends() {
    use std::time::Duration;
    let wav = Wav::new("thread", 48000, 1, &vec![0.5; 24000]);
    let (tx, rx) = std::sync::mpsc::channel();
    let (player, mut renderer) = nemora_audio::excerpt::Player::open_detached(48000, 2, move |e| {
        let _ = tx.send(e);
    })
    .unwrap();
    let next = || rx.recv_timeout(Duration::from_secs(3)).unwrap();
    player.send(start(&wav, 1, 0.1, None)).unwrap();
    assert!(matches!(next(), Event::Started { token: 1, position } if (position - 0.1).abs() < 0.01));
    player.send(start(&wav, 2, 0.25, None)).unwrap();
    assert_eq!(next(), Event::Stopped { token: 1 });
    assert!(matches!(next(), Event::Started { token: 2, .. }));
    let mut out = [0.0; 960];
    loop {
        renderer.fill(&mut out);
        match rx.recv_timeout(Duration::from_millis(2)) {
            Ok(Event::Ended { token: 2 }) => break,
            Ok(Event::Position { token: 2, .. }) | Err(_) => {}
            Ok(other) => panic!("{other:?}"),
        }
    }
}

#[test]
#[ignore = "opens the default audio device, for a manual WASAPI check"]
fn device_drains_a_silent_snippet() {
    use std::time::Duration;
    let wav = Wav::new("device", 48000, 1, &vec![0.0; 48000]);
    let (tx, rx) = std::sync::mpsc::channel();
    let player = nemora_audio::excerpt::Player::open(move |e| tx.send(e).unwrap()).unwrap();
    player.send(start(&wav, 1, 0.5, Some(0.1))).unwrap();
    let mut progressed = false;
    loop {
        match rx.recv_timeout(Duration::from_secs(3)).unwrap() {
            Event::Position { token: 1, .. } => progressed = true,
            Event::Ended { token: 1 } => break,
            Event::Started { token: 1, .. } => {}
            other => panic!("{other:?}"),
        }
    }
    assert!(progressed);
}

#[test]
fn the_whole_rung_is_full_scale_with_linear_ramps_outside_it() {
    let wav = Wav::new("envelope", 48000, 1, &vec![1.0; 48000]);
    let (mut voice, mut renderer) = Voice::detached(48000, 2, |_| {});
    voice.command(start(&wav, 1, 0.5, Some(0.1)));
    let mut out = [0.0; 2 * 6400];
    for period in out.chunks_mut(512) {
        voice.pump();
        renderer.fill(period);
    }
    for (i, frame) in out.as_chunks::<2>().0.iter().enumerate() {
        let expected = match i {
            0..384 => i as f32 / 384.0,
            384..5184 => 1.0,
            5184..5904 => (5904 - i) as f32 / 720.0,
            _ => 0.0,
        };
        assert_eq!(frame[0], frame[1]);
        assert!((frame[0] - expected).abs() <= f32::EPSILON, "frame {i}: {} vs {expected}", frame[0]);
    }
    voice.command(start(&wav, 2, 0.0, Some(0.1)));
    voice.pump();
    renderer.fill(&mut out[..960]);
    assert_eq!((out[0], out[384], out[768]), (0.0, 0.5, 1.0));
}

#[test]
fn volume_seek_replacement_and_stop_are_immediate_even_with_a_full_buffer() {
    let wav = Wav::new("positive", 8000, 1, &[vec![0.5; 4000], vec![0.25; 4000]].concat());
    let other = Wav::new("negative", 8000, 1, &[-0.5; 8000]);
    let (tx, rx) = std::sync::mpsc::channel();
    let (mut voice, mut renderer) = Voice::detached(8000, 1, move |e| tx.send(e).unwrap());
    let mut block = [0.0; 80];
    voice.command(start(&wav, 1, 0.33, None));
    voice.pump();
    renderer.fill(&mut block);
    assert_eq!(block, [0.5; 80]);
    voice.command(Command::Volume { percent: 50.0, muted: false });
    renderer.fill(&mut block);
    assert_eq!(block, [0.5 * perceptual_gain(50.0) as f32; 80]);
    voice.command(Command::Volume { percent: 100.0, muted: true });
    renderer.fill(&mut block);
    assert_eq!(block, [0.0; 80]);
    voice.pump();
    voice.command(Command::Volume { percent: 100.0, muted: false });
    voice.command(Command::Seek(0.75));
    voice.pump();
    renderer.fill(&mut block);
    assert_eq!(block, [0.25; 80]);
    voice.command(start(&other, 2, 0.0, None));
    voice.pump();
    renderer.fill(&mut block);
    assert_eq!(block, [-0.5; 80]);
    voice.command(Command::Stop);
    renderer.fill(&mut block);
    assert_eq!(block, [0.0; 80]);
    let events: Vec<_> = rx.try_iter().collect();
    assert!(
        matches!(
            events.as_slice(),
            [
                Event::Started { token: 1, .. },
                Event::Position { token: 1, .. },
                Event::Seeked { token: 1, position: 0.75 },
                Event::Stopped { token: 1 },
                Event::Started { token: 2, .. },
                Event::Stopped { token: 2 }
            ]
        ),
        "{events:?}"
    );
    if let Event::Position { position, .. } = events[1] {
        assert!((position - 0.36).abs() <= 1.0 / 8000.0);
    }
}

#[test]
fn eof_and_decode_failure_do_not_repeat_or_resume_the_old_source() {
    let wav = Wav::new("short", 8000, 1, &[0.75; 2001]);
    let (tx, rx) = std::sync::mpsc::channel();
    let (mut voice, mut renderer) = Voice::detached(8000, 1, move |e| tx.send(e).unwrap());
    voice.command(start(&wav, 9, 0.0, None));
    let mut out = [0.0; 2400];
    for block in out.chunks_mut(480) {
        voice.pump();
        renderer.fill(block);
    }
    voice.pump();
    voice.pump();
    assert!(out[..2001].iter().all(|s| *s == 0.75));
    assert!(out[2001..].iter().all(|s| *s == 0.0));
    assert_eq!(rx.try_iter().filter(|e| matches!(e, Event::Ended { token: 9 })).count(), 1);
    voice.command(start(&wav, 10, 0.0, None));
    voice.pump();
    voice.command(Command::Start { token: 11, path: wav.0.with_extension("missing"), start: 0.0, length: None });
    renderer.fill(&mut out);
    assert!(out.iter().all(|s| *s == 0.0));
    assert!(matches!(rx.try_iter().last(), Some(Event::Error { token: 11, .. })));
}

#[test]
fn rate_conversion_keeps_both_channels_until_the_mono_analysis_mix() {
    let mut pcm = vec![0.0; 2 * 44100 * 21];
    for frame in pcm[44100..].as_chunks_mut::<2>().0 {
        frame[1] = 0.5;
    }
    let wav = Wav::new("stereo", 44100, 2, &pcm);
    let offset = nemora_audio::analysis::analyse(&wav.0).unwrap();
    assert_eq!(offset, 0.46);
    let (mut voice, mut renderer) = Voice::detached(48000, 2, |_| {});
    voice.command(start(&wav, 1, offset, Some(0.1)));
    voice.pump();
    let mut out = [0.0; 9600];
    renderer.fill(&mut out);
    let onset = out.as_chunks::<2>().0.iter().position(|f| f[1] > 0.25).unwrap();
    assert!(onset.abs_diff(2304) < 480);
    assert!(out.as_chunks::<2>().0.iter().all(|f| f[0] == 0.0));
    for frame in pcm[44100..].as_chunks_mut::<2>().0 {
        frame[0] = -0.5;
    }
    let cancel = Wav::new("cancel", 44100, 2, &pcm);
    assert_eq!(nemora_audio::analysis::analyse(&cancel.0).unwrap(), 0.0);
}
