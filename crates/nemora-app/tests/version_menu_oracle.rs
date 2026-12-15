//! `nemora_app::version_menu` against the web view's menu (3.0.5) in Node
//! (`tools/oracle/version-menu.ts`).

use std::collections::HashMap;

use nemora_app::player::ReverbSize;
use nemora_app::sound::{Change, Sound, SoundBoard};
use nemora_app::version_menu::{Act, Item, items, version_id};
use nemora_i18n::Catalog;
use serde_json::{Value, json};

fn sound(value: &Value) -> Sound {
    Sound {
        semitones: value["semitones"].as_f64().unwrap(),
        keep_pitch: value["keepPitch"].as_bool().unwrap(),
        reverb: value["reverb"].as_f64().unwrap(),
        size: ReverbSize::named(value["size"].as_str().unwrap()),
    }
}

/// A whole number is one in the view's JSON.
fn number(n: f64) -> Value {
    if n.fract() == 0.0 { json!(n as i64) } else { json!(n) }
}

fn fields(sound: &Sound) -> Value {
    json!({
        "semitones": number(sound.semitones),
        "keepPitch": sound.keep_pitch,
        "reverb": number(sound.reverb),
        "size": sound.size.name(),
    })
}

fn read(item: &Item, row: &str) -> Value {
    match item {
        Item::Line => json!("line"),
        Item::Menu { label, icon, items } => {
            json!({ "label": label, "icon": icon, "items": items.iter().map(|item| read(item, row)).collect::<Vec<_>>() })
        }
        Item::Entry { label, icon, is_disabled, act } => {
            let act = match act {
                Act::Make { name, sound } => {
                    let mut made = fields(sound);
                    made["name"] = json!(name);
                    json!(["make", row, made])
                }
                Act::Switch(sound) => json!(["switch", sound.as_ref().map(fields)]),
                Act::Rename(id) => json!(["rename", id]),
                Act::ChangeSound => json!(["change sound"]),
                Act::Save { name, format } => json!(["save", name, format.name()]),
                Act::Remove(id) => json!(["remove", id]),
            };
            json!({ "label": label, "icon": icon, "disabled": is_disabled, "act": act })
        }
    }
}

#[test]
fn the_menu_offers_what_the_view_offers() {
    let path = format!("{}/../../fixtures/synthetic/oracle/version-menu-expected.json", env!("CARGO_MANIFEST_DIR"));
    let cases: Vec<Value> = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    for case in &cases {
        let mut sounds = SoundBoard::default();
        let Sound { semitones, keep_pitch, reverb, size } = sound(&case["panel"]);
        sounds.set(Change {
            semitones: Some(semitones),
            keep_pitch: Some(keep_pitch),
            reverb: Some(reverb),
            size: Some(size),
        });
        if case["own"].is_object() {
            sounds.set_all_own(HashMap::from([("s1".to_owned(), sound(&case["own"]))]));
        }
        let own = case["version"].is_object().then(|| sound(&case["version"]));
        let version = own.as_ref().map(|own| (case["version"]["name"].as_str().unwrap(), own));
        let row = case["row"].as_str().unwrap();
        let texts = Catalog::bundled(case["language"].as_str().unwrap());
        let got = items(row, version, case["playing"].as_str().unwrap(), &sounds, &texts);
        let got: Vec<Value> = got.iter().map(|item| read(item, row)).collect();
        assert_eq!(json!(got), case["items"], "{row}");
    }
    assert!(cases.len() >= 100);
}

#[test]
fn only_a_version_has_a_version_id() {
    let ids = ["s:v12", "s", "s:2", "s:v", "s:v1x", "s:v1:2"].map(version_id);
    assert_eq!(ids, [Some(12), None, None, None, None, None]);
}
