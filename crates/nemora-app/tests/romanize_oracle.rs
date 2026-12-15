//! The three romanizations of lyrics against the JavaScript packages the web view uses
//! (`tools/oracle/romanize.ts`): Japanese word by word, its reading and the final text apart, so a
//! difference shows where it comes from.

use nemora_app::lyrics::{pinyin, romaja, romanize};
use serde_json::{Value, json};

fn expected() -> Value {
    let path = format!("{}/../../fixtures/synthetic/oracle/romanize-expected.json", env!("CARGO_MANIFEST_DIR"));
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

/// Compares every case and reports all that differ, not the first one.
fn compare<'a>(what: &str, cases: impl Iterator<Item = &'a Value>, ours: impl Fn(&str) -> Value) {
    let (count, differ) = differences(cases, ours);
    assert!(count > 0, "{what}: no cases");
    assert!(differ.is_empty(), "{what}: {} of {count} differ\n{}", differ.len(), differ.join("\n"));
}

fn differences<'a>(cases: impl Iterator<Item = &'a Value>, ours: impl Fn(&str) -> Value) -> (usize, Vec<String>) {
    let mut count = 0;
    let mut differ = Vec::new();
    for case in cases {
        count += 1;
        let Value::Object(ours) = ours(case["input"].as_str().unwrap()) else { unreachable!() };
        for (key, value) in ours {
            if value != case[&key] {
                differ.push(format!("{} {key}:\n  web  {}\n  here {value}", case["input"], case[&key]));
            }
        }
    }
    (count, differ)
}

fn japanese(text: &str) -> Value {
    let tokens: Vec<Value> = romanize::tokenize(text)
        .into_iter()
        .map(|t| json!([t.surface_form, t.pos, t.reading, t.pronunciation]))
        .collect();
    json!({
        "hasConvertible": romanize::has_convertible_character(text),
        "tokens": tokens,
        "kana": romanize::to_katakana_spaced(text),
        "output": romanize::convert_text(text),
    })
}

fn chinese(text: &str) -> Value {
    json!({
        "detectLanguage": pinyin::detect_chinese(text).as_str(),
        "hasConvertible": pinyin::has_convertible_character(text),
        "output": pinyin::convert_text(text),
    })
}

fn korean(text: &str) -> Value {
    json!({
        "hasConvertible": romaja::has_convertible_character(text),
        "result": match romaja::convert_text(text) {
            Ok(value) => json!({ "ok": true, "value": value }),
            Err(error) => json!({ "ok": false, "error": error.to_string() }),
        },
    })
}

#[test]
fn japanese_as_kuroshiro() {
    compare("japanese", expected()["japanese"].as_array().unwrap().iter(), japanese);
}

#[test]
fn chinese_as_pinyin_pro() {
    compare("chinese", expected()["chinese"].as_array().unwrap().iter(), chinese);
}

#[test]
fn korean_as_romaja() {
    let expected = expected();
    compare("korean", expected["korean"].as_array().unwrap().iter(), korean);
    // All 11172 syllables, and every final with every initial after it.
    for key in ["hangulSyllableChunks", "hangulTransitionPairs"] {
        let plain = |text: &str| json!({ "output": romaja::romanize_hangul(text).unwrap() });
        compare(key, expected[key].as_array().unwrap().iter(), plain);
    }
}

#[test]
fn mixed_lines_in_every_romanization() {
    let expected = expected();
    let mixed = expected["mixed"].as_array().unwrap();
    for (key, ours) in
        [("japanese", japanese as fn(&str) -> Value), ("chinese", chinese as fn(&str) -> Value), ("korean", korean)]
    {
        let cases: Vec<Value> = mixed
            .iter()
            .map(|case| {
                let mut one = case[key].clone();
                one["input"] = case["input"].clone();
                one
            })
            .collect();
        compare(key, cases.iter(), ours);
    }
}

/// The random line where two ways to read it cost exactly the same: ours takes the other one (see
/// the order of words in `romanize.rs`).
const TIED: &str = concat!(
    "\"ゥ時明心ィ歌歌ヶヶ日\" japanese:\n",
    "  web  \"u ji mei shin i uta ka ヶヶ bi\"\n",
    "  here \"u ji mei shin i ka uta ヶヶ bi\"",
);

/// Pieces of every script, emoji and marks put together at random.
#[test]
fn random_lines() {
    let (count, differ) = differences(expected()["random"].as_array().unwrap().iter(), |text| {
        json!({
            "japanese": romanize::convert_text(text),
            "chinese": pinyin::convert_text(text),
            "chineseConvertible": pinyin::has_convertible_character(text),
            "korean": korean(text)["result"],
        })
    });
    assert_eq!((count, differ), (3000, vec![TIED.to_owned()]));
}

#[test]
fn blank_text() {
    assert_eq!(romanize::tokenize(" \u{3000}\n"), []);
    assert_eq!(romanize::convert_text(""), "");
}
