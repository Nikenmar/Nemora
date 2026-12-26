//! `nemora_app::playback` against the web view's playback (3.0.5) in Node
//! (`tools/oracle/playback.ts`): 120 random lives of the application from its start to its quit,
//! each step's engine commands, requests and state.

use std::collections::HashMap;

use nemora_app::equalizer;
use nemora_app::json::{self, Json, Object};
use nemora_app::model::Model;
use nemora_app::playback::{LISTENING_KEY, Outside, Playback, Purpose, Request, Skip, Told};
use nemora_app::player::{Engine, EngineEvent, ReverbSize};
use nemora_app::queue::{Place, ShuffleMode, Update};
use nemora_app::smart_shuffle::{Filter, Mode, Steer, Steered, Steering};
use nemora_app::sound::{Change, Sound};
use nemora_app::view_state::{Repeat, SLICES, slice_defaults};
use nemora_core::mega_order::MegaData;
use nemora_core::plays::Fact;
use nemora_core::shuffle::{self, Options};
use serde_json::{Value, json};

/// The wall clock when the oracle's own stands at 0.
const EPOCH: i64 = 1_700_000_000_000;

/// The engine and the clocks of the oracle.
#[derive(Default)]
struct Outer {
    now: f64,
    calls: Vec<Value>,
    draws: std::vec::IntoIter<f64>,
    refuses_play: bool,
    /// The tokens in the order the record meets them.
    tokens: Vec<u64>,
}

impl Engine for Outer {
    fn load(&mut self, token: u64, source: &str, play: bool, at: f64) -> Result<(), String> {
        self.calls.push(json!(["load", token, source, play, at]));
        Ok(())
    }

    fn queue_next(&mut self, token: u64, song_id: Option<&str>) -> Result<Option<String>, String> {
        self.calls.push(json!(["queue_next", token, song_id]));
        Ok(song_id.map(|song| format!("nemora://songs/{}.mp3?v=1", song.replace(':', "-"))))
    }

    fn play(&mut self) -> Result<(), String> {
        self.calls.push(json!(["play"]));
        if self.refuses_play { Err("no device".to_owned()) } else { Ok(()) }
    }

    fn pause(&mut self) -> Result<(), String> {
        self.calls.push(json!(["pause"]));
        Ok(())
    }

    fn seek(&mut self, seconds: f64) -> Result<(), String> {
        self.calls.push(json!(["seek", seconds]));
        Ok(())
    }

    fn stop(&mut self) -> Result<(), String> {
        self.calls.push(json!(["stop"]));
        Ok(())
    }

    fn set_speed(&mut self, speed: f64) -> Result<(), String> {
        self.calls.push(json!(["speed", speed]));
        Ok(())
    }

    fn set_varispeed(&mut self, factor: f64) -> Result<(), String> {
        self.calls.push(json!(["varispeed", factor]));
        Ok(())
    }

    fn set_reverb(&mut self, amount: f64, size: ReverbSize) -> Result<(), String> {
        self.calls.push(json!(["reverb", amount, size.name()]));
        Ok(())
    }

    fn set_volume(&mut self, percent: f64, muted: bool) -> Result<(), String> {
        self.calls.push(json!(["volume", percent, muted]));
        Ok(())
    }

    fn set_equalizer(&mut self, gains: [f64; 10]) -> Result<(), String> {
        self.calls.push(json!(["equalizer", gains]));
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
        self.draws.next().expect("the view drew as many numbers")
    }
}

impl Outer {
    /// What the engine was told, as the oracle records it: tokens by their order, a play that a load
    /// asks for already left out, and the next song queued before a pause.
    fn record(&mut self) -> Vec<Value> {
        let mut record: Vec<Value> = Vec::new();
        for mut call in std::mem::take(&mut self.calls) {
            let last = record.last();
            if call[0] == "play" && last.is_some_and(|last| last[0] == "play" || last[0] == "load" && last[3] == true) {
                continue;
            }
            if call[0] == "load" || call[0] == "queue_next" {
                let token = call[1].as_u64().unwrap();
                if token != 0 {
                    if !self.tokens.contains(&token) {
                        self.tokens.push(token);
                    }
                    call[1] = json!(self.tokens.iter().position(|t| *t == token).unwrap() + 1);
                }
            }
            let is_after_pause = call[0] == "queue_next" && record.last().is_some_and(|last| last[0] == "pause");
            record.insert(record.len() - usize::from(is_after_pause), call);
        }
        record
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
            other => panic!("{other}"),
        }
    }
}

