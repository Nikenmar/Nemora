//! `playback_tour <profile> <song id>,<song id>,...`
//!
//! The walk of `tools/refactor/playback-tour.js`, with what the stand does before and after it
//! (`tools/redesign/shots.mjs`), by the player of a window without a web view: what the two write
//! into the profile can then be compared. It plays on the default device with the sound off and
//! says at the end how the sound went out. The profile is written to: pass a copy.

use std::path::PathBuf;
use std::sync::mpsc::channel;
use std::time::Duration;

use nemora_app::json::Json;
use nemora_app::playback::{Playback, Skip};
use nemora_shell::app::App;
use nemora_shell::music::{Desk, Music, Shared, Step, device};
use nemora_shell::native::Native;

type Act = Box<dyn FnOnce(&mut Playback, &mut Desk<Native>) + Send>;

fn main() {
    let mut args = std::env::args().skip(1);
    let (Some(profile), Some(queue)) = (args.next().map(PathBuf::from), args.next()) else {
        eprintln!("playback_tour <copy of a profile> <song id>,<song id>,...");
        std::process::exit(2);
    };
    let queue: Vec<String> = queue.split(',').map(str::to_owned).collect();
    let chosen = queue.get(5).cloned().expect("at least six songs");

    let host = Native::new(App::open(&profile).expect("the profile opens"), |_, _| {});
    let mut last = String::new();
    let watch = Box::new(move |step: &Step| {
        let Step { playback, requests, now, .. } = *step;
        let model = playback.model();
        let is_playing = model.player().get("isCurrentSongPlaying").is_some_and(Json::is_truthy);
        let state = format!("{} {}", model.song_id(), if is_playing { "plays" } else { "stands" });
        if state != last || !requests.is_empty() {
            println!("{now:>8.0} ms  {state} at {:.2}  {requests:?}", playback.player().position(now));
            last = state;
        }
    });
    let music = Music::start(host, Shared::default(), device(), None, watch).expect("the player starts");

    let start = |queue: Vec<String>| -> Act {
        Box::new(move |playback, desk| playback.create_queue(queue, "songs", None, Some(false), true, desk))
    };
    let steps: Vec<(Act, u64)> = vec![
        (Box::new(|playback, desk| playback.mute(Some(true), desk)), 100),
        (start(queue.clone()), 2500),
        (Box::new(|playback, desk| playback.toggle(Some(false), desk)), 300),
        (
            Box::new(|playback, desk| {
                let length = playback.model().song().get("duration").and_then(Json::as_f64).unwrap_or(200.0);
                playback.seek((length * 0.4).round(), desk);
            }),
            100,
        ),
        (start(queue), 3000),
        (Box::new(|playback, desk| playback.skip_forward(Skip::User, desk)), 2500),
        (Box::new(|playback, desk| playback.skip_forward(Skip::User, desk)), 2500),
        (Box::new(|playback, desk| playback.skip_back(desk)), 2500),
        (Box::new(|playback, desk| playback.toggle(Some(false), desk)), 1000),
        (Box::new(move |playback, desk| playback.play_song(&chosen, false, None, desk)), 3000),
        (Box::new(|playback, desk| playback.toggle(Some(false), desk)), 1500),
        (Box::new(|playback, desk| playback.mute(Some(false), desk)), 2000),
    ];
    let heard = || {
        let (answer, telemetry) = channel();
        music.act(move |_, desk| drop(answer.send(desk.telemetry())));
        telemetry.recv().expect("the player answers")
    };
    let mut missing = 0;
    for (step, (act, wait)) in steps.into_iter().enumerate() {
        music.act(act);
        std::thread::sleep(Duration::from_millis(wait));
        let now = heard().map_or(0, |heard| heard.missing_frames_underrun);
        if now != missing {
            println!("step {step}: {} frames were missing", now - missing);
            missing = now;
        }
    }
    let heard = heard().expect("the engine was started");
    println!(
        "callbacks {}, frames {}, underruns {} partial and {} empty ({} frames), lock timeouts {}",
        heard.callbacks_total,
        heard.taken_frames,
        heard.partial_underrun_events,
        heard.empty_underrun_events,
        heard.missing_frames_underrun,
        heard.lock_timeout_events
    );
}
