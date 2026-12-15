//! `nemora_app::queue` against the web view's queue operations (3.0.5) in Node
//! (`tools/oracle/queue.ts`): 150 random lives of a queue, each step's queue, shuffle mode, song
//! to play and notice.

use std::collections::HashSet;

use nemora_app::json;
use nemora_app::queue::{Place, PlayQueue, ShuffleMode, Shuffler, Update};
use nemora_core::mega_order::MegaData;
use serde_json::{Value, json};

fn texts(value: &Value) -> Vec<String> {
    value.as_array().unwrap().iter().map(|v| v.as_str().unwrap().to_owned()).collect()
}

fn place(value: &Value) -> Option<usize> {
    value.as_u64().map(|at| at as usize)
}

fn queue_of(value: &Value) -> PlayQueue {
    PlayQueue::from_json(&json::parse(&value.to_string()).unwrap())
}

#[test]
fn a_queue_lives_as_the_views() {
    let path = format!("{}/../../fixtures/synthetic/oracle/queue-expected.json", env!("CARGO_MANIFEST_DIR"));
    let lives: Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    for (l, life) in lives.as_array().unwrap().iter().enumerate() {
        let mut queue = queue_of(&life["start"]["queue"]);
        let mut mode = ShuffleMode::Off;
        let mut smart: MegaData = serde_json::from_value(life["start"]["smart"].clone()).unwrap();
        let not_now: HashSet<String> = texts(&life["start"]["notNow"]).into_iter().collect();
        for (i, step) in life["steps"].as_array().unwrap().iter().enumerate() {
            let op = &step["op"];
            let at = format!("life {l} step {i}: {op}");
            let mut draws = step["draws"].as_array().unwrap().iter().map(|draw| draw.as_f64().unwrap());
            let mut random = || draws.next().expect("the view drew as many numbers");
            let mut played = Value::Null;
            let mut notice = Value::Null;
            match op[0].as_str().unwrap() {
                "create" => {
                    let shuffle = op[3].as_bool().unwrap_or(mode != ShuffleMode::Off);
                    let mut shuffler = Shuffler { mode, smart: &smart, random: &mut random };
                    let id = op[2].as_str().map(str::to_owned);
                    (queue, mode) = PlayQueue::create(texts(&op[1]), "playlist", id, shuffle, &mut shuffler);
                    if op[4] == true {
                        played = json!([queue.songs.first(), 0]);
                    }
                }
                "update" => {
                    let current = match &op[1] {
                        Value::Null => Place::Nowhere,
                        Value::Number(at) => Place::At(at.as_u64().unwrap() as usize),
                        _ => Place::Same,
                    };
                    let update = Update {
                        current,
                        songs: op[2].is_array().then(|| texts(&op[2])),
                        shuffle: op[3] == true,
                        restore: op[5] == true,
                    };
                    mode = queue.update(update, &mut Shuffler { mode, smart: &smart, random: &mut random });
                    if let (Place::At(asked), true) = (current, op[4] == true) {
                        let at = queue.current.unwrap_or(asked);
                        played = json!([queue.songs.get(at), at]);
                    }
                }
                "smart" => {
                    if !op[1].as_bool().unwrap_or(mode != ShuffleMode::Smart) {
                        if mode == ShuffleMode::Smart {
                            queue.smart_shuffle_off();
                            mode = ShuffleMode::Off;
                        }
                    } else if queue.songs.is_empty() {
                        notice = json!("tierShuffleEmpty");
                    } else if op[2] == false {
                        notice = json!("tierShuffleNoInfluence");
                    } else {
                        smart = serde_json::from_value(op[3].clone()).unwrap();
                        queue.smart_shuffle_on(&smart, &mut random);
                        mode = ShuffleMode::Smart;
                        notice = json!("tierShuffleOn");
                    }
                }
                "started" => queue.song_started(op[1].as_str().unwrap(), op[2] == true, place(&op[3])),
                "reorder" => {
                    queue.reorder_rest(&smart, &not_now, &mut random);
                }
                other => panic!("{other}"),
            }
            assert_eq!(draws.next(), None, "numbers left, {at}");
            assert_eq!(queue, queue_of(&step["queue"]), "{at}");
            assert_eq!(queue_of(&serde_json::from_str(&queue.to_json().stringify()).unwrap()), queue, "saved, {at}");
            assert_eq!(format!("{mode:?}"), step["mode"], "{at}");
            assert_eq!(played, step["played"], "{at}");
            assert_eq!(notice, step["notice"], "{at}");
        }
    }
}
