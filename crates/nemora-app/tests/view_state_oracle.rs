//! `nemora_app::json` and `nemora_app::view_state` against the web view's own code (3.0.5) in Node
//! (`tools/oracle/view-state.ts`): numbers and strings parsed and written back, each slice and the
//! whole store filled from its defaults. The text must be the same to the byte, and where the view
//! throws, the port must refuse.

use nemora_app::json::{self, Json};
use nemora_app::view_state::{self, DEFAULTS_TEXT};

fn expected() -> serde_json::Value {
    let path = format!("{}/../../fixtures/synthetic/oracle/view-state-expected.json", env!("CARGO_MANIFEST_DIR"));
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

fn port(kind: &str, slice: Option<&str>, input: &str) -> Option<String> {
    let value = json::parse(input).ok()?;
    let out = match kind {
        "number" | "string" => value,
        "slice" => view_state::fill_slice(slice.unwrap(), &value).ok()?,
        "blob" => view_state::fill_missing(view_state::defaults().as_object().unwrap(), &value).ok()?,
        other => panic!("unknown kind {other}"),
    };
    Some(out.stringify())
}

#[test]
fn the_defaults_are_the_views() {
    let data = expected();
    assert_eq!(data["template"].as_str().unwrap(), DEFAULTS_TEXT);
}

#[test]
fn every_case_reads_and_writes_as_the_view_does() {
    let data = expected();
    let cases = data["cases"].as_array().unwrap();
    let mut failures = Vec::new();
    for case in cases {
        let kind = case["kind"].as_str().unwrap();
        let input = case["input"].as_str().unwrap();
        let want = case["output"].as_str();
        let got = port(kind, case["slice"].as_str(), input);
        if got.as_deref() != want {
            failures.push(format!("{kind} {:?}\n  input {input:?}\n  view  {want:?}\n  port  {got:?}", case["slice"]));
        }
    }
    assert!(
        failures.is_empty(),
        "{} of {} differ:\n{}",
        failures.len(),
        cases.len(),
        failures.iter().take(20).cloned().collect::<Vec<_>>().join("\n")
    );
    // Every kind was there, and the refusals too.
    for kind in ["number", "string", "slice", "blob"] {
        assert!(cases.iter().any(|c| c["kind"] == kind), "{kind}");
    }
    assert!(cases.iter().any(|c| c["output"].is_null()));
}

#[test]
fn a_slice_read_and_written_unchanged_is_the_same_text() {
    // The texts the view writes are `JSON.stringify` output: reading one and writing it back must not
    // change a byte, or every start would rewrite the profile.
    let data = expected();
    for case in data["cases"].as_array().unwrap() {
        if let Some(text) = case["output"].as_str() {
            let again = json::parse(text).map(|value: Json| value.stringify());
            assert_eq!(again.as_deref(), Ok(text));
        }
    }
}
