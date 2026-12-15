//! `nemora_app::outside::agents` against `other/agentBridge.ts` (3.0.5) over the real playback
//! hooks in Node (`tools/oracle/agents.ts`).

use std::collections::{HashMap, VecDeque};

use nemora_app::{
    json::{self, Json, Object},
    model::Model,
    outside::agents::{Agents, NOTICE_DURATION_MS, Request as AgentRequest, now_playing},
    playback::{Outside, Playback, Purpose, Request as PlaybackRequest, Skip},
    player::{Engine, EngineEvent, ReverbSize},
    view_state::{SLICES, slice_defaults},
};
use nemora_core::mega_order::MegaData;
use serde_json::{Value, json};

const EPOCH: i64 = 1_700_000_000_000;

/// Fields of a `wait_change` answer (`changed: true`) where 3.0.5 reads the mid-`loadKnownSong`
/// state before `player.src` and `updateQueueOnSongPlay` run; Rust returns clean post-step state.
const WAIT_CHANGE_MID_LOAD_FIELDS: &[&str] =
    &["positionSeconds", "durationSeconds", "playing", "queueLength", "queueIndex"];

#[derive(Default)]
struct Outer {
    now: f64,
    draws: std::vec::IntoIter<f64>,
    tokens: Vec<u64>,
}

impl Engine for Outer {
    fn load(&mut self, token: u64, _source: &str, _play: bool, _at: f64) -> Result<(), String> {
        self.record_token(token);
        Ok(())
    }

    fn queue_next(&mut self, token: u64, song_id: Option<&str>) -> Result<Option<String>, String> {
        self.record_token(token);
        Ok(song_id.map(|song| format!("nemora://songs/{}.mp3?v=1", song.replace(':', "-"))))
    }

    fn play(&mut self) -> Result<(), String> {
        Ok(())
    }

    fn pause(&mut self) -> Result<(), String> {
        Ok(())
    }

    fn seek(&mut self, _seconds: f64) -> Result<(), String> {
        Ok(())
    }

    fn stop(&mut self) -> Result<(), String> {
        Ok(())
    }

    fn set_speed(&mut self, _speed: f64) -> Result<(), String> {
        Ok(())
    }

    fn set_varispeed(&mut self, _factor: f64) -> Result<(), String> {
        Ok(())
    }

    fn set_reverb(&mut self, _amount: f64, _size: ReverbSize) -> Result<(), String> {
        Ok(())
    }

    fn set_volume(&mut self, _percent: f64, _muted: bool) -> Result<(), String> {
        Ok(())
    }

    fn set_equalizer(&mut self, _gains: [f64; 10]) -> Result<(), String> {
        Ok(())
    }
}

impl Outside for Outer {
    fn now(&self) -> f64 {
        self.now
    }

    fn wall_clock(&self) -> i64 {
        EPOCH + self.now as i64
    }

    fn utc_offset(&self) -> i64 {
        120
    }

    fn random(&mut self) -> f64 {
        self.draws.next().expect("random draw")
    }
}

impl Outer {
    fn record_token(&mut self, token: u64) {
        if token != 0 && !self.tokens.contains(&token) {
            self.tokens.push(token);
        }
    }

    fn token(&self, number: &Value) -> Option<u64> {
        Some(self.tokens[number.as_u64()? as usize - 1])
    }

    fn engine_event(&self, event: &Value) -> EngineEvent {
        let token = self.token(&event["token"]).unwrap();
        let position = event["position"].as_f64().unwrap_or(0.0);
        match event["kind"].as_str().unwrap() {
            "loaded" => EngineEvent::Loaded { token, duration: event["duration"].as_f64().unwrap() },
            "playing" => EngineEvent::Playing { token, position },
            "paused" => EngineEvent::Paused { token, position },
            "position" => EngineEvent::Position { token, position },
            "seeked" => EngineEvent::Seeked { token, position },
            "ended" => EngineEvent::Ended { token, next: self.token(&event["next"]) },
            "error" => EngineEvent::Error { token, message: event["message"].as_str().unwrap().to_owned() },
            other => panic!("unexpected engine event {other}"),
        }
    }
}

fn to_json(value: &Value) -> Json {
    json::parse(&value.to_string()).unwrap()
}

