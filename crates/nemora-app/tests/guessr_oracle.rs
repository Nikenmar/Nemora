//! The synthetic web saves are compared as text, including every key in each history entry.
use nemora_app::guessr::*;
use serde_json::{Value, from_value, json};
use std::sync::LazyLock;

static DATA: LazyLock<Value> = LazyLock::new(|| {
    serde_json::from_str(include_str!("../../../fixtures/synthetic/oracle/guessr-expected.json")).unwrap()
});

fn cases(key: &str, count: usize) -> &'static [Value] {
    let all = DATA[key].as_array().unwrap();
    assert_eq!(all.len(), count);
    all
}

#[test]
fn constants_match_the_view() {
    let c = &DATA["constants"];
    assert_eq!(c["SONG_GUESSR_GUESS_INPUT_ID"], GUESS_INPUT_ID);
    assert_eq!(c["SONG_GUESSR_PANEL_ATTRIBUTE"], PANEL_ATTRIBUTE);
    assert_eq!(c["SONG_GUESSR_STORAGE_KEY"], STORAGE_KEY);
    assert_eq!(c["SONG_GUESSR_RECENT_ROUNDS_CAP"], RECENT_ROUNDS_CAP);
    assert_eq!(c["SONG_GUESSR_MAX_ATTEMPTS"], MAX_ATTEMPTS);
    assert_eq!(from_value::<Vec<f64>>(c["SONG_GUESSR_SNIPPETS"].clone()).unwrap(), SNIPPETS);
}

#[test]
fn keys_labels_and_guesses() {
    for case in cases("matching", 125) {
        let answer: Song = from_value(case["answer"].clone()).unwrap();
        let guess: Song = from_value(case["guess"].clone()).unwrap();
        assert_eq!(normalize_guess_text(&answer.title), case["key"]);
        assert_eq!(guess.label(), case["label"]);
        assert_eq!(answer.is_correct_guess(&guess), case["correct"]);
    }
}

#[test]
fn share_grids() {
    for case in cases("share", 55) {
        let attempts: Vec<Attempt> = from_value(case["attempts"].clone()).unwrap();
        assert_eq!(
            build_share_text(&attempts, case["won"].as_bool().unwrap(), case["label"].as_str().unwrap()),
            case["text"]
        );
    }
}

#[test]
fn saves_and_recent_ids() {
    for (i, case) in cases("persistence", 76).iter().enumerate() {
        let state = State::load(case["input"].as_str().unwrap());
        assert_eq!(state.save(), case["output"], "save {i}");
        for (j, cap) in
            [None, Some(-1.0), Some(0.0), Some(1.0), Some(2.9), Some(70.0), Some(f64::INFINITY)].into_iter().enumerate()
        {
            let mut copy = state.clone();
            copy.push_recent_song_id("x", cap);
            assert_eq!(copy.save(), case["pushed"][j], "save {i}, cap {cap:?}");
        }
    }
}

#[test]
fn stats_after_every_round() {
    let mut stats = Stats::default();
    assert_eq!(stats.win_percentage(), 0.0);
    assert_eq!(stats.average_win_attempts(), 0.0);
    for (i, case) in cases("results", 96).iter().enumerate() {
        stats.apply(&from_value(case["result"].clone()).unwrap());
        assert_eq!(stats.json().stringify(), case["output"], "round {i}");
        assert_eq!(stats.win_percentage(), case["percentage"].as_f64().unwrap());
        assert_eq!(stats.average_win_attempts(), case["average"].as_f64().unwrap());
        assert_eq!(json!(stats.most_missed(case["limit"].as_i64().unwrap() as isize)), case["missed"]);
    }
}
