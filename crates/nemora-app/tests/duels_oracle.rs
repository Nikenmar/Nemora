//! `nemora_app::duels` against the web view's earned duels (3.0.5) in Node (`tools/oracle/duels.ts`).

use nemora_app::duels::{Found, Invites, Pick, Search, use_up};
use nemora_app::json::{self, Json, Object};
use nemora_app::model::Model;
use serde_json::{Value, json};

enum Asked {
    Pair(Search),
    Pick,
}

fn asked_to_pick(pick: &Pick) -> Value {
    let candidates: Vec<Value> =
        pick.candidates.iter().map(|c| json!({ "songId": c.song, "listenedAt": c.listened_at as i64 })).collect();
    json!(["pick", candidates, pick.taken])
}

#[test]
fn duels_are_earned_and_used_as_in_the_view() {
    let path = format!("{}/../../fixtures/synthetic/oracle/duels-expected.json", env!("CARGO_MANIFEST_DIR"));
    let lives: Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    for (l, life) in lives.as_array().unwrap().iter().enumerate() {
        let saved = json::parse(&life[0]["op"][1].to_string()).unwrap();
        let mut storage = Object::new();
        for slice in ["playback", "queue"] {
            storage.insert(slice, nemora_app::view_state::slice_defaults(slice).unwrap().clone());
        }
        storage.insert("duels", saved);
        let mut model = Model::new(Json::Object(storage));
        let mut invites = Invites::default();
        let mut asked: Vec<Option<Asked>> = Vec::new();
        for (i, step) in life.as_array().unwrap().iter().enumerate() {
            let op = &step["op"];
            let at = format!("life {l} step {i}: {op}");
            let now = step["now"].as_i64().unwrap();
            let mut asks = Vec::new();
            let mut search = |found: Search, asked: &mut Vec<Option<Asked>>| {
                asks.push(json!(["pair", found.song()]));
                asked.push(Some(Asked::Pair(found)));
            };
            match op[0].as_str().unwrap() {
                "start" => invites.start(&mut model),
                "answer" => {
                    let answer = match &op[2] {
                        Value::Object(_) => Err("gone".to_owned()),
                        answer => Ok(answer.as_str().map(str::to_owned)),
                    };
                    match asked[op[1].as_u64().unwrap() as usize].take().unwrap() {
                        Asked::Pair(of) => {
                            if let Found::Next(next) = of.answered(answer, &mut model) {
                                search(next, &mut asked);
                            }
                        }
                        Asked::Pick => invites.picked(answer.ok().flatten().as_deref(), now, &mut model),
                    }
                }
                "heard" => {
                    if let Some(pick) = invites.full_listen(op[1].as_str().unwrap(), now, &mut model) {
                        asks.push(asked_to_pick(&pick));
                        asked.push(Some(Asked::Pick));
                    }
                }
                "search" => {
                    if let Some(begun) = Search::begin(&mut model) {
                        search(begun, &mut asked);
                    }
                }
                "played" => use_up(&mut model, op[1].as_str().unwrap()),
                "frequency" => {
                    model.save("duels", "frequency", json::parse(&op[1].to_string()).unwrap());
                }
                other => panic!("{other}"),
            }
            assert_eq!(json!(asks), step["asks"], "{at}");
            let duels = model.local_storage().get("duels").unwrap().stringify();
            assert_eq!(serde_json::from_str::<Value>(&duels).unwrap(), step["duels"], "{at}");
        }
    }
}
