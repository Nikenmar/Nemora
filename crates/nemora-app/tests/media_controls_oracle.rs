use nemora_app::{
    json::{self, Json},
    outside::media_controls::{Fallbacks, NowPlaying, is_trigger, now_playing},
    playback::Request,
};
use serde_json::Value;

fn decode_number(value: &Value) -> f64 {
    match value {
        Value::Number(n) => n.as_f64().unwrap(),
        Value::String(s) => match s.as_str() {
            "NaN" => f64::NAN,
            "Infinity" => f64::INFINITY,
            "-Infinity" => f64::NEG_INFINITY,
            "-0" => -0.0,
            other => panic!("unexpected number string: {other}"),
        },
        other => panic!("unexpected number value: {other}"),
    }
}

fn assert_now_eq(actual: Option<NowPlaying>, expected: &Value, context: &str) {
    if expected.is_null() {
        assert_eq!(actual, None, "{context}");
        return;
    }
    let actual = actual.unwrap_or_else(|| panic!("{context}: expected Some, got None"));
    let expected_obj = expected.as_object().expect("expected object");
    let actual_val = serde_json::to_value(&actual).unwrap();
    let actual_obj = actual_val.as_object().unwrap();
    let mut actual_keys: Vec<&str> = actual_obj.keys().map(String::as_str).collect();
    let mut expected_keys: Vec<&str> = expected_obj.keys().map(String::as_str).collect();
    actual_keys.sort_unstable();
    expected_keys.sort_unstable();
    assert_eq!(actual_keys, expected_keys, "{context}: field names differ");

    let expected_parsed: NowPlaying = serde_json::from_value(expected.clone()).unwrap();
    assert_eq!(actual, expected_parsed, "{context}");
    assert_eq!(actual.duration.to_bits(), expected_parsed.duration.to_bits(), "{context}: duration bits");
    assert_eq!(actual.position.to_bits(), expected_parsed.position.to_bits(), "{context}: position bits");
}

#[test]
fn system_media_matches_oracle() {
    let fixture: Value =
        serde_json::from_str(include_str!("../../../fixtures/synthetic/oracle/media-controls-expected.json")).unwrap();

    for (i, case) in fixture["direct"].as_array().unwrap().iter().enumerate() {
        let label = case["label"].as_str().unwrap();
        let song = json::parse(&case["song"].to_string()).unwrap();
        let duration = decode_number(&case["duration"]);
        let duration = duration.is_finite().then_some(duration);
        let position = decode_number(&case["position"]);
        let playing = case["playing"].as_bool().unwrap();
        let fallbacks = Fallbacks {
            artist: case["fallbacks"]["artist"].as_str().unwrap().to_owned(),
            album: case["fallbacks"]["album"].as_str().unwrap().to_owned(),
        };

        let calls = case["calls"].as_array().unwrap();
        assert_eq!(calls.len(), 1, "direct case {i} ({label})");
        assert_eq!(calls[0]["name"], "smtc_update", "direct case {i} ({label})");
        let actual = now_playing(&song, duration, position, playing, &fallbacks);
        assert_now_eq(actual, &calls[0]["payload"]["now"], &format!("direct case {i} ({label})"));
    }

    let fallbacks = Fallbacks { artist: "Unknown artist".to_owned(), album: "Unknown album".to_owned() };
    let mut song = Json::Null;
    let mut duration: Option<f64> = None;
    let mut position = 0.0;
    let mut paused = true;

    for (i, step) in fixture["events"].as_array().unwrap().iter().enumerate() {
        match step["op"].as_str().unwrap() {
            "state" => {
                if !step["song"].is_null() {
                    song = json::parse(&step["song"].to_string()).unwrap();
                }
                if !step["duration"].is_null() {
                    let d = decode_number(&step["duration"]);
                    duration = d.is_finite().then_some(d);
                }
                if !step["position"].is_null() {
                    position = decode_number(&step["position"]);
                }
                if let Some(p) = step["paused"].as_bool() {
                    paused = p;
                }
                assert!(step["calls"].as_array().unwrap().is_empty(), "event step {i}");
            }
            "event" => {
                let event = step["event"].as_str().unwrap();
                let request = match event {
                    "play" => Some(Request::PlayingChanged(true)),
                    "pause" => Some(Request::PlayingChanged(false)),
                    "seeked" => Some(Request::Sought),
                    "durationchange" => Some(Request::LengthChanged),
                    "loadstart" | "canplay" | "timeupdate" | "seeking" | "error" | "ended" => None,
                    other => panic!("unknown event {other}"),
                };
                let calls = step["calls"].as_array().unwrap();
                if let Some(req) = request.filter(is_trigger) {
                    assert_eq!(calls.len(), 1, "event step {i} ({event}, {req:?})");
                    assert_eq!(calls[0]["name"], "smtc_update");
                    let actual = now_playing(&song, duration, position, !paused, &fallbacks);
                    assert_now_eq(actual, &calls[0]["payload"]["now"], &format!("event step {i} ({event})"));
                } else {
                    assert!(calls.is_empty(), "event step {i} ({event}) should not update SMTC");
                }
            }
            other => panic!("unknown op {other}"),
        }
    }
}