/// Equal up to the last digits of a number: serde_json reads one to the last digit but one, and the
/// two languages' powers of two differ there.
fn same(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Number(a), Value::Number(b)) => (a.as_f64().unwrap() - b.as_f64().unwrap()).abs() < 1e-6,
        (Value::Array(a), Value::Array(b)) => a.len() == b.len() && a.iter().zip(b).all(|(a, b)| same(a, b)),
        (Value::Object(a), Value::Object(b)) => {
            a.len() == b.len() && a.iter().all(|(key, a)| b.get(key).is_some_and(|b| same(a, b)))
        }
        _ => a == b,
    }
}

fn assert_same(got: &Value, want: &Value, at: &str) {
    assert!(same(got, want), "{at}\n got {got}\nwant {want}");
}

fn to_json(value: &Value) -> Json {
    json::parse(&value.to_string()).unwrap()
}

fn to_value(value: &Json) -> Value {
    serde_json::from_str(&value.stringify()).unwrap()
}

fn sound(value: &Value) -> Sound {
    Sound {
        semitones: value["semitones"].as_f64().unwrap(),
        keep_pitch: value["keepPitch"].as_bool().unwrap(),
        reverb: value["reverb"].as_f64().unwrap(),
        size: ReverbSize::named(value["size"].as_str().unwrap()),
    }
}

fn songs(value: &Value) -> Vec<String> {
    serde_json::from_value(value.clone()).unwrap()
}

fn repeat(value: &Value) -> Option<Repeat> {
    Some(match value.as_str()? {
        "repeat" => Repeat::All,
        "repeat-1" => Repeat::One,
        _ => Repeat::Off,
    })
}

fn options(options: &Options) -> Value {
    json!({
        "nudge": options.nudge,
        "skipAware": options.skip_aware,
        "learn": options.learn,
        "adaptive": options.adaptive,
        "implicitDuels": options.implicit_duels,
        "freshnessByDays": options.freshness_by_days,
        "fairRotation": options.fair_rotation,
        "forgottenFavourites": options.forgotten_favourites,
        "artistFatigue": options.artist_fatigue,
        "night": options.night,
        "followMap": options.follow_map,
        "energyFlow": options.energy_flow,
    })
}

/// Without what is not set, as JSON leaves out `undefined`.
fn set_only(mut value: Value) -> Value {
    value.as_object_mut().unwrap().retain(|_, value| !value.is_null());
    value
}

fn core_steering(steering: &shuffle::Steering) -> Value {
    set_only(json!({
        "lessArtists": steering.less_artists,
        "moreLike": steering.more_like,
        "onlyUnheard": steering.only_unheard,
        "onlyRanked": steering.only_ranked,
        "boostNew": steering.boost_new,
        "mode": steering.mode,
        "lens": steering.lens,
        "lensSongs": steering.lens_songs,
    }))
}

/// The steering as the view keeps it, with what it leaves out until it is first set.
fn steering(steering: &Steering, view: &Value) -> Value {
    let first = |key: &str, value: Value| view.get(key).map(|_| value);
    set_only(json!({
        "lessArtists": steering.less_artists,
        "moreLike": steering.more_like,
        "onlyUnheard": steering.only_unheard,
        "onlyRanked": steering.only_ranked,
        "boostNew": steering.boost_new,
        "notNow": steering.not_now,
        "titles": steering.titles,
        "mode": steering.mode.map(Mode::name),
        "lens": steering.lens,
        "lensSongs": first("lensSongs", json!(steering.lens_songs)),
        "lensName": steering.lens_name,
        "follow": first("follow", json!(steering.follow)),
        "followName": steering.follow_name,
    }))
}

