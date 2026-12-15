//! `nemora_app::smart_shuffle`'s reasons against the web view's (3.0.5) in Node
//! (`tools/oracle/smart-shuffle.ts`).

use std::collections::HashSet;

use nemora_app::smart_shuffle::{ReasonKind, main_reason, reasons_of};
use nemora_core::shuffle::Explanation;
use serde_json::{Value, json};

fn values(kind: &ReasonKind) -> Value {
    match kind {
        ReasonKind::Tier { tier, tierlist } => json!({ "tier": tier, "tierlist": tierlist }),
        ReasonKind::Duels { percent } => json!({ "percent": percent }),
        ReasonKind::Listens { count } | ReasonKind::OwnPicks { count } => json!({ "count": count }),
        ReasonKind::NotHeard { weeks } => json!({ "weeks": weeks }),
        _ => Value::Null,
    }
}

#[test]
fn a_song_plays_for_the_reasons_the_view_gives() {
    let path = format!("{}/../../fixtures/synthetic/oracle/smart-shuffle-expected.json", env!("CARGO_MANIFEST_DIR"));
    let cases: Vec<Value> = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    let mut seen = HashSet::new();
    for (i, case) in cases.iter().enumerate() {
        let explanation: Explanation = serde_json::from_value(case["explanation"].clone()).unwrap();
        let now = case["now"].as_i64().unwrap();
        let got = reasons_of(&explanation, now);
        let want = case["reasons"].as_array().unwrap();
        let names: Vec<&str> = got.iter().map(|reason| reason.kind.name()).collect();
        assert_eq!(names, want.iter().map(|reason| reason["key"].as_str().unwrap()).collect::<Vec<_>>(), "case {i}");
        for (got, want) in got.iter().zip(want) {
            assert_eq!(values(&got.kind), want["values"], "case {i}");
            assert!((got.strength - want["strength"].as_f64().unwrap()).abs() < 1e-12, "case {i}: {got:?}, {want}");
            seen.insert(got.kind.name());
        }
        assert_eq!(main_reason(&explanation, now).kind.name(), names.first().copied().unwrap_or("plain"));
    }
    assert_eq!(seen.len(), 17, "every reason is there: {seen:?}");
}
