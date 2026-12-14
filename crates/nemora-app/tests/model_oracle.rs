//! `nemora_app::model` against the web view's reducer (3.0.5) in Node (`tools/oracle/app-reducer.ts`):
//! 400 random sequences of the actions that change the model, from stores with different saved
//! playback. After every action the model must write the same text as the reducer's (compared by
//! its FNV-1a 64 hash, the last model of each case as text), and refuse where the reducer throws;
//! the calls to the shell must be the same.
//!
//! The fixture is read with `nemora_app::json`, which keeps the keys in the order they were
//! written, as the reducer's spreads depend on it.

use nemora_app::json::{self, Json};
use nemora_app::model::{Action, ActionKind, Effect, Model};
use nemora_app::view_state::ViewState;

fn expected() -> Json {
    let path = format!("{}/../../fixtures/synthetic/oracle/app-reducer-expected.json", env!("CARGO_MANIFEST_DIR"));
    json::parse(&std::fs::read_to_string(path).unwrap()).unwrap()
}

fn fnv1a64(text: &str) -> String {
    let hash = text
        .bytes()
        .fold(0xcbf2_9ce4_8422_2325_u64, |hash, byte| (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3));
    format!("{hash:016x}")
}

fn list(value: Option<&Json>) -> &[Json] {
    value.and_then(Json::as_array).unwrap()
}

#[test]
fn the_model_starts_as_the_reducer_does() {
    let data = expected();
    let want = data.get("initial").and_then(Json::as_str).unwrap();
    assert_eq!(Model::from_view_state(&ViewState::default()).to_json().stringify(), want);
}

#[test]
fn every_sequence_changes_the_model_as_the_reducer_does() {
    let data = expected();
    let mut failures = Vec::new();
    let mut steps = 0;
    let mut refused = 0;
    for (c, case) in list(data.get("cases")).iter().enumerate() {
        let mut model = Model::new(case.get("localStorage").unwrap().clone());
        let mut effects = Vec::new();
        for (i, (action, want)) in list(case.get("actions")).iter().zip(list(case.get("states"))).enumerate() {
            steps += 1;
            let kind = ActionKind::from_name(action.get("type").and_then(Json::as_str).unwrap()).unwrap();
            let action = Action::new(kind, action.get("data").cloned());
            let got = match model.apply(&action) {
                Ok(more) => {
                    effects.extend(more);
                    Some(fnv1a64(&model.to_json().stringify()))
                }
                Err(_) => {
                    refused += 1;
                    None
                }
            };
            if got.as_deref() != want.as_str() {
                failures.push(format!("case {c} step {i} {action:?}\n  view {:?}\n  port {got:?}", want.as_str()));
                break;
            }
        }
        let last = case.get("last").and_then(Json::as_str).unwrap();
        if failures.is_empty() && model.to_json().stringify() != last {
            failures.push(format!("case {c} last\n  view {last}\n  port {}", model.to_json().stringify()));
        }
        let effects: Vec<String> = effects
            .iter()
            .map(|Effect::ChangePlayerType(kind)| format!("changePlayerType {}", kind.stringify()))
            .collect();
        let want: Vec<String> = list(case.get("effects")).iter().map(|e| e.as_str().unwrap().to_owned()).collect();
        if effects != want {
            failures.push(format!("case {c} effects\n  view {want:?}\n  port {effects:?}"));
        }
    }
    assert!(
        failures.is_empty(),
        "{} failing of {steps} steps:\n{}",
        failures.len(),
        failures.iter().take(10).cloned().collect::<Vec<_>>().join("\n")
    );
    assert!(refused > 0, "the sequences include actions the reducer throws on");
}
