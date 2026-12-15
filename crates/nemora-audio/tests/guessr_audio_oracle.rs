//! Identical channel samples in the web and native detectors, without either decoder.
use nemora_audio::analysis::detect_leading_silence;
use serde_json::Value;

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