fn steer(act: &Value) -> Steer {
    let text = |key: &str| act[key].as_str().map(str::to_owned);
    let (song, title) = (|| text("songId").unwrap(), || text("title").unwrap());
    match act["kind"].as_str().unwrap() {
        "lessArtist" => Steer::LessArtist(text("artist").unwrap()),
        "moreLike" => Steer::MoreLike { song: song(), title: title() },
        "notNow" => Steer::NotNow { song: song(), title: title() },
        "filter" => {
            let filter = match act["filter"].as_str().unwrap() {
                "onlyUnheard" => Filter::OnlyUnheard,
                "onlyRanked" => Filter::OnlyRanked,
                _ => Filter::BoostNew,
            };
            Steer::Filter(filter, act["isOn"] == true)
        }
        "remove" => {
            let list = match act["what"].as_str().unwrap() {
                "lessArtists" => Steered::LessArtists,
                "moreLike" => Steered::MoreLike,
                _ => Steered::NotNow,
            };
            Steer::Remove(list, text("value").unwrap())
        }
        "mode" => Steer::Mode(act["mode"].as_str().and_then(Mode::named)),
        "lens" => Steer::Lens {
            tierlist: text("lens"),
            songs: if act["songs"].is_array() { songs(&act["songs"]) } else { Vec::new() },
            name: text("name"),
        },
        "follow" => Steer::Follow { on: act["on"] == true, name: text("name") },
        _ => Steer::Clear,
    }
}

struct Life {
    playback: Playback,
    out: Outer,
    asks: Vec<Value>,
    /// The questions, in the order they were asked: what is asked and its token.
    asked: Vec<(&'static str, u64)>,
    /// What the library says of Smart Shuffle now.
    smart: Value,
    /// What becomes of a like: `change`, `same` (it was so already) or `fail`.
    likes: String,
    /// The oracle's state, kept up as its parts change.
    state: Value,
}

impl Life {
    fn smart_data(&self) -> MegaData {
        serde_json::from_value(self.smart["data"].clone()).unwrap()
    }

    /// Notes what is asked, and answers what the oracle answers at once.
    fn serve(&mut self) {
        loop {
            let requests = self.playback.take_requests();
            if requests.is_empty() {
                return;
            }
            for request in requests {
                let ask = match request {
                    Request::FetchSong { token, song_id } => {
                        self.asked.push(("song", token));
                        json!(["song", song_id])
                    }
                    Request::FetchFile { token, path } => {
                        self.asked.push(("file", token));
                        json!(["file", path])
                    }
                    Request::Repair { token, song } => {
                        self.asked.push(("repair", token));
                        json!(["repair", song])
                    }
                    Request::SmartData { purpose, intensity, options: by, steering } => {
                        // The view looks at the tierlists first, in a call of its own.
                        if purpose == Purpose::TurnOn {
                            self.asks.push(json!(["tierlists"]));
                        }
                        let is_fed = purpose != Purpose::TurnOn || self.smart["hasInfluence"] == true;
                        let data = is_fed.then(|| self.smart_data());
                        self.playback.smart_data(purpose, data, &mut self.out);
                        if !is_fed {
                            continue;
                        }
                        json!(["smart", intensity, options(&by), steering.as_ref().map(core_steering)])
                    }
                    Request::Explain { question, intensity, options: by } => {
                        let ask = json!(["explain", question.songs, intensity, options(&by)]);
                        self.playback.explained(question, Vec::new());
                        ask
                    }
                    Request::Like(like) => {
                        let ask = json!(["like", like.song, like.is_liked]);
                        let changed = match self.likes.as_str() {
                            "fail" => Err("gone".to_owned()),
                            likes => Ok(likes == "change"),
                        };
                        self.playback.liked(like, changed, &mut self.out);
                        ask
                    }
                    Request::AnalyseEnergy => json!(["energy"]),
                    // For Windows' controls and Discord: they have an oracle of their own.
                    Request::Sought | Request::LengthChanged => continue,
                    Request::RecordSession(session, start) => {
                        let fact = |fact: &Fact| match *fact {
                            Fact::Play { at_ms, position_ms } => {
                                json!({ "kind": "play", "atMs": at_ms, "positionMs": position_ms })
                            }
                            Fact::Pause { at_ms, position_ms } => {
                                json!({ "kind": "pause", "atMs": at_ms, "positionMs": position_ms })
                            }
                            Fact::Seek { at_ms, from_ms, to_ms } => {
                                json!({ "kind": "seek", "atMs": at_ms, "fromMs": from_ms, "toMs": to_ms })
                            }
                            Fact::End { at_ms, position_ms, reason } => {
                                json!({ "kind": "end", "atMs": at_ms, "positionMs": position_ms, "reason": reason.as_str() })
                            }
                        };
                        json!(["session", {
                            "songId": session.song_id,
                            "startedAt": session.started_at,
                            "utcOffsetMin": session.utc_offset_min,
                            "durationMs": session.duration_ms,
                            "facts": session.facts.iter().map(fact).collect::<Vec<_>>(),
                            "startReason": start.as_str(),
                        }])
                    }
                    // The native build's own: 3.0.5 lost what a killed process had heard.
                    Request::Save { key: LISTENING_KEY, .. } => continue,
                    Request::Save { key, text } => {
                        json!(["save", key, serde_json::from_str::<Value>(&text).unwrap()])
                    }
                    Request::PlayingChanged(is_playing) => json!(["playing", is_playing]),
                    Request::SongChanged => json!(["song changed"]),
                    Request::Unplayable(error) => json!(["unplayable", error]),
                    Request::Tell(told) => {
                        let (id, text) = match told {
                            Told::NoSongToPlay => ("noSongToPlay", "notifications.selectASongToPlay".to_owned()),
                            Told::CouldNotBePlayed { title } if title.is_empty() => {
                                ("playbackFailed", "notifications.songCouldNotBePlayed".to_owned())
                            }
                            Told::CouldNotBePlayed { title } => ("playbackFailed", title),
                            Told::StoppedByDeletion => {
                                ("songPausedOnDelete", "notifications.playbackPausedDueToSongDeletion".to_owned())
                            }
                            Told::SmartShuffleOn => ("tierShuffleOn", "player.tierShuffleOn".to_owned()),
                            Told::SmartShuffleNeedsSongs => ("tierShuffleEmpty", "player.tierShuffleEmpty".to_owned()),
                            Told::SmartShuffleNeedsTierlist => {
                                ("tierShuffleNoInfluence", "player.tierShuffleNoInfluence".to_owned())
                            }
                        };
                        json!(["tell", id, text])
                    }
                };
                // As the oracle records: the same position kept twice in a row is one, and a
                // session comes before what is done about a refused play.
                let last = self.asks.last();
                if ask[0] == "save" && last == Some(&ask) {
                    continue;
                }
                let is_after = ask[0] == "session" && last.is_some_and(|l| l[0] == "tell" || l[0] == "repair");
                self.asks.insert(self.asks.len() - usize::from(is_after), ask);
            }
        }
    }