fn model_from_saved(saved: &Value) -> Model {
    let mut storage = Object::new();
    for name in SLICES {
        let mut slice = slice_defaults(name).unwrap().clone();
        if let Some(given) = saved.get(name)
            && let (Json::Object(base), Json::Object(over)) = (&mut slice, to_json(given))
        {
            for (k, v) in over.iter() {
                base.insert(k.to_owned(), v.clone());
            }
        }
        storage.insert(name, slice);
    }
    Model::new(Json::Object(storage))
}

#[derive(Debug, Clone)]
enum Question {
    Song(u64),
    File(u64),
    Repair(u64),
}

struct SmartState {
    has_influence: bool,
    data: MegaData,
}

fn parse_smart(value: &Value) -> SmartState {
    let has_influence = value["hasInfluence"].as_bool().unwrap();
    let data: MegaData = serde_json::from_value(value["data"].clone()).unwrap();
    SmartState { has_influence, data }
}

fn handle_playback_requests(
    playback: &mut Playback,
    agents: &mut Agents,
    outer: &mut Outer,
    questions: &mut VecDeque<(usize, Question)>,
    next_q: &mut usize,
    smart: &SmartState,
) {
    let mut smart_answers = Vec::new();
    for request in playback.take_requests() {
        match request {
            PlaybackRequest::FetchSong { token, .. } => {
                questions.push_back((*next_q, Question::Song(token)));
                *next_q += 1;
            }
            PlaybackRequest::FetchFile { token, .. } => {
                questions.push_back((*next_q, Question::File(token)));
                *next_q += 1;
            }
            PlaybackRequest::Repair { token, .. } => {
                questions.push_back((*next_q, Question::Repair(token)));
                *next_q += 1;
            }
            PlaybackRequest::SmartData { purpose, .. } => {
                let answer = (purpose != Purpose::TurnOn || smart.has_influence).then(|| smart.data.clone());
                smart_answers.push((purpose, answer));
            }
            _ => {}
        }
    }
    agents.on_step(playback, outer.now);
    for (purpose, answer) in smart_answers {
        playback.smart_data(purpose, answer, outer);
        handle_playback_requests(playback, agents, outer, questions, next_q, smart);
    }
}

fn advance_to(
    until: f64,
    playback: &mut Playback,
    agents: &mut Agents,
    outer: &mut Outer,
    questions: &mut VecDeque<(usize, Question)>,
    next_q: &mut usize,
    smart: &SmartState,
) {
    loop {
        let next_at = playback.wakes_at().into_iter().chain(agents.wakes_at()).min_by(f64::total_cmp);
        let Some(at) = next_at.filter(|at| *at <= until) else { break };
        outer.now = outer.now.max(at);
        if playback.wakes_at().is_some_and(|t| t <= outer.now) {
            playback.wake(outer);
            handle_playback_requests(playback, agents, outer, questions, next_q, smart);
        }
        if agents.wakes_at().is_some_and(|t| t <= outer.now) {
            agents.wake(playback, outer.now);
        }
    }
    outer.now = until;
}

fn assert_answer_matches(
    actual: &Result<Value, String>,
    expected: &Value,
    playback: &Playback,
    now: f64,
    context: &str,
) {
    if let Some(exp_err) = expected.get("error").and_then(Value::as_str) {
        assert_eq!(actual.as_ref().err().map(String::as_str), Some(exp_err), "{context}: expected error {exp_err}");
        return;
    }
    let got = actual.as_ref().unwrap_or_else(|e| panic!("{context}: unexpected error {e}"));
    let want = &expected["ok"];
    let method = expected["method"].as_str().unwrap_or("");
    if method == "wait_change" && want.get("changed") == Some(&Value::Bool(true)) {
        // Documented deviation: compare every field strictly against 3.0.5 except the 5 mid-load
        // fields, which must equal Playback's clean post-step state.
        let got_obj = got.as_object().expect("wait_change object");
        let want_obj = want.as_object().expect("expected wait_change object");
        let mut got_keys: Vec<&str> = got_obj.keys().map(String::as_str).collect();
        let mut want_keys: Vec<&str> = want_obj.keys().map(String::as_str).collect();
        got_keys.sort_unstable();
        want_keys.sort_unstable();
        assert_eq!(got_keys, want_keys, "{context}: field names differ");

        let clean = now_playing(playback, now);
        for key in &want_keys {
            if WAIT_CHANGE_MID_LOAD_FIELDS.contains(key) {
                assert_eq!(got_obj[*key], clean[*key], "{context}: clean post-step field `{key}`");
            } else {
                assert_eq!(got_obj[*key], want_obj[*key], "{context}: field `{key}`");
            }
        }
    } else {
        assert_eq!(got, want, "{context}\n got: {got}\nwant: {want}");
    }
}

