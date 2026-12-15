//! The player's thread over a profile of its own and an engine without a device: what plays, what
//! is recorded, and what the next start finds.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use nemora_app::json::Json;
use nemora_app::playback::{Playback, Request, Skip, Told};
use nemora_app::player::ReverbSize;
use nemora_app::sound::Sound;
use nemora_app::store;
use nemora_audio::Player;
use nemora_core::library::{self, SongScope, SongSort};
use nemora_shell::Host;
use nemora_shell::app::App;
use nemora_shell::music::{Music, OpenEngine, Shared};
use nemora_shell::native::Native;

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
}

impl Place {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("nemora-music-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("music")).unwrap();
        for (name, seconds, half_period) in [("a", 2.0, 70), ("b", 2.0, 110), ("c", 8.0, 190)] {
            write_wav(&dir.join(format!("music/{name}.wav")), seconds, half_period);
        }
        Self { dir }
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
        let watch = Box::new(move |playback: &Playback, requests: &[Request]| {
            let mut seen = watched.lock().unwrap();
            let model = playback.model();
            seen.song = model.song_id().to_owned();
            seen.is_playing = model.player().get("isCurrentSongPlaying").is_some_and(Json::is_truthy);
            seen.position = playback.player().position(started.elapsed().as_secs_f64() * 1000.0);
            seen.is_liked = model.song().get("isAFavorite").is_some_and(Json::is_truthy);
            seen.requests.extend_from_slice(requests);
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