    /// Lets time pass up to `until`.
    fn pass_to(&mut self, until: f64) {
        self.serve();
        while let Some(at) = self.playback.wakes_at().filter(|at| *at <= until) {
            self.out.now = self.out.now.max(at);
            self.playback.wake(&mut self.out);
            self.serve();
        }
        self.out.now = until;
    }

    fn check(&mut self, want: &Value, at: &str) {
        assert_same(&json!(self.out.record()), &want["calls"], &format!("the engine, {at}"));
        assert_same(&json!(std::mem::take(&mut self.asks)), &want["asks"], &format!("the requests, {at}"));
        assert!(self.out.draws.next().is_none(), "fewer numbers drawn than in the view, {at}");
        for (part, value) in want["state"].as_object().unwrap() {
            self.state[part] = value.clone();
        }
        let model = self.playback.model();
        let (player, media) = (model.player(), self.playback.player());
        let queue = model.queue();
        let repeat = match model.repeat() {
            Repeat::Off => "false",
            Repeat::All => "repeat",
            Repeat::One => "repeat-1",
        };
        let is_on = |key| player.get(key).is_some_and(Json::is_truthy);
        assert_eq!(model.shuffle_mode() == ShuffleMode::Smart, is_on("isTierShuffling"));
        let got = json!({
            "song": to_value(model.song()),
            "playback": to_value(model.local_storage().get("playback").unwrap()),
            "queue": { "at": queue.current, "songs": queue.songs, "before": queue.before_shuffle, "id": queue.id },
            "player": {
                "playing": is_on("isCurrentSongPlaying"),
                "repeat": repeat,
                "shuffle": is_on("isShuffling"),
                "smart": is_on("isTierShuffling"),
                "volume": { "value": model.volume().0, "isMuted": model.volume().1 },
                "position": player.get("songPosition").and_then(Json::as_f64),
            },
            "sound": [media.varispeed(), media.speed()],
            "steering": steering(self.playback.steering(), &self.state["steering"]),
            "media": {
                "source": media.source(),
                "position": media.position(self.out.now),
                "duration": media.duration(),
                "paused": media.paused(),
                "ended": media.ended(),
                "ready": media.ready(),
            },
        });
        for (part, want) in self.state.as_object().unwrap() {
            assert_same(&got[part], want, &format!("the state's {part}, {at}"));
        }
    }

