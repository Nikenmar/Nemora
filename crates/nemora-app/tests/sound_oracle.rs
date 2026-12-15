//! `nemora_app::sound` and `nemora_app::equalizer` against the web view's sound modules (3.0.5) in
//! Node (`tools/oracle/sound.ts`): the names of 400 sounds, the equalizer's table, and 200 random
//! lives of the panel with songs and versions playing.

use nemora_app::player::ReverbSize;
use nemora_app::sound::{
    Change, Owner, Preset, Sound, SoundBoard, Unit, own_name, speed_label, speed_tag, version_tag,
};
use nemora_app::{equalizer, json};
use serde_json::Value;

fn expected() -> Value {
    let path = format!("{}/../../fixtures/synthetic/oracle/sound-expected.json", env!("CARGO_MANIFEST_DIR"));
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

fn sound(value: &Value) -> Sound {
    Sound {
        semitones: value["semitones"].as_f64().unwrap(),
        keep_pitch: value["keepPitch"].as_bool().unwrap(),
        reverb: value["reverb"].as_f64().unwrap(),
        size: ReverbSize::named(value["size"].as_str().unwrap()),
    }
}

fn unit(value: &Value) -> Unit {
    match value.as_str().unwrap() {
        "x" => Unit::Factor,
        "%" => Unit::Percent,
        _ => Unit::Semitones,
    }
}

fn close(a: f64, b: &Value) -> bool {
    (a - b.as_f64().unwrap()).abs() < 1e-9
}

fn assert_sound(got: &Sound, want: &Value, at: &str) {
    assert!(close(got.semitones, &want["semitones"]), "semitones {}, {at}", got.semitones);
    assert_eq!(Sound { semitones: 0.0, ..*got }, Sound { semitones: 0.0, ..sound(want) }, "{at}");
}

fn preset_name(preset: Preset) -> &'static str {
    preset.label().strip_prefix("sound.preset.").unwrap()
}

#[test]
fn sounds_are_called_as_in_the_view() {
    for case in expected()["names"].as_array().unwrap() {
        let sound = sound(&case["sound"]);
        assert_eq!(sound.tag().as_deref(), case["tag"].as_str(), "{case}");
        assert_eq!(speed_tag(sound.semitones), case["speed"].as_str(), "{case}");
        assert_eq!(version_tag(case["name"].as_str().unwrap(), &sound), case["version"], "{case}");
        assert_eq!(sound.preset().map(preset_name), case["preset"].as_str(), "{case}");
        assert_eq!(sound.effect_name(|preset| format!("<{}>", preset_name(preset))), case["effect"], "{case}");
        let labels = [Unit::Semitones, Unit::Factor, Unit::Percent].map(|unit| speed_label(sound.semitones, unit));
        assert_eq!(serde_json::json!(labels), case["labels"], "{case}");
    }
}

#[test]
fn the_equalizer_is_the_views() {
    let data = expected();
    assert_eq!(serde_json::json!(equalizer::BANDS), data["equalizer"]["bands"]);
    let presets = data["equalizer"]["presets"].as_array().unwrap();
    assert_eq!(presets.len(), equalizer::PRESETS.len());
    for ((name, gains), want) in equalizer::PRESETS.iter().zip(presets) {
        assert_eq!(*name, want[0]);
        let saved = json::parse(&want[1].to_string()).unwrap();
        assert_eq!(equalizer::gains_of(&saved), *gains, "{name}");
        assert_eq!(equalizer::gains_of(&equalizer::to_json(gains)), *gains, "{name}");
        assert_eq!(equalizer::preset_of(gains), Some(*name));
    }
}

fn assert_board(board: &SoundBoard, want: &Value, at: &str) {
    let applied = board.heard().applied();
    assert!(close(applied.varispeed, &want["given"]["varispeed"]), "varispeed {}, {at}", applied.varispeed);
    assert!(close(applied.speed, &want["given"]["speed"]), "speed {}, {at}", applied.speed);
    assert!(close(applied.reverb, &want["given"]["reverb"]), "reverb, {at}");
    assert_eq!(applied.size.name(), want["given"]["size"], "{at}");
    assert_sound(board.panel(), &want["panel"], at);
    assert_eq!(board.unit, unit(&want["panel"]["unit"]), "{at}");
    assert_sound(board.heard(), &want["heard"], at);
    assert_eq!(board.tag().as_deref(), want["tag"].as_str(), "{at}");
    match board.playing() {
        None => assert!(want["playing"].is_null(), "{at}"),
        Some(playing) => {
            let id = if let Owner::Version(id) = playing.owner { id } else { -1 };
            let got = serde_json::json!({ "id": id, "name": playing.name, "isChanged": playing.is_changed });
            assert_eq!(got, want["playing"], "{at}");
        }
    }
    for (song, own) in want["own"].as_object().unwrap() {
        let got = board.own_of(song).unwrap_or_else(|| panic!("{song} has a sound, {at}"));
        assert_sound(got, own, at);
        assert_eq!(own_name(got), own["name"], "{at}");
    }
}

#[test]
fn the_panel_lives_as_the_views() {
    for (l, life) in expected()["lives"].as_array().unwrap().iter().enumerate() {
        let start = &life["start"];
        let mut board = SoundBoard::new(start["saved"].as_str(), start["rate"].as_f64().unwrap());
        assert_board(&board, start, &format!("life {l}, the start"));
        let mut playing: Option<String> = None;
        for (i, step) in life["steps"].as_array().unwrap().iter().enumerate() {
            let op = &step["op"];
            match op[0].as_str().unwrap() {
                "set" => {
                    let change = Change {
                        semitones: op[1]["semitones"].as_f64(),
                        keep_pitch: op[1]["keepPitch"].as_bool(),
                        reverb: op[1]["reverb"].as_f64(),
                        size: op[1]["size"].as_str().map(ReverbSize::named),
                    };
                    if change != Change::default() {
                        board.set(change);
                    }
                }
                "unit" => board.unit = unit(&op[1]),
                "song" => {
                    let row = op[1].as_str().unwrap();
                    let version = op[2]
                        .is_object()
                        .then(|| (op[2]["id"].as_i64().unwrap(), op[2]["name"].as_str().unwrap(), sound(&op[2])));
                    playing = version.is_none().then(|| row.to_owned());
                    board.song_started(row, version);
                }
                "switch" => {
                    let to = op[2].is_object().then(|| sound(&op[2]));
                    board.switch(op[1].as_str().unwrap(), to, playing.as_deref());
                }
                "save own" => {
                    if let Some(now) = board.playing().filter(|now| now.owner == Owner::Song) {
                        let (sound, row) = (now.sound, playing.clone().unwrap());
                        board.switch(&row, Some(sound), Some(&row));
                    }
                }
                "speed" => drop(board.set_playback_rate(op[1].as_f64().unwrap())),
                other => panic!("{other}"),
            }
            assert_board(&board, &step["after"], &format!("life {l} step {i}: {op}"));
            let again = SoundBoard::new(Some(&board.saved_text()), 1.0);
            assert_eq!((again.panel(), again.unit), (board.panel(), board.unit));
        }
    }
}