fn run_life(life: &Value, name: &str) {
    let start = &life["start"];
    let mut outer = Outer { now: start["now"].as_f64().unwrap(), ..Outer::default() };
    let start_draws: Vec<f64> = serde_json::from_value(start["after"]["draws"].clone()).unwrap();
    outer.draws = start_draws.into_iter();
    let mut smart = parse_smart(&start["smart"]);
    let mut playback = Playback::new(model_from_saved(&start["saved"]), None);
    let mut agents = Agents::default();
    let mut questions: VecDeque<(usize, Question)> = VecDeque::new();
    let mut next_q = 0usize;

    playback.start(&mut outer);
    playback.bring_back(None, None, &mut outer);
    handle_playback_requests(&mut playback, &mut agents, &mut outer, &mut questions, &mut next_q, &smart);
    advance_to(outer.now, &mut playback, &mut agents, &mut outer, &mut questions, &mut next_q, &smart);

    let mut req_methods: HashMap<u64, String> = HashMap::new();

    for (i, step) in life["steps"].as_array().unwrap().iter().enumerate() {
        let step_draws: Vec<f64> = serde_json::from_value(step["draws"].clone()).unwrap();
        outer.draws = step_draws.into_iter();
        let target_now = step["now"].as_f64().unwrap();
        let op = step["op"].as_array().unwrap();

        match op[0].as_str().unwrap() {
            "agent" => {
                let id = op[1].as_u64().unwrap();
                let method = op[2].as_str().unwrap();
                let params = &op[3];
                let agent = op[4].as_str().unwrap();
                req_methods.insert(id, method.to_owned());
                agents.ask(id, method, params, agent, &mut playback, &mut outer);
                handle_playback_requests(&mut playback, &mut agents, &mut outer, &mut questions, &mut next_q, &smart);
            }
            "engine" => {
                let event = outer.engine_event(&op[1]);
                playback.on_engine(event, &mut outer);
                handle_playback_requests(&mut playback, &mut agents, &mut outer, &mut questions, &mut next_q, &smart);
            }
            "answer" => {
                let at = op[1].as_u64().unwrap() as usize;
                let pos = questions.iter().position(|(q_at, _)| *q_at == at).expect("pending question");
                let (_, question) = questions.remove(pos).unwrap();
                let ok = &op[2]["ok"];
                match question {
                    Question::Song(token) => {
                        let song = (!ok.is_null()).then(|| to_json(ok));
                        playback.song_fetched(token, Ok(song), &mut outer);
                    }
                    Question::File(token) => {
                        playback.file_fetched(token, Ok(to_json(ok)), &mut outer);
                    }
                    Question::Repair(token) => {
                        playback.repaired(token, Ok(ok.as_bool().unwrap_or(false)), &mut outer);
                    }
                }
                handle_playback_requests(&mut playback, &mut agents, &mut outer, &mut questions, &mut next_q, &smart);
            }
            "user" => match op[1].as_str().unwrap() {
                "play" => {
                    playback.play_song(op[2].as_str().unwrap(), false, None, &mut outer);
                    handle_playback_requests(
                        &mut playback,
                        &mut agents,
                        &mut outer,
                        &mut questions,
                        &mut next_q,
                        &smart,
                    );
                }
                "toggle" => {
                    playback.toggle(None, &mut outer);
                    handle_playback_requests(
                        &mut playback,
                        &mut agents,
                        &mut outer,
                        &mut questions,
                        &mut next_q,
                        &smart,
                    );
                }
                "next" => {
                    playback.skip_forward(Skip::User, &mut outer);
                    handle_playback_requests(
                        &mut playback,
                        &mut agents,
                        &mut outer,
                        &mut questions,
                        &mut next_q,
                        &smart,
                    );
                }
                "back" => {
                    playback.skip_back(&mut outer);
                    handle_playback_requests(
                        &mut playback,
                        &mut agents,
                        &mut outer,
                        &mut questions,
                        &mut next_q,
                        &smart,
                    );
                }
                "delete" => {
                    playback.song_deleted(&mut outer);
                    handle_playback_requests(
                        &mut playback,
                        &mut agents,
                        &mut outer,
                        &mut questions,
                        &mut next_q,
                        &smart,
                    );
                }
                "edit" => {
                    playback.update_song(to_json(&op[2]), &mut outer);
                    handle_playback_requests(
                        &mut playback,
                        &mut agents,
                        &mut outer,
                        &mut questions,
                        &mut next_q,
                        &smart,
                    );
                }
                other => panic!("unknown user op {other}"),
            },
            "smartConfig" => {
                smart.has_influence = op[1].as_bool().unwrap();
            }
            "wait" => {}
            other => panic!("unknown op {other}"),
        }

        advance_to(target_now, &mut playback, &mut agents, &mut outer, &mut questions, &mut next_q, &smart);

        let mut actual_opens = Vec::new();
        let mut actual_notices = Vec::new();
        for req in agents.take_requests() {
            match req {
                AgentRequest::Open(page) => {
                    let mut obj = json!({ "page": page.title });
                    if let Some(data) = page.data {
                        obj["data"] = data;
                    }
                    actual_opens.push(obj);
                }
                AgentRequest::Notify(notice) => {
                    assert_eq!(notice.duration_ms, NOTICE_DURATION_MS, "{name} step {i} notice duration");
                    actual_notices.push(json!({ "text": notice.text, "icon": notice.icon }));
                }
            }
        }
        assert_eq!(Value::Array(actual_opens), step["opens"], "{name} step {i} ({op:?}) opens");
        assert_eq!(Value::Array(actual_notices), step["notices"], "{name} step {i} ({op:?}) notices");

        let actual_answers = agents.take_answers();
        let expected_answers = step["answers"].as_array().unwrap();
        assert_eq!(
            actual_answers.len(),
            expected_answers.len(),
            "{name} step {i} ({op:?}) answer count: got {actual_answers:?}, want {expected_answers:?}"
        );
        for (j, (actual, expected)) in actual_answers.iter().zip(expected_answers.iter()).enumerate() {
            let exp_id = expected["id"].as_u64().unwrap();
            assert_eq!(actual.id, exp_id, "{name} step {i} answer {j} id");
            let method = req_methods.get(&actual.id).map(String::as_str).unwrap_or("?");
            let ctx = format!("{name} step {i} answer {j} (id={exp_id}, method={method}, op={op:?})");
            assert_answer_matches(&actual.result, expected, &playback, outer.now, &ctx);
        }
    }
}

