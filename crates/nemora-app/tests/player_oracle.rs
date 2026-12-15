//! `nemora_app::player` against the web view's `player.ts` (3.0.5) in Node
//! (`tools/oracle/player.ts`): 200 random lives of a player, each step's engine commands, media
//! events and state.

use nemora_app::player::{Engine, EngineEvent, Host, Media, Player, ReverbSize};
use serde_json::{Value, json};

/// The application and the engine of the oracle.
struct Stand {
    now: f64,
    queue: Vec<String>,
    index: Option<usize>,
    repeat: String,
    current: String,
    autoplay: bool,
    at_end: String,
    calls: Vec<Value>,
    events: Vec<String>,
}

impl Stand {
    fn move_on(&mut self, player: &mut Player) {
        let Some(next) = self.index.map(|index| index + 1).filter(|next| *next < self.queue.len()) else { return };
        let song = self.queue[next].clone();
        let source = format!("nemora://songs/{song}.mp3?ts={}", self.now);
        self.index = Some(next);
        self.current = song;
        player.set_source(&source, self);
    }

    fn call(&mut self, call: Value) -> Result<(), String> {
        self.calls.push(call);
        Ok(())
    }
}

impl Host for Stand {
    type Engine = Self;

    fn engine(&mut self) -> &mut Self {
        self
    }

    fn now(&self) -> f64 {
        self.now
    }

    fn next_song(&self) -> Option<String> {
        if self.repeat == "repeat-1" {
            return Some(self.current.clone()).filter(|song| !song.is_empty());
        }
        let index = self.index?;
        let next = match self.queue.get(index + 1) {
            Some(next) => next,
            None if self.repeat == "repeat" => self.queue.first()?,
            None => return None,
        };
        Some(next.clone()).filter(|next| *next != self.current)
    }

    fn media(&mut self, player: &mut Player, event: Media) {
        self.events.push(format!("{event:?}"));
        match event {
            Media::Ready if self.autoplay => drop(player.play(self)),
            Media::Ended if self.at_end == "next" => self.move_on(player),
            Media::Ended if self.at_end == "rewind" => {
                player.seek(0.0, self);
                let _ = player.play(self);
            }
            _ => {}
        }
    }
}

impl Engine for Stand {
    fn load(&mut self, token: u64, source: &str, play: bool, at: f64) -> Result<(), String> {
        self.calls.push(json!(["load", token, source, play, at]));
        if source.contains("refused") { Err("Error: no engine".to_owned()) } else { Ok(()) }
    }

    fn queue_next(&mut self, token: u64, song_id: Option<&str>) -> Result<Option<String>, String> {
        self.calls.push(json!(["queue_next", token, song_id]));
        match song_id {
            Some("broken") => Err("no library".to_owned()),
            Some("missing") | None => Ok(None),
            Some(song) => Ok(Some(format!("nemora://songs/{song}.mp3?v=1"))),
        }
    }

    fn play(&mut self) -> Result<(), String> {
        self.call(json!(["play"]))
    }

    fn pause(&mut self) -> Result<(), String> {
        self.call(json!(["pause"]))
    }

    fn seek(&mut self, seconds: f64) -> Result<(), String> {
        self.call(json!(["seek", seconds]))
    }

    fn stop(&mut self) -> Result<(), String> {
        self.call(json!(["stop"]))
    }

    fn set_speed(&mut self, speed: f64) -> Result<(), String> {
        self.call(json!(["speed", speed]))
    }

    fn set_varispeed(&mut self, factor: f64) -> Result<(), String> {
        self.call(json!(["varispeed", factor]))
    }

    fn set_reverb(&mut self, amount: f64, size: ReverbSize) -> Result<(), String> {
        self.call(json!(["reverb", amount, format!("{size:?}").to_lowercase()]))
    }

    fn set_volume(&mut self, _percent: f64, _muted: bool) -> Result<(), String> {
        unreachable!("the player leaves the volume to its owner")
    }

    fn set_equalizer(&mut self, _gains: [f64; 10]) -> Result<(), String> {
        unreachable!("the player leaves the equalizer to its owner")
    }
}

