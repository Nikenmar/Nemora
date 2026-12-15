use nemora_app::{
    json::{self, Json},
    outside::taskbar::{ButtonState, DEFAULT_TITLE, Request, Taskbar},
};
use serde_json::Value;

#[test]
fn taskbar_buttons_and_window_title_match_oracle() {
    let cases: Vec<Value> =
        serde_json::from_str(include_str!("../../../fixtures/synthetic/oracle/taskbar-expected.json")).unwrap();
    let mut taskbar = Taskbar::new(false);
    let mut song = Json::Object(Default::default());
    let mut current_title = DEFAULT_TITLE.to_owned();

    for (i, entry) in cases.iter().enumerate() {
        let step = &entry["step"];
        match step["op"].as_str().unwrap() {
            "start" => taskbar.start(),
            "theme" => taskbar.set_system_dark_mode(step["dark"].as_bool().unwrap()),
            "song" => song = json::parse(&step["song"].to_string()).unwrap(),
            "event" => match step["event"].as_str().unwrap() {
                "play" => taskbar.on_playing(true, &song),
                "pause" => taskbar.on_playing(false, &song),
                "seeked" | "durationchange" => {}
                other => panic!("unknown event {other}"),
            },
            other => panic!("unknown op {other}"),
        }

        let mut actual_buttons = Vec::new();
        let mut actual_titles = Vec::new();
        for req in taskbar.take_requests() {
            match req {
                Request::Buttons(state) => actual_buttons.push(state),
                Request::Title(title) => {
                    current_title = title.clone();
                    actual_titles.push(title);
                }
            }
        }

        let expected_buttons = entry["buttons"].as_array().unwrap();
        assert_eq!(actual_buttons.len(), expected_buttons.len(), "step {i} buttons count");
        for (j, (actual, expected)) in actual_buttons.iter().zip(expected_buttons.iter()).enumerate() {
            assert_eq!(expected["name"], "set_taskbar_buttons", "step {i} button {j}");
            let exp_state: ButtonState = serde_json::from_value(expected["payload"]["state"].clone()).unwrap();
            assert_eq!(actual, &exp_state, "step {i} button {j}");
            assert_eq!(serde_json::to_value(actual).unwrap(), expected["payload"]["state"], "step {i} button {j} JSON");
        }

        let expected_titles: Vec<String> =
            entry["titles"].as_array().unwrap().iter().map(|v| v.as_str().unwrap().to_owned()).collect();
        assert_eq!(actual_titles, expected_titles, "step {i} titles");
        assert_eq!(current_title, entry["currentTitle"].as_str().unwrap(), "step {i} currentTitle");
    }
}
