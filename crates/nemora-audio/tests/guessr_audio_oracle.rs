//! Identical channel samples in the web and native detectors, without either decoder.
use nemora_audio::analysis::detect_leading_silence;
use nemora_audio::excerpt::{Command, Envelope, Event, STOP_EPSILON, Voice};
use serde_json::Value;
mod common;

#[test]
fn every_ramp_matches_the_web_clock() {
    let data = oracle();
    assert_eq!(data["epsilon"].as_f64(), Some(STOP_EPSILON));
    let cases = data["envelopes"].as_array().unwrap();
    assert_eq!(cases.len(), 81);
    for (i, case) in cases.iter().enumerate() {
        let e = Envelope::snippet(case["offset"].as_f64().unwrap(), case["length"].as_f64().unwrap());
        let actual = [e.lead_in, e.ramp_in, e.fade_out_at, e.duration, e.start_at];
        let expected: Vec<f64> =
            case["expected"].as_array().unwrap().iter().map(|n| n.as_str().unwrap().parse().unwrap()).collect();
        assert_eq!(actual.as_slice(), expected, "envelope {i}");
    }
    assert_eq!(Envelope::snippet(f64::NAN, f64::INFINITY), Envelope::snippet(0.0, 0.0));
}

#[test]
fn twenty_file_starts_land_within_one_output_block() {
    let data = oracle();
    let signals = data["signals"].as_array().unwrap();
    let period = 80;
    for (i, case) in signals[signals.len() - 20..].iter().enumerate() {
        let mut pcm = channel(&case["channels"][0]);
        pcm.resize(24 * 8000, 0.0);
        let wav = common::Wav::new(&format!("track-{i}"), 8000, 1, &pcm);
        let offset = case["expected"].as_str().unwrap().parse::<f64>().unwrap();
        assert_eq!(nemora_audio::analysis::analyse(&wav.0).unwrap(), offset);
        let (tx, rx) = std::sync::mpsc::channel();
        let (mut voice, mut renderer) = Voice::detached(8000, 1, move |e| tx.send(e).unwrap());
        voice.command(Command::Start { token: 1, path: wav.0.clone(), start: offset, length: Some(0.1) });
        let mut output = [0.0; 1120];
        for block in output.chunks_mut(period) {
            voice.pump();
            renderer.fill(block);
        }
        voice.pump();
        let events: Vec<_> = rx.try_iter().collect();
        assert!(matches!(events.first(), Some(Event::Started { token: 1, .. })));
        assert_eq!(events.last(), Some(&Event::Ended { token: 1 }));
        // Count real samples from the file's onset, independently of the reported position.
        let onset = |samples: &[f32]| samples.iter().position(|v| v.abs() > 0.01).unwrap();
        let actual = onset(&pcm) - onset(&output) + 64;
        let wanted = (offset * 8000.0).round() as usize;
        assert!(actual.abs_diff(wanted) < period, "track {i}: {actual} vs {wanted}");
    }
}

fn oracle() -> Value {
    serde_json::from_str(include_str!("../../../fixtures/synthetic/oracle/guessr-audio-expected.json")).unwrap()
}

fn channel(parts: &Value) -> Vec<f32> {
    let mut samples = Vec::new();
    for run in parts.as_array().unwrap() {
        let bits: Vec<u32> = serde_json::from_value(run["bits"].clone()).unwrap();
        samples.extend(bits.into_iter().cycle().take(run["count"].as_u64().unwrap() as usize).map(f32::from_bits));
    }
    samples
}

#[test]
fn same_leading_silence_on_identical_pcm() {
    let data = oracle();
    let cases = data["signals"].as_array().unwrap();
    assert_eq!(cases.len(), 71);
    for (i, case) in cases.iter().enumerate() {
        let channels: Vec<_> = case["channels"].as_array().unwrap().iter().map(channel).collect();
        let planes: Vec<_> = channels.iter().map(Vec::as_slice).collect();
        let offset = detect_leading_silence(
            &planes,
            case["sampleRate"].as_f64().unwrap(),
            case["duration"].as_f64().unwrap(),
            serde_json::from_value(case["options"].clone()).unwrap(),
        );
        assert_eq!(offset, case["expected"].as_str().unwrap().parse::<f64>().unwrap(), "signal {i}");
    }
}