    fn step(&mut self, op: &Value) {
        let (playback, out) = (&mut self.playback, &mut self.out);
        let text = |at: usize| op[at].as_str().unwrap();
        let place = |value: &Value| value.as_u64().map(|at| at as usize);
        let number = || op[1].as_f64().unwrap();
        match text(0) {
            "wait" => return self.pass_to(self.out.now + number()),
            "engine" => {
                let event = out.engine_event(&op[1]);
                playback.on_engine(event, out);
            }
            "answer" => {
                let (what, token) = self.asked[place(&op[1]).unwrap()];
                let answer = match op[2].get("ok") {
                    Some(answer) => Ok(answer),
                    None => Err(op[2]["error"].as_str().unwrap().to_owned()),
                };
                match what {
                    "song" => {
                        let song = answer.map(|song| song.is_object().then(|| to_json(song)));
                        playback.song_fetched(token, song, out);
                    }
                    "file" => playback.file_fetched(token, answer.map(to_json), out),
                    _ => playback.repaired(token, answer.map(|changed| changed == true), out),
                }
            }
            "play" => playback.play_song(text(1), op[2] == true, place(&op[3]), out),
            "toggle" => playback.toggle(op[1].as_bool(), out),
            "back" => playback.skip_back(out),
            "next" => playback.skip_forward(if text(1) == "USER_SKIP" { Skip::User } else { Skip::Player }, out),
            "seek" => playback.seek(number(), out),
            "goto" => playback.go_to(place(&op[1]).unwrap(), out),
            "create" => {
                let id = op[2].as_str().map(str::to_owned);
                playback.create_queue(songs(&op[1]), "playlist", id, op[3].as_bool(), op[4] == true, out);
            }
            "update" => {
                let update = Update {
                    current: place(&op[1]).map_or(Place::Same, Place::At),
                    songs: op[2].is_array().then(|| songs(&op[2])),
                    shuffle: op[3] == true,
                    restore: op[5] == true,
                };
                playback.update_queue(update, op[4] == true, out);
            }
            "smart" => {
                self.smart = op[2].clone();
                playback.toggle_smart_shuffle(op[1].as_bool(), out);
            }
            "steer" => playback.steer(steer(&op[1]), out),
            "smart setting" => {
                playback.with_model(|model| model.save("preferences", text(1), to_json(&op[2])), out);
                playback.smart_settings_changed(out);
            }
            "like" => {
                self.likes = text(3).to_owned();
                playback.like(op[1].as_bool(), op[2] == true, out);
            }
            "duel" => playback.duels_changed(out),
            "explain" => {
                for song in songs(&op[1]) {
                    playback.explain(&song, out);
                }
                return self.pass_to(self.out.now + 30.0);
            }
            "repeat" => playback.toggle_repeat(repeat(&op[1]), out),
            "volume" => playback.set_volume(number(), out),
            "mute" => playback.mute(op[1].as_bool(), out),
            "equalizer" => playback.set_equalizer(&serde_json::from_value(op[1].clone()).unwrap(), out),
            "sound" => {
                let Sound { semitones, keep_pitch, reverb, size } = sound(&op[1]);
                let change = Change {
                    semitones: Some(semitones),
                    keep_pitch: Some(keep_pitch),
                    reverb: Some(reverb),
                    size: Some(size),
                };
                playback.set_sound(change, out);
            }
            "switch" => playback.switch_sound(text(1), op[2].is_object().then(|| sound(&op[2])), out),
            "rate" => playback.set_playback_rate(number(), out),
            "file" => playback.play_file(to_json(&op[1]), op[2] == true, out),
            "open" => playback.open_file(text(1), out),
            "delete" => playback.song_deleted(out),
            "refuse play" => out.refuses_play = op[1] == true,
            "edit" => playback.update_song(to_json(&op[1]), out),
            "quit" => playback.quit(out),
            other => panic!("{other}"),
        }
        self.pass_to(self.out.now);
    }
}

fn draws(step: &Value) -> std::vec::IntoIter<f64> {
    serde_json::from_value::<Vec<f64>>(step["draws"].clone()).unwrap().into_iter()
}

#[test]
fn the_application_plays_as_the_view() {
    let path = format!("{}/../../fixtures/synthetic/oracle/playback-expected.json", env!("CARGO_MANIFEST_DIR"));
    let lives: Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    let mut steps: HashMap<String, usize> = HashMap::new();
    for (l, case) in lives.as_array().unwrap().iter().enumerate() {
        let start = &case["start"];
        let storage: Object = SLICES
            .iter()
            .map(|name| {
                let saved = start["saved"].get(*name).map(to_json);
                ((*name).to_owned(), saved.unwrap_or_else(|| slice_defaults(name).unwrap().clone()))
            })
            .collect();
        let model = Model::new(Json::Object(storage));
        let mut life = Life {
            playback: Playback::new(model, start["sound"].as_str()),
            out: Outer { now: start["now"].as_f64().unwrap(), draws: draws(&start["after"]), ..Outer::default() },
            asks: Vec::new(),
            asked: Vec::new(),
            smart: start["smart"].clone(),
            likes: String::new(),
            state: json!({}),
        };
        life.playback.start(&mut life.out);
        let file = Some(&start["openedWith"]).filter(|file| file.is_object()).map(to_json);
        life.playback.bring_back(file, start["remembered"].as_str(), &mut life.out);
        life.pass_to(life.out.now);
        life.check(&start["after"], &format!("life {l}, the start"));
        for (i, step) in case["steps"].as_array().unwrap().iter().enumerate() {
            let op = &step["op"];
            *steps.entry(op[0].as_str().unwrap().to_owned()).or_default() += 1;
            life.out.draws = draws(step);
            life.step(op);
            life.check(step, &format!("life {l} step {i}: {op}"));
        }
    }
    assert!(steps.len() >= 29, "every kind of step is there: {steps:?}");
}

#[test]
fn the_equalizer_is_saved_in_the_engines_order() {
    let gains = [1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0, 8.0, 9.0, 10.0];
    let mut playback = Playback::new(Model::new(Json::Object(Object::new())), None);
    let mut out = Outer::default();
    playback.set_equalizer(&gains, &mut out);
    assert_eq!(out.calls.last(), Some(&json!(["equalizer", gains])));
    let saved = playback.model().local_storage().get("equalizerPreset").unwrap();
    assert_eq!(equalizer::gains_of(saved), gains);
}

/// The oracle's library answers at once, so this is a case of its own: in 3.0.5 the queue was ordered
/// again although the user had switched the mode off.
#[test]
fn weights_that_come_once_smart_shuffle_is_off_leave_the_queue_alone() {
    let storage = SLICES.iter().map(|name| ((*name).to_owned(), slice_defaults(name).unwrap().clone())).collect();
    let mut playback = Playback::new(Model::new(Json::Object(storage)), None);
    let draws: Vec<f64> = (0..64).map(|i| f64::from(i * 37 % 64) / 64.0).collect();
    let mut out = Outer { draws: draws.into_iter(), ..Outer::default() };
    let songs: Vec<String> = ["a", "b", "c", "d", "e"].map(str::to_owned).to_vec();
    playback.create_queue(songs.clone(), "songs", None, Some(false), false, &mut out);
    playback.toggle_smart_shuffle(Some(true), &mut out);
    playback.smart_data(Purpose::TurnOn, Some(MegaData::default()), &mut out);
    playback.take_requests();

    playback.steer(Steer::Filter(Filter::BoostNew, true), &mut out);
    let asked = playback.take_requests();
    assert!(matches!(asked[..], [Request::SmartData { purpose: Purpose::Reorder, .. }]), "{asked:?}");
    playback.toggle_smart_shuffle(Some(false), &mut out);
    assert_eq!(playback.model().queue().songs, songs);
    playback.smart_data(Purpose::Reorder, Some(MegaData::default()), &mut out);
    assert_eq!(playback.model().queue().songs, songs);
}