#[test]
fn agent_bridge_matches_oracle() {
    let fixture: Value =
        serde_json::from_str(include_str!("../../../fixtures/synthetic/oracle/agents-expected.json")).unwrap();
    run_life(&fixture["edgeCases"], "edgeCases");
    for (i, life) in fixture["lives"].as_array().unwrap().iter().enumerate() {
        run_life(life, &format!("life {i}"));
    }
}

#[test]
fn wait_change_answers_at_once_when_from_song_already_differs_and_cancel_drops_waiter() {
    let mut outer = Outer { now: 1000.0, ..Outer::default() };
    let mut playback = Playback::new(model_from_saved(&json!({})), None);
    let mut agents = Agents::default();
    playback.start(&mut outer);

    // Documented deviation: `fromSongId` already differs from current (`None`) -> resolves at once.
    agents.ask(1, "wait_change", &json!({ "fromSongId": "a" }), "claude-code", &mut playback, &mut outer);
    let answers = agents.take_answers();
    assert_eq!(answers.len(), 1);
    assert_eq!(answers[0].id, 1);
    let ok = answers[0].result.as_ref().unwrap();
    assert_eq!(ok["changed"], true);
    assert_eq!(ok["songId"], Value::Null);

    // Waiting with matching `fromSongId` (omitted -> None) can be cancelled before timeout.
    agents.ask(2, "wait_change", &json!({ "timeoutSeconds": 10 }), "claude-code", &mut playback, &mut outer);
    assert!(agents.take_answers().is_empty());
    assert_eq!(agents.wakes_at(), Some(11_000.0));
    agents.cancel(2);
    assert_eq!(agents.wakes_at(), None);
    agents.wake(&playback, 20_000.0);
    assert!(agents.take_answers().is_empty());
}
