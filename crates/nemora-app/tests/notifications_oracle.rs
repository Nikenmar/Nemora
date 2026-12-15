//! `nemora_app::notices` against the web view's `parseNotificationFromMain.tsx` and `throttle.ts`
//! (3.0.5) in Node (`tools/oracle/notifications.ts`): every message code in three languages with
//! full, empty and no data, 500 random messages, all one sequence, and 60 random throttles.

use std::collections::HashMap;
use std::time::Duration;

use nemora_app::notices::{MESSAGE_INTERVAL, MessageReader, Throttle};
use nemora_i18n::{Catalog, Options};
use serde_json::{Value, json};

fn expected() -> Value {
    let path = format!("{}/../../fixtures/synthetic/oracle/notifications-expected.json", env!("CARGO_MANIFEST_DIR"));
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

#[test]
fn every_message_reads_as_in_the_view() {
    let data = expected();
    let catalogs: HashMap<&str, Catalog> = ["ru", "en", "ja"].map(|l| (l, Catalog::bundled(l))).into();
    // The view reads the button's label once, in the language it starts in; here it is a key.
    let label = |key: &str| catalogs["ru"].t(key, &Options::new());
    let mut reader = MessageReader::new();
    let messages = data["messages"].as_array().unwrap();
    assert!(messages.len() > 1000);
    for (i, case) in messages.iter().enumerate() {
        let catalog = &catalogs[case["language"].as_str().unwrap()];
        let notice = reader.read(catalog, case["code"].as_str().unwrap(), case["data"].as_object());
        let want = &case["notification"];
        let at = format!("message {i}: {case}");
        assert_eq!(notice.id, want["id"], "{at}");
        assert_eq!(notice.text, want["content"], "{at}");
        assert_eq!(json!(notice.icon), want["iconName"], "{at}");
        assert_eq!(notice.danger, want["iconClassName"].as_str().is_some_and(|c| c.contains("text-danger")), "{at}");
        assert_eq!(json!(notice.duration.map(|d| d.as_millis() as u64)), want["duration"], "{at}");
        assert_eq!(notice.progress.is_some(), want["type"] == "WITH_PROGRESS_BAR", "{at}");
        if let Some(progress) = notice.progress {
            assert_eq!(Some(progress.total), want["progressBarData"]["total"].as_f64(), "{at}");
            assert_eq!(Some(progress.value), want["progressBarData"]["value"].as_f64(), "{at}");
        }
        assert_eq!(json!(notice.button.iter().map(|b| label(b.label())).collect::<Vec<_>>()), want["buttons"], "{at}");
    }
}

#[test]
fn a_throttle_lets_through_what_the_views_does() {
    let data = expected();
    for (c, steps) in data["throttles"].as_array().unwrap().iter().enumerate() {
        let mut throttle = Throttle::new(MESSAGE_INTERVAL);
        let mut now = Duration::ZERO;
        for (i, step) in steps.as_array().unwrap().iter().enumerate() {
            let until = now + Duration::from_millis(step["wait"].as_u64().unwrap());
            let mut shown = Vec::new();
            while let Some(at) = throttle.wakes_at().filter(|at| *at <= until) {
                shown.extend(throttle.wake(at));
            }
            now = until;
            if let Some(call) = step["call"].as_str() {
                shown.extend(throttle.offer(now, call.to_owned()));
            }
            assert_eq!(json!(shown), step["shown"], "throttle {c} step {i}");
        }
    }
}
