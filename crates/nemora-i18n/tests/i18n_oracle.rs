//! `nemora_i18n` against i18next 24.2.3 and react-i18next 15.4.1 in Edge, the engine of WebView2
//! (`tools/oracle/i18n.ts`): every key of every language with the values its placeholders take,
//! `exists` on every key, and every `<Trans>` call of the view rendered to markup. The text must be
//! the same to the character.

use nemora_i18n::intl::{DateSet, LocalDateTime};
use nemora_i18n::{Catalog, Component, Options, Own, Piece, Value};
use serde_json::Value as Json;

fn expected() -> Json {
    let path = format!("{}/../../fixtures/synthetic/oracle/i18n-expected.json", env!("CARGO_MANIFEST_DIR"));
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

fn catalogs(data: &Json) -> Vec<Catalog> {
    data["languages"].as_array().unwrap().iter().map(|l| Catalog::bundled(l.as_str().unwrap())).collect()
}

fn report(what: &str, total: usize, failures: Vec<String>) {
    assert!(
        failures.is_empty(),
        "{what}: {} of {total} differ:\n{}",
        failures.len(),
        failures.iter().take(40).cloned().collect::<Vec<_>>().join("\n")
    );
}

/// The options of a case, as the oracle encodes them.
fn options(values: &Json, format_params: Option<&Json>) -> Options {
    let mut options = Options::new();
    for pair in values.as_array().unwrap() {
        let name = pair[0].as_str().unwrap();
        let v = &pair[1];
        let value = if let Some(text) = v.get("text") {
            Value::Text(text.as_str().unwrap().to_owned())
        } else if let Some(n) = v.get("number") {
            Value::Number(n.as_f64().unwrap())
        } else if let Some(c) = v.get("date") {
            let c: Vec<i64> = c.as_array().unwrap().iter().map(|x| x.as_i64().unwrap()).collect();
            Value::Date(LocalDateTime::new(c[0] as i32, c[1] as u8, c[2] as u8, c[3] as u8, c[4] as u8, c[5] as u8))
        } else if let Some(list) = v.get("list") {
            Value::List(list.as_array().unwrap().iter().map(|x| x.as_str().unwrap().to_owned()).collect())
        } else {
            Value::Unset
        };
        options.set(name, value);
    }
    if let Some(Json::Object(params)) = format_params {
        for (name, set) in params {
            options = options.date_format(name, DateSet::from_name(set.as_str().unwrap()).unwrap());
        }
    }
    options
}

#[test]
fn t_matches_i18next() {
    let data = expected();
    let catalogs = catalogs(&data);
    let cases = data["cases"].as_array().unwrap();
    let mut failures = Vec::new();
    for case in cases {
        let key = case["key"].as_str().unwrap();
        let options = options(&case["values"], case.get("formatParams"));
        for (catalog, text) in catalogs.iter().zip(case["texts"].as_array().unwrap()) {
            let got = catalog.t(key, &options);
            let want = text.as_str().unwrap();
            if got != want {
                failures.push(format!(
                    "{} {key} {}\n  want {want:?}\n  got  {got:?}",
                    catalog.language(),
                    case["values"]
                ));
            }
        }
    }
    report("t()", cases.len() * catalogs.len(), failures);
}

#[test]
fn exists_matches_i18next() {
    let data = expected();
    let catalogs = catalogs(&data);
    let mut failures = Vec::new();
    for case in data["exists"].as_array().unwrap() {
        let key = case["key"].as_str().unwrap();
        let got: String = catalogs.iter().map(|c| if c.exists(key) { '1' } else { '0' }).collect();
        if got != case["in"].as_str().unwrap() {
            failures.push(format!("{key}: want {} got {got}", case["in"]));
        }
    }
    report("exists()", data["exists"].as_array().unwrap().len(), failures);
}

/// React's escaping of text in markup.
fn escape(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;").replace('\'', "&#x27;")
}

const VOID: [&str; 14] =
    ["area", "base", "br", "col", "embed", "hr", "img", "input", "link", "meta", "param", "source", "track", "wbr"];

/// The pieces as `renderToStaticMarkup` writes the oracle's stand-ins: a component `<x-name>`, its own
/// children `OWN` or `<x-own></x-own>`.
fn markup(pieces: &[Piece], components: &[Component]) -> String {
    let mut out = String::new();
    for piece in pieces {
        match piece {
            Piece::Text(text) => out.push_str(&escape(text)),
            Piece::Component { name, children } => {
                let tag = format!("x-{}", name.to_lowercase());
                let inner = match children {
                    Some(children) => markup(children, components),
                    None => match components.iter().find(|c| c.name == name).map(|c| c.own) {
                        Some(Own::Text) => "OWN".to_owned(),
                        Some(Own::Elements) => "<x-own></x-own>".to_owned(),
                        _ => String::new(),
                    },
                };
                out.push_str(&format!("<{tag}>{inner}</{tag}>"));
            }
            Piece::Element { name, children } => {
                if VOID.contains(&name.as_str()) {
                    out.push_str(&format!("<{name}/>"));
                } else {
                    let inner = children.as_deref().map(|c| markup(c, components)).unwrap_or_default();
                    out.push_str(&format!("<{name}>{inner}</{name}>"));
                }
            }
        }
    }
    out
}

#[test]
fn trans_matches_react_i18next() {
    let data = expected();
    let catalogs = catalogs(&data);
    let calls = data["trans"].as_array().unwrap();
    let mut failures = Vec::new();
    for call in calls {
        let key = call["key"].as_str().unwrap();
        let components: Option<Vec<Component>> = call.get("components").and_then(Json::as_object).map(|map| {
            map.iter()
                .map(|(name, own)| Component {
                    name: name.as_str(),
                    own: match own.as_str().unwrap() {
                        "text" => Own::Text,
                        "elements" => Own::Elements,
                        _ => Own::Nothing,
                    },
                })
                .collect()
        });
        let values = options(&call["values"], None);
        for (catalog, want) in catalogs.iter().zip(call["markups"].as_array().unwrap()) {
            let pieces = catalog.trans(key, &values, components.as_deref());
            let got = markup(&pieces, components.as_deref().unwrap_or_default());
            let want = want.as_str().unwrap();
            if got != want {
                failures.push(format!("{} {key}\n  want {want:?}\n  got  {got:?}", catalog.language()));
            }
        }
    }
    report("<Trans>", calls.len() * catalogs.len(), failures);
}
