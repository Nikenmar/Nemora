//! `nemora_i18n::intl` against Intl in Edge, the engine of WebView2 (`tools/oracle/intl.ts`): every
//! option set the view uses on 50 dates, 27 numbers, 16 lists and 26 plural counts, in all 13
//! languages. The text must be the same to the character.

use nemora_i18n::intl::{DateSet, LocalDateTime, format_date, format_list, format_number, plural_category};
use serde_json::Value;

fn expected() -> Value {
    let path = format!("{}/../../fixtures/synthetic/oracle/intl-expected.json", env!("CARGO_MANIFEST_DIR"));
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

fn report(what: &str, total: usize, failures: Vec<String>) {
    assert!(
        failures.is_empty(),
        "{what}: {} of {total} differ:\n{}",
        failures.len(),
        failures.iter().take(40).cloned().collect::<Vec<_>>().join("\n")
    );
}

#[test]
fn dates_match_intl() {
    let data = expected();
    let cases = data["dates"].as_array().unwrap();
    let mut failures = Vec::new();
    for case in cases {
        let locale = case["locale"].as_str().unwrap();
        let set = DateSet::from_name(case["set"].as_str().unwrap()).unwrap();
        let c: Vec<i64> = case["civil"].as_array().unwrap().iter().map(|v| v.as_i64().unwrap()).collect();
        let at = LocalDateTime::new(c[0] as i32, c[1] as u8, c[2] as u8, c[3] as u8, c[4] as u8, c[5] as u8);
        let ours = format_date(locale, set, &at);
        let theirs = case["text"].as_str().unwrap();
        if ours != theirs {
            failures.push(format!("{locale} {set:?} {c:?}: ours {ours:?}, Intl {theirs:?}"));
        }
    }
    report("dates", cases.len(), failures);
}

#[test]
fn numbers_match_intl() {
    let data = expected();
    let cases = data["numbers"].as_array().unwrap();
    let mut failures = Vec::new();
    for case in cases {
        let locale = case["locale"].as_str().unwrap();
        let n = case["n"].as_f64().unwrap();
        let ours = format_number(locale, n);
        let theirs = case["text"].as_str().unwrap();
        if ours != theirs {
            failures.push(format!("{locale} {n}: ours {ours:?}, Intl {theirs:?}"));
        }
    }
    report("numbers", cases.len(), failures);
}

#[test]
fn lists_match_intl() {
    let data = expected();
    let cases = data["lists"].as_array().unwrap();
    let mut failures = Vec::new();
    for case in cases {
        let locale = case["locale"].as_str().unwrap();
        let items: Vec<&str> = case["items"].as_array().unwrap().iter().map(|v| v.as_str().unwrap()).collect();
        let ours = format_list(locale, &items);
        let theirs = case["text"].as_str().unwrap();
        if ours != theirs {
            failures.push(format!("{locale} {items:?}: ours {ours:?}, Intl {theirs:?}"));
        }
    }
    report("lists", cases.len(), failures);
}

#[test]
fn plurals_match_intl() {
    let data = expected();
    let cases = data["plurals"].as_array().unwrap();
    let mut failures = Vec::new();
    for case in cases {
        let locale = case["locale"].as_str().unwrap();
        let n = case["n"].as_f64().unwrap();
        let ours = plural_category(locale, n);
        let theirs = case["category"].as_str().unwrap();
        if ours != theirs {
            failures.push(format!("{locale} {n}: ours {ours}, Intl {theirs}"));
        }
    }
    report("plurals", cases.len(), failures);
}
