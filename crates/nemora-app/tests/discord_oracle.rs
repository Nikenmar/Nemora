use nemora_app::{
    json::{self, Json},
    outside::discord::{Activity, Labels, Presence, Request, Snapshot, is_trigger},
    playback::Request as PlaybackRequest,
};
use serde_json::Value;

fn decode_number(value: &Value) -> f64 {
    match value {
        Value::Number(n) => n.as_f64().unwrap(),
        Value::String(s) => match s.as_str() {
            "NaN" => f64::NAN,
            "Infinity" => f64::INFINITY,
            "-Infinity" => f64::NEG_INFINITY,
            other => panic!("unexpected number string: {other}"),
        },
        other => panic!("unexpected number value: {other}"),
    }
}

#[test]
fn discord_presence_matches_oracle() {
    let cases: Vec<Value> =
        serde_json::from_str(include_str!("../../../fixtures/synthetic/oracle/discord-expected.json")).unwrap();
    let labels = Labels {
        untitled_song: "An untitled song".to_owned(),
        unknown_artist: "an unknown artist".to_owned(),
        nora_on_github: "Nemora on GitHub".to_owned(),
    };
    let mut presence = Presence::default();
    let mut song = Json::Object(Default::default());
    let mut duration: Option<f64> = None;
    let mut position = 0.0;
    let mut paused = true;

    for (i, entry) in cases.iter().enumerate() {
        let now = entry["now"].as_f64().unwrap();
        let wall_clock = entry["wallClock"].as_i64().unwrap();
        let step = &entry["step"];
        match step["op"].as_str().unwrap() {
            "enable" => presence.set_enabled(step["enabled"].as_bool().unwrap()),
            "state" => {
                if let Some(obj) = step.as_object()
                    && let Some(raw_song) = obj.get("song")
                {
                    song = json::parse(&raw_song.to_string()).unwrap();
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
            }
            "event" => {
                let event = step["event"].as_str().unwrap();
                let req = match event {
                    "play" => Some(PlaybackRequest::PlayingChanged(true)),
                    "pause" => Some(PlaybackRequest::PlayingChanged(false)),
                    "seeked" => Some(PlaybackRequest::Sought),
                    "durationchange" => Some(PlaybackRequest::LengthChanged),
                    "timeupdate" | "ended" => None,
                    other => panic!("unknown event {other}"),
                };
                if req.as_ref().is_some_and(is_trigger) {
                    let snapshot = Snapshot {
                        song: &song,
                        duration,
                        position,
                        paused,
                        wall_clock_ms: wall_clock,
                        tag: None,
                        rate: 1.0,
                    };
                    presence.report(snapshot, now, &labels);
                }
            }
            "advance" => {
                while presence.wakes_at().is_some_and(|at| at <= now) {
                    presence.wake(now);
                }
            }
            other => panic!("unknown op {other}"),
        }

        let actual = presence.take_requests();
        let expected = entry["calls"].as_array().unwrap();
        assert_eq!(actual.len(), expected.len(), "step {i}: {actual:?} vs {expected:?}");
        for (j, (req, exp)) in actual.iter().zip(expected.iter()).enumerate() {
            match req {
                Request::Disconnect => {
                    assert_eq!(exp["op"], "disconnect", "step {i} call {j}");
                }
                Request::SetActivity { activity, .. } => {
                    assert_eq!(exp["op"], "setActivity", "step {i} call {j}");
                    let mut expected = exp["activity"].clone();
                    // 3.0.5 showed a stand-in for an artist without a picture; since 3.1 there is none.
                    if expected["smallImage"] == "song_artwork" || expected["smallImage"] == "" {
                        let fields = expected.as_object_mut().unwrap();
                        fields.remove("smallImage");
                        fields.remove("smallText");
                    }
                    let exp_activity: Activity = serde_json::from_value(expected.clone()).unwrap();
                    assert_eq!(**activity, exp_activity, "step {i} call {j}");
                    assert_eq!(serde_json::to_value(activity).unwrap(), expected, "step {i} call {j} JSON");
                }
            }
        }
    }
}
