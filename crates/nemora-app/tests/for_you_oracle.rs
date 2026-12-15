//! `nemora_app::for_you` against the web view's For you (3.0.5) in Node (`tools/oracle/for-you.ts`).

use nemora_app::for_you::{ForYou, Question, length_text, mix_summary, part_text, reason_text};
use nemora_core::shuffle::Options;
use nemora_core::smartlists::{Mix, Part, Reason};
use nemora_i18n::Catalog;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

fn oracle() -> Value {
    let path = format!("{}/../../fixtures/synthetic/oracle/for-you-expected.json", env!("CARGO_MANIFEST_DIR"));
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

fn read<T: DeserializeOwned>(value: &Value) -> T {
    serde_json::from_value(value.clone()).unwrap()
}

#[test]
fn for_you_asks_and_keeps_as_the_view() {
    for (l, steps) in oracle()["lives"].as_array().unwrap().iter().enumerate() {
        let mut for_you = ForYou::default();
        let (mut intensity, mut night) = (0.6, false);
        let mut asked: Vec<Option<(bool, Question)>> = Vec::new();
        for (i, step) in steps.as_array().unwrap().iter().enumerate() {
            let op = &step["op"];
            let at = format!("life {l} step {i}: {op}");
            let by = (intensity, Options { night, ..Options::default() });
            let before = (for_you.mix().cloned(), for_you.lists().map(<[_]>::to_vec));
            let mut changed = false;
            let question = match op[0].as_str().unwrap() {
                "mix" => for_you.load_mix(op[1].as_str().unwrap(), by).map(|question| (true, question)),
                "new mix" => Some((true, for_you.new_mix(op[1].as_str().unwrap(), by))),
                "lists" => for_you.load_lists(by).map(|question| (false, question)),
                "answer" => {
                    let (is_mix, question) = asked[op[1].as_u64().unwrap() as usize].take().unwrap();
                    changed = if is_mix {
                        for_you.mix_read(question, read(&op[2]))
                    } else {
                        for_you.lists_read(question, read(&op[2]))
                    };
                    None
                }
                "songs changed" => {
                    for_you.songs_changed();
                    None
                }
                "setting" => {
                    match op[1].as_str().unwrap() {
                        "isNightShuffleEnabled" => night = op[2] == true,
                        _ => intensity = op[2].as_f64().unwrap(),
                    }
                    None
                }
                _ => None,
            };
            let want = step["asks"].as_array().unwrap();
            assert_eq!(usize::from(question.is_some()), want.len(), "{at}");
            if let Some((is_mix, question)) = question {
                let want = &want[0];
                assert_eq!(question.options(), read::<Options>(&want["options"]), "{at}");
                assert_eq!(question.intensity(), want["intensity"].as_f64().unwrap(), "{at}");
                assert_eq!(is_mix, want["name"] == "mix_of_day", "{at}");
                if is_mix {
                    assert_eq!(
                        (json!(question.today()), json!(question.fresh())),
                        (want["today"].clone(), want["fresh"].clone()),
                        "{at}"
                    );
                }
                asked.push(Some((is_mix, question)));
            }
            assert_eq!(for_you.mix().cloned(), read::<Option<Mix>>(&step["mix"]), "{at}");
            assert_eq!(json!(for_you.lists()), step["lists"], "{at}");
            assert_eq!(changed, before != (for_you.mix().cloned(), for_you.lists().map(<[_]>::to_vec)), "{at}");
        }
    }
}

#[test]
fn for_you_says_what_the_view_says() {
    for case in oracle()["texts"].as_array().unwrap() {
        let texts = Catalog::bundled(case["language"].as_str().unwrap());
        let (mix, reason, part): (Mix, Reason, Part) = (read(&case["mix"]), read(&case["reason"]), read(&case["part"]));
        let said = [reason_text(&reason, &texts), part_text(part, &mix, &texts), mix_summary(&mix, &texts)];
        assert_eq!(json!(said), case["said"], "{case}");
    }
}

#[test]
fn a_length_is_in_hours_from_an_hour_on() {
    let texts = Catalog::bundled("en");
    let said = |seconds| length_text(seconds, &texts);
    let got = [said(0.0), said(3569.0), said(3570.0), said(7384.0)];
    assert_eq!(got, ["0 min", "59 min", "1 h 0 min", "2 h 3 min"]);
}
