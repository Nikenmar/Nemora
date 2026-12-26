//! The player's thread over a profile of its own and an engine without a device: what plays, what
//! is recorded, and what the next start finds.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use nemora_app::json::{self, Json};
use nemora_app::outside::taskbar;
use nemora_app::playback::{LISTENING_KEY, Request, Skip, Told};
use nemora_app::player::ReverbSize;
use nemora_app::sound::Sound;
use nemora_app::store;
use nemora_audio::Player;
use nemora_core::library::{self, SongScope, SongSort};
use nemora_shell::agent::Door;
use nemora_shell::app::App;
use nemora_shell::music::{Errand, Music, OpenEngine, Shared, Step};
use nemora_shell::native::Native;
use nemora_shell::{Events, Host};
use serde_json::{Value, json};

const RATE: u32 = 48_000;

/// A square wave of `seconds`, its pitch set by `half_period`.
fn write_wav(path: &Path, seconds: f64, half_period: usize) {
    let samples = (f64::from(RATE) * seconds) as usize;
    let data = (samples * 2) as u32;
    let mut bytes = Vec::with_capacity(44 + samples * 2);
    bytes.extend_from_slice(b"RIFF");
    bytes.extend_from_slice(&(36 + data).to_le_bytes());
    bytes.extend_from_slice(b"WAVEfmt ");
    bytes.extend_from_slice(&16u32.to_le_bytes());
    bytes.extend_from_slice(&1u16.to_le_bytes());
    bytes.extend_from_slice(&1u16.to_le_bytes());
    bytes.extend_from_slice(&RATE.to_le_bytes());
    bytes.extend_from_slice(&(RATE * 2).to_le_bytes());
    bytes.extend_from_slice(&2u16.to_le_bytes());
    bytes.extend_from_slice(&16u16.to_le_bytes());
    bytes.extend_from_slice(b"data");
    bytes.extend_from_slice(&data.to_le_bytes());
    for i in 0..samples {
        let value: i16 = if (i / half_period).is_multiple_of(2) { 8000 } else { -8000 };
        bytes.extend_from_slice(&value.to_le_bytes());
    }
    std::fs::write(path, bytes).unwrap();
}

/// A profile in a folder of its own with three songs: `a` and `b` of two seconds, `c` of eight.
struct Place {
    dir: PathBuf,
    /// One player at a time, as in the application: the widget's server is one for the process, and
    /// every player tells it at its start whether it is wanted.
    _alone: MutexGuard<'static, ()>,
}

static ALONE: Mutex<()> = Mutex::new(());