fn engine_event(event: &Value) -> EngineEvent {
    let token = event["token"].as_u64().unwrap();
    let position = event["position"].as_f64().unwrap_or(0.0);
    match event["kind"].as_str().unwrap() {
        "loaded" => EngineEvent::Loaded { token, duration: event["duration"].as_f64().unwrap() },
        "playing" => EngineEvent::Playing { token, position },
        "paused" => EngineEvent::Paused { token, position },
        "position" => EngineEvent::Position { token, position },
        "seeked" => EngineEvent::Seeked { token, position },
        "ended" => EngineEvent::Ended { token, next: event["next"].as_u64() },
        "error" => EngineEvent::Error { token, message: event["message"].as_str().unwrap().to_owned() },
        other => panic!("{other}"),
    }
}

/// Numbers as one kind: JavaScript writes 1 where serde_json has 1.0.
fn floats(value: &Value) -> Value {
    match value {
        Value::Number(n) => json!(n.as_f64()),
        Value::Array(items) => items.iter().map(floats).collect(),
        Value::Object(map) => map.iter().map(|(k, v)| (k.clone(), floats(v))).collect(),
        other => other.clone(),
    }
}

#[test]
fn a_player_lives_as_the_views() {
    let path = format!("{}/../../fixtures/synthetic/oracle/player-expected.json", env!("CARGO_MANIFEST_DIR"));
    let lives: Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    for (l, life) in lives.as_array().unwrap().iter().enumerate() {
        let mut player = Player::new();
        let mut stand = Stand {
            now: life["start"].as_f64().unwrap(),
            queue: Vec::new(),
            index: None,
            repeat: "false".to_owned(),
            current: String::new(),
            autoplay: life["autoplay"].as_bool().unwrap(),
            at_end: life["atEnd"].as_str().unwrap().to_owned(),
            calls: Vec::new(),
            events: Vec::new(),
        };
        for (i, step) in life["steps"].as_array().unwrap().iter().enumerate() {
            stand.calls.clear();
            stand.events.clear();
            let op = &step["op"];
            let number = op[1].as_f64().unwrap_or(0.0);
            let mut until = stand.now;
            match op[0].as_str().unwrap() {
                "source" => player.set_source(op[1].as_str().unwrap(), &mut stand),
                "queue" => {
                    stand.queue = serde_json::from_value(op[1].clone()).unwrap();
                    stand.index = op[2].as_u64().map(|index| index as usize);
                    stand.repeat = op[3].as_str().unwrap().to_owned();
                    stand.current = op[4].as_str().unwrap().to_owned();
                    player.queue_next(&mut stand);
                }
                "next" => stand.move_on(&mut player),
                "play" => drop(player.play(&mut stand)),
                "pause" => drop(player.pause(&mut stand)),
                "seek" => player.seek(number, &mut stand),
                "speed" => {
                    player.set_speed(number, &mut stand);
                    player.queue_next(&mut stand);
                }
                "varispeed" => player.set_varispeed(number, &mut stand),
                "reverb" => {
                    let size = match op[2].as_str().unwrap() {
                        "room" => ReverbSize::Room,
                        "hall" => ReverbSize::Hall,
                        _ => ReverbSize::Vast,
                    };
                    player.set_reverb(number, size, &mut stand);
                }
                "wait" => until += number,
                "engine" => player.on_engine(engine_event(&op[1]), &mut stand),
                other => panic!("{other}"),
            }
            while let Some(at) = player.wakes_at().filter(|at| *at <= until) {
                stand.now = stand.now.max(at);
                player.wake(&mut stand);
            }
            stand.now = until;
            let at = format!("life {l} step {i}: {op}");
            assert_eq!(floats(&json!(stand.calls)), floats(&step["calls"]), "calls, {at}");
            assert_eq!(json!(stand.events), step["events"], "events, {at}");
            let state = json!({
                "source": player.source(),
                "duration": player.duration(),
                "paused": player.paused(),
                "ended": player.ended(),
                "seeking": player.seeking(),
                "ready": player.ready(),
                "error": player.error(),
                "speed": player.speed(),
                "varispeed": player.varispeed(),
            });
            let mut want = floats(&step["state"]);
            // serde_json reads a number to the last digit but one.
            let position = want.as_object_mut().unwrap().remove("position").unwrap().as_f64().unwrap();
            assert!((player.position(stand.now) - position).abs() < 1e-9, "position, {at}");
            assert_eq!(state, want, "state, {at}");
        }
    }
}
