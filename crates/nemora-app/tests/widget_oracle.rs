use nemora_app::{
    json::{self, Json},
    outside::widget::{Colours, Feed},
    sound::{Change, Sound, SoundBoard},
};
use serde_json::Value;

#[test]
fn visible_changes_reach_the_widget_once() {
    let cases: Vec<Value> =
        serde_json::from_str(include_str!("../../../fixtures/synthetic/oracle/widget-expected.json")).unwrap();
    let mut feed = Feed::default();
    let mut colours = Colours::default();
    let mut song = Json::Null;
    let (mut enabled, mut playing) = (false, false);
    let mut board = SoundBoard::new(None, 1.0);
    for (i, step) in cases.iter().enumerate() {
        let value = &step["value"];
        let change = |v: &Value| Sound {
            semitones: v["semitones"].as_f64().unwrap(),
            reverb: v["reverb"].as_f64().unwrap(),
            ..Sound::ORIGINAL
        };
        match step["op"].as_str().unwrap() {
            "enabled" => enabled = value.as_bool().unwrap(),
            "playing" => playing = value.as_bool().unwrap(),
            "song" => song = json::parse(&value.to_string()).unwrap(),
            "up" => feed.report_up_next(value.is_object().then(|| json::parse(&value.to_string()).unwrap()).as_ref()),
            "accent" => colours.preset = serde_json::from_value(value.clone()).unwrap(),
            "cover" => colours.applied_cover = serde_json::from_value(value.clone()).unwrap(),
            "playingCover" => colours.playing_cover = serde_json::from_value(value.clone()).unwrap(),
            "sound" => {
                let s = change(value);
                board.set(Change { semitones: Some(s.semitones), reverb: Some(s.reverb), ..Change::default() });
            }
            "version" if value.is_null() => board.nothing_plays(),
            "version" => {
                board.song_started("a:v1", Some((1, value["name"].as_str().unwrap(), change(&value["sound"]))));
                if value["isChanged"] == true {
                    board.set(Change { semitones: Some(-1.9), ..Change::default() });
                }
            }
            "start" | "push" => {}
            unknown => panic!("{unknown}"),
        }
        feed.push(enabled, &song, playing, &board, colours);
        assert_eq!(serde_json::to_value(feed.take_requests()).unwrap(), step["calls"], "step {i}");
    }
}