impl Place {
    fn new(name: &str) -> Self {
        let alone = ALONE.lock().unwrap_or_else(PoisonError::into_inner);
        let dir = std::env::temp_dir().join(format!("nemora-music-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("music")).unwrap();
        for (name, seconds, half_period) in [("a", 2.0, 70), ("b", 2.0, 110), ("c", 8.0, 190)] {
            write_wav(&dir.join(format!("music/{name}.wav")), seconds, half_period);
        }
        Self { dir, _alone: alone }
    }

    fn open(&self) -> Native {
        Native::new(App::open(&self.dir.join("profile")).unwrap(), |_, _| {})
    }

    fn songs(&self, host: &Native) -> Vec<String> {
        let music = self.dir.join("music");
        host.app()
            .write(|db| {
                nemora_core::scan::scan_folders(db, &host.app().covers, std::slice::from_ref(&music))?;
                let page = library::songs(db, &SongScope::All, &SongSort::TitleAsc, 0, 10)?;
                Ok(page.rows.into_iter().map(|row| row.song_id).collect())
            })
            .unwrap()
    }
}

impl Drop for Place {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// What the window knows of the player.
#[derive(Default, Clone)]
struct Seen {
    song: String,
    is_playing: bool,
    position: f64,
    is_liked: bool,
    requests: Vec<Request>,
    errands: Vec<Errand>,
}

struct Stand {
    music: Option<Music<Native>>,
    seen: Arc<Mutex<Seen>>,
    started: Instant,
    is_over: Arc<AtomicBool>,
}

impl Stand {
    /// The player over the profile, its sound taken away at the pace of a device.
    fn start(host: &Native) -> Self {
        let is_over = Arc::new(AtomicBool::new(false));
        let over = Arc::clone(&is_over);
        let engine: OpenEngine = Box::new(move |report| {
            let (player, mut output) = Player::start_detached(RATE, 2, report)?;
            let over = Arc::clone(&over);
            std::thread::spawn(move || {
                let (begun, mut taken) = (Instant::now(), 0u64);
                let mut period = [0.0f32; 960];
                while !over.load(Ordering::Relaxed) {
                    while taken < (begun.elapsed().as_secs_f64() * f64::from(RATE)) as u64 {
                        output.fill(&mut period);
                        taken += 480;
                    }
                    std::thread::sleep(Duration::from_millis(3));
                }
            });
            Ok(player)
        });
        let (seen, started) = (Arc::new(Mutex::new(Seen::default())), Instant::now());
        let watched = Arc::clone(&seen);
        let watch = Box::new(move |step: &Step| {
            let Step { playback, requests, now, .. } = *step;
            let mut seen = watched.lock().unwrap();
            let model = playback.model();
            seen.song = model.song_id().to_owned();
            seen.is_playing = model.player().get("isCurrentSongPlaying").is_some_and(Json::is_truthy);
            seen.position = playback.player().position(now);
            seen.is_liked = model.song().get("isAFavorite").is_some_and(Json::is_truthy);
            seen.requests.extend_from_slice(requests);
            seen.errands.extend_from_slice(step.errands);
        });
        let music = Music::start(host.clone(), Shared::default(), engine, None, watch).unwrap();
        Self { music: Some(music), seen, started, is_over }
    }

    fn music(&self) -> &Music<Native> {
        self.music.as_ref().unwrap()
    }

    #[track_caller]
    fn wait(&self, what: &str, is_so: impl Fn(&Seen) -> bool) -> Seen {
        let until = Instant::now() + Duration::from_secs(15);
        loop {
            let seen = self.seen.lock().unwrap().clone();
            if is_so(&seen) {
                return seen;
            }
            assert!(
                Instant::now() < until,
                "waited for {what}, {:?} in: {} at {}, playing: {}, {:?}",
                self.started.elapsed(),
                seen.song,
                seen.position,
                seen.is_playing,
                seen.requests
            );
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    fn quit(mut self) {
        drop(self.music.take());
        self.is_over.store(true, Ordering::Relaxed);
    }
}

#[test]
fn what_played_is_recorded_and_comes_back_at_the_next_start() {
    let place = Place::new("plays");
    let host = place.open();
    let songs = place.songs(&host);
    let [a, b, c] = songs.clone().try_into().unwrap();

    let stand = Stand::start(&host);
    let queue = songs.clone();
    stand.music().act(move |playback, desk| playback.create_queue(queue, "songs", None, Some(false), true, desk));
    stand.wait("the first song", |seen| seen.song == a && seen.is_playing && seen.position > 0.2);
    // It ends by itself and the second follows; that one is skipped.
    stand.wait("the second song", |seen| seen.song == b && seen.is_playing && seen.position > 0.2);
    stand.music().act(|playback, desk| playback.skip_forward(Skip::User, desk));
    // Over a second in and far from the end: elsewhere a song begins anew at the next start.
    stand.wait("the third song", |seen| seen.song == c && seen.is_playing && seen.position > 1.1);
    let slowed = Sound { semitones: -2.0, keep_pitch: false, reverb: 0.0, size: ReverbSize::Hall };
    let song = c.clone();
    stand.music().act(move |playback, desk| {
        playback.like(None, false, desk);
        desk.switch_sound(playback, &song, Some(slowed));
        playback.set_volume(37.0, desk);
        playback.toggle(Some(false), desk);
    });
    let seen = stand.wait("the pause and the heart", |seen| !seen.is_playing && seen.is_liked);
    assert!(!seen.requests.iter().any(|r| matches!(r, Request::Unplayable(_) | Request::Tell(_))));
    let stopped = seen.position;
    stand.quit();

    let app = host.app();
    let plays: Vec<(String, i64)> = {
        let db = rusqlite::Connection::open(place.dir.join("profile/nemora.db")).unwrap();
        let mut query = db.prepare("SELECT song_id, heard_ms FROM play_events ORDER BY started_at").unwrap();
        let rows = query.query_map([], |row| Ok((row.get(0)?, row.get(1)?))).unwrap();
        rows.collect::<Result<_, _>>().unwrap()
    };
    assert_eq!(plays.iter().map(|play| play.0.as_str()).collect::<Vec<_>>(), [&a, &b, &c], "{plays:?}");
    assert!((1900..=2100).contains(&plays[0].1), "the first was heard to its end: {plays:?}");
    assert!((200..1900).contains(&plays[1].1), "the second was skipped: {plays:?}");

    let stored = store::read(&app.read()).unwrap();
    let playback = stored.state.playback();
    assert_eq!(playback.song_id.as_deref(), Some(c.as_str()));
    assert!((playback.stopped_position - stopped).abs() < 0.2, "{} and {stopped}", playback.stopped_position);
    assert_eq!(store::read_texts(&app.read()).unwrap().written_by.as_deref(), Some(store::NATIVE));
    let queue = nemora_core::queue::load(&app.read()).unwrap().unwrap();
    assert_eq!((queue.items.len(), queue.index), (3, 2));
    assert!(nemora_core::playlists::favorites(&app.read()).unwrap().contains(&c));
    let own = nemora_core::song_sound::all(&app.read()).unwrap();
    assert_eq!(own.into_iter().map(|(song, sound)| (song, sound.semitones)).collect::<Vec<_>>(), [(c.clone(), -2.0)]);

    // The next start: the song is back where it stopped, with its sound and the volume.
    let stand = Stand::start(&host);
    let seen = stand.wait("the last song", |seen| seen.song == c && (seen.position - stopped).abs() < 0.2);
    assert!(!seen.is_playing);
    let (told, heard) = std::sync::mpsc::channel();
    stand.music().act(move |playback, _| {
        told.send((playback.sound().heard().semitones, playback.model().volume())).unwrap();
    });
    assert_eq!(heard.recv().unwrap(), (-2.0, (37.0, false)));
    stand.quit();
}

/// The profile as a killed process leaves it: nothing is closed, only what was written is there.
#[test]
fn what_a_killed_process_had_played_is_recorded_at_the_next_start() {
    let place = Place::new("killed");
    let host = place.open();
    let songs = place.songs(&host);
    let c = songs[2].clone();
    let profile = place.dir.join("profile/nemora.db");
    let left = place.dir.join("left");
    std::fs::create_dir_all(&left).unwrap();

    let stand = Stand::start(&host);
    let song = c.clone();
    stand.music().act(move |playback, desk| playback.create_queue(vec![song], "songs", None, Some(false), true, desk));
    // Written when it began and every four seconds.
    stand.wait("the song to be over five seconds in", |seen| seen.is_playing && seen.position > 5.0);
    let db = rusqlite::Connection::open(&profile).unwrap();
    db.execute("VACUUM INTO ?1", [left.join("nemora.db").to_str().unwrap()]).unwrap();
    stand.quit();

    let plays = |db: &Path| -> Vec<(String, i64, String)> {
        let db = rusqlite::Connection::open(db).unwrap();
        let sql = "SELECT song_id, heard_ms, end_reason FROM play_events WHERE heard_ms > 0 ORDER BY started_at";
        let mut query = db.prepare(sql).unwrap();
        let rows = query.query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?))).unwrap();
        rows.collect::<Result<_, _>>().unwrap()
    };
    assert_eq!(plays(&left.join("nemora.db")), [], "the process was killed before it recorded anything");
    // Twice: what was recorded once is not left for the start after.
    for _ in 0..2 {
        let host = Native::new(App::open(&left).unwrap(), |_, _| {});
        Stand::start(&host).quit();
        let plays = plays(&left.join("nemora.db"));
        assert_eq!(plays.len(), 1, "{plays:?}");
        assert_eq!((plays[0].0.as_str(), plays[0].2.as_str()), (c.as_str(), "app_closed"));
        assert!((3_500..=5_500).contains(&plays[0].1), "{plays:?}");
    }
    // The process that closed by itself recorded its session once, and left nothing open.
    assert_eq!(plays(&profile).len(), 1);
    let texts = store::read_texts(&host.app().read()).unwrap();
    assert_eq!(texts.local[LISTENING_KEY], "null");
}

#[test]
fn songs_heard_to_their_ends_earn_a_duel() {
    let place = Place::new("duels");
    let host = place.open();
    let songs = place.songs(&host);
    let stand = Stand::start(&host);
    stand.music().act(|playback, desk| {
        playback.with_model(|model| model.save("duels", "frequency", Json::String("frequent".to_owned())), desk);
        playback.set_volume(0.0, desk);
    });
    let queue = songs.clone();
    stand.music().act(move |playback, desk| playback.create_queue(queue, "songs", None, Some(false), true, desk));
    stand.wait("the third song", |seen| seen.song == songs[2] && seen.is_playing);
    let tickets = || {
        let (told, heard) = std::sync::mpsc::channel();
        stand.music().act(move |playback, _| drop(told.send(nemora_app::duels::tickets(playback.model()))));
        heard.recv().unwrap()
    };
    let until = Instant::now() + Duration::from_secs(15);
    while tickets().is_empty() && Instant::now() < until {
        std::thread::sleep(Duration::from_millis(20));
    }
    let earned = tickets();
    assert_eq!(earned.len(), 1, "two songs heard out earn one duel");
    assert!(songs[..2].contains(&earned[0].song));
    let shown = {
        let (told, heard) = std::sync::mpsc::channel();
        stand.music().act(move |playback, _| {
            let duels = playback.model().local_storage().get("duels").cloned();
            told.send(duels.and_then(|duels| duels.get("pendingDuels").and_then(Json::as_f64))).unwrap();
        });
        heard.recv().unwrap()
    };
    assert_eq!(shown, Some(1.0));
    stand.quit();
}

#[test]
fn what_cannot_be_done_is_told() {
    let place = Place::new("told");
    let host = place.open();
    let songs = place.songs(&host);
    let stand = Stand::start(&host);
    // No tierlist feeds Smart Shuffle: it says so and stays off.
    let queue = songs.clone();
    stand.music().act(move |playback, desk| {
        playback.create_queue(queue, "songs", None, Some(false), false, desk);
        playback.toggle_smart_shuffle(Some(true), desk);
    });
    stand.wait("the notice", |seen| seen.requests.contains(&Request::Tell(Told::SmartShuffleNeedsTierlist)));

    // A file the engine refuses is tried again a few times, then given up.
    std::fs::write(place.dir.join("music/b.wav"), b"not a song").unwrap();
    let song = songs[1].clone();
    stand.music().act(move |playback, desk| playback.play_song(&song, false, None, desk));
    stand.wait("the refusal", |seen| {
        let refused = |r: &Request| matches!(r, Request::Unplayable(_) | Request::Tell(Told::CouldNotBePlayed { .. }));
        seen.requests.iter().any(refused)
    });
    stand.quit();
}

/// One call through the agents' pipe, as `nemora-mcp` makes it.
fn ask(pipe: &str, method: &str, params: Value) -> Value {
    use std::io::{BufRead, BufReader, Write};
    let until = Instant::now() + Duration::from_secs(5);
    let mut client = loop {
        match std::fs::OpenOptions::new().read(true).write(true).open(format!(r"\\.\pipe\{pipe}")) {
            Ok(client) => break client,
            Err(error) => assert!(Instant::now() < until, "the door is shut: {error}"),
        }
        std::thread::sleep(Duration::from_millis(10));
    };
    writeln!(client, "{}", json!({ "id": 7, "method": method, "params": params, "agent": "Tester" })).unwrap();
    let mut line = String::new();
    BufReader::new(client).read_line(&mut line).unwrap();
    let answer: Value = serde_json::from_str(&line).unwrap();
    assert_eq!(answer["id"], 7, "{answer}");
    answer
}

/// What the OBS widget's page reads.
fn widget_state(port: u16) -> Value {
    use std::io::{Read, Write};
    let mut socket = std::net::TcpStream::connect(("127.0.0.1", port)).unwrap();
    write!(socket, "GET /state HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n").unwrap();
    let mut answer = String::new();
    socket.read_to_string(&mut answer).unwrap();
    let body = &answer[answer.find('{').unwrap()..=answer.rfind('}').unwrap()];
    serde_json::from_str(body).unwrap()
}

#[test]
fn others_see_the_player_and_reach_it() {
    let place = Place::new("outlets");
    let host = place.open();
    let songs = place.songs(&host);
    host.app().write(|db| nemora_app::user_data::set_preference(db, "enableObsWidget", json!(true))).unwrap();
    // A port that is free now, and a pipe of this test alone: never the user's own Nemora.
    let port = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap().local_addr().unwrap().port();
    let pipe = format!("nemora-music-test-{}", std::process::id());
    // SAFETY: on Windows the environment is guarded by the system.
    unsafe {
        std::env::set_var("NEMORA_WIDGET_PORT", port.to_string());
        std::env::set_var("NEMORA_AGENT_PIPE", &pipe);
    }
    let stand = Stand::start(&host);
    let door = Door::open(host.clone(), stand.music().agents()).unwrap().expect("the door opens");

    // An agent plays the third song and is answered once it plays.
    let ids = songs.iter().map(|song| song.split(':').next().unwrap()).collect::<Vec<_>>();
    let answer = ask(&pipe, "view.play", json!({ "songIds": ids, "startIndex": 2 }));
    let now = &answer["result"];
    assert_eq!((&now["songId"], &now["playing"]), (&json!(ids[2]), &json!(true)), "{answer}");
    assert_eq!((&now["queueLength"], &now["queueIndex"]), (&json!(3), &json!(2)), "{answer}");
    assert_eq!(ask(&pipe, "view.pages", json!({}))["error"], "Nemora knows no method `view.pages`.");

    // The window is given what is its own to do.
    let seen = stand.wait("the third song", |seen| seen.is_playing && seen.song == songs[2]);
    let notices = seen.errands.iter().filter_map(|errand| match errand {
        Errand::Notice(notice) => Some(notice.text.as_str()),
        _ => None,
    });
    assert_eq!(notices.collect::<Vec<_>>(), ["Tester: playing 3 songs"]);
    let media = seen.errands.iter().rev().find_map(|errand| match errand {
        Errand::Media(media) => media.clone(),
        _ => None,
    });
    let media = media.expect("Windows is told");
    assert!(media.playing && media.title == "c" && (media.duration - 8.0).abs() < 0.1, "{media:?}");

    // The widget shows it, in the colours of the accent while the song has no cover.
    stand.wait("the widget", |_| widget_state(port)["playing"] == true);
    let state = widget_state(port);
    assert_eq!((&state["title"], &state["accent"]), (&json!("c"), &json!("99 151 241")), "{state}");
    let next = json::parse(r#"{"title":"d","artists":[{"name":"one"},{"name":"two"}]}"#).unwrap();
    stand.music().show_up_next(Some(next));
    stand.wait("the next song", |_| {
        widget_state(port)["upNext"] == json!({ "title": "d", "artist": "one", "extra": 1 })
    });
    stand.music().show_up_next(None);
    stand.wait("no next song", |_| widget_state(port)["upNext"].is_null());

    // An agent waits for the next song while the media keys are pressed.
    let waiting = {
        let pipe = pipe.clone();
        std::thread::spawn(move || ask(&pipe, "view.wait_change", json!({ "timeoutSeconds": 10 })))
    };
    std::thread::sleep(Duration::from_millis(200));
    let keys = stand.music().keys();
    assert!(keys.emit("nemora://taskbar/stop", ()).is_err());
    keys.emit("nemora://taskbar/previous", ()).unwrap();
    stand.wait("the song before", |seen| seen.song == songs[1] && seen.is_playing);
    let changed = waiting.join().unwrap();
    assert_eq!((&changed["result"]["changed"], &changed["result"]["songId"]), (&json!(true), &json!(ids[1])));
    keys.emit("nemora://taskbar/play-pause", ()).unwrap();
    stand.wait("the pause", |seen| !seen.is_playing);
    assert_eq!(ask(&pipe, "view.now", json!({}))["result"]["playing"], false);
    stand.wait("the widget's pause", |_| widget_state(port)["playing"] == false);

    // The taskbar's buttons come with the theme of Windows and follow the player.
    stand.music().system_dark(true);
    let seen = stand.wait("the buttons", |seen| {
        matches!(seen.errands.last(), Some(Errand::Taskbar(taskbar::Request::Buttons(buttons))) if buttons.is_dark_mode)
    });
    let titles = seen.errands.iter().filter_map(|errand| match errand {
        Errand::Taskbar(taskbar::Request::Title(title)) => Some(title.as_str()),
        _ => None,
    });
    assert_eq!(titles.collect::<Vec<_>>().last(), Some(&"Nemora"));

    // The door closes with a question still open.
    let left = {
        let pipe = pipe.clone();
        std::thread::spawn(move || {
            std::panic::catch_unwind(|| ask(&pipe, "view.wait_change", json!({ "timeoutSeconds": 60 })))
        })
    };
    std::thread::sleep(Duration::from_millis(200));
    let closing = Instant::now();
    drop(door);
    assert!(closing.elapsed() < Duration::from_secs(1));
    assert!(left.join().unwrap().is_err(), "nobody answers");
    stand.quit();
    nemora_shell::widget_server::set_enabled(false).unwrap();
}
