//! Playing music for a window without a web view: [`Playback`] on a thread of its own, with the
//! engine, the library and the profile behind it.
//!
//! The window sends acts ([`Music::act`]) and is told after every step what the player has come to
//! ([`Watch`]), with the requests that are the window's to do. The rest is done here. What only
//! reads the library runs beside the thread and comes back as an act; what writes it goes one after
//! another, so the last write stays. The view's state is written a moment after its last change and
//! as the application quits, as the web view writes it (`other/persistShadow.ts`).

use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use nemora_app::duels::{Candidate, Invites};
use nemora_app::json::{self, Json};
use nemora_app::model::{Action, ActionKind, Model};
use nemora_app::persister::{Outcome, Persister};
use nemora_app::playback::{
    LISTENING_KEY, Outside, Playback, Purpose, RESUME_KEY, Request, SOUND_KEY, Skip, left_open,
};
use nemora_app::player::{Engine, EngineEvent, ReverbSize};
use nemora_app::sound::{Correction, FileWrites};
use nemora_app::store::{self, NATIVE, Stamp};
use nemora_audio::telemetry::TelemetrySnapshot;
use nemora_audio::{Event, Player};
use nemora_core::color::CoverAccent;
use nemora_core::mega_order::MegaData;
use nemora_core::shuffle::{self, Explanation};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tokio::runtime::Handle;
use tokio::sync::oneshot;

use crate::agent::{Answer, ViewRequest};
use crate::app::App;
use crate::commands::{self, Res, fail, rows_for};
use crate::energy::EnergyJob;
use crate::tastemap::TasteMapCache;
use crate::view::{asset_url, local_path_from_asset_url, parse_view_id};
use crate::{Events, Host};

mod outlets;
mod sounds;
pub use sounds::version;

pub use outlets::Errand;
use outlets::Outlets;

/// The state is written this long after its last change, in milliseconds.
const WRITE_DELAY: f64 = 1500.0;
/// How long the quit waits for the songs' files.
const FILES_TIMEOUT: Duration = Duration::from_secs(2);

/// What the window is told after every step.
pub struct Step<'a> {
    /// The player as it is now.
    pub playback: &'a Playback,
    /// What the player asks of the window.
    pub requests: &'a [Request],
    /// What other programs need of the window.
    pub errands: &'a [Errand],
    /// The moment on the thread's clock, which the position is asked with
    /// ([`nemora_app::player::Player::position`]).
    pub now: f64,
}

pub type Watch = Box<dyn FnMut(&Step) + Send>;
/// Starts the audio engine, which reports to the function given.
pub type OpenEngine = Box<dyn FnMut(Box<dyn Fn(Event) + Send>) -> Result<Player, String> + Send>;
type Act<H> = Box<dyn FnOnce(&mut Playback, &mut Desk<H>) + Send>;
type Job<H> = Box<dyn FnOnce(&H, &Handle) + Send>;

enum Message<H: Host> {
    Act(Act<H>),
    Engine(EngineEvent),
    /// An agent asks; the answer goes out on the channel.
    Ask(ViewRequest, oneshot::Sender<Answer>),
    SystemDark(bool),
    /// The song the window says comes next, or that it does not any more.
    UpNext(Option<Json>),
    /// The colour of a cover the widget is drawn in.
    Cover(String, Option<CoverAccent>),
    Quit,
}

/// What the player shares with the rest of the application.
#[derive(Clone, Default)]
pub struct Shared {
    pub taste_map: Arc<TasteMapCache>,
    pub energy: Arc<EnergyJob>,
}

/// The default device, opened when something is first asked of the engine.
pub fn device() -> OpenEngine {
    Box::new(Player::start)
}

/// The player's thread. It quits, with everything kept, when this is dropped.
pub struct Music<H: Host> {
    inbox: Sender<Message<H>>,
    thread: Option<JoinHandle<()>>,
}

impl<H: Host> Music<H> {
    /// Goes on from the state in the profile: the last song comes back, paused where it was, or
    /// `file` plays, which the application was opened with.
    pub fn start(host: H, shared: Shared, engine: OpenEngine, file: Option<String>, watch: Watch) -> Res<Self> {
        let (stored, local, user_data, own_sounds) = {
            let db = host.app().read();
            let local = store::read_texts(&db).map_err(fail)?.local;
            let user_data = crate::user_data::get(&db).map_err(fail)?;
            (store::read(&db).map_err(fail)?, local, user_data, nemora_core::song_sound::all(&db).map_err(fail)?)
        };
        for (slice, error) in &stored.unreadable {
            log::warn!("the saved {slice} could not be read ({error}); it starts from the defaults");
        }
        let mut model = Model::from_view_state(&stored.state);
        if let Err(error) = model.apply(&Action::new(ActionKind::UserDataChange, json_of(&user_data))) {
            log::warn!("the user's data could not be taken: {error}");
        }
        let local = |key: &str| local.get(key).map(String::as_str);
        let mut playback = Playback::new(model, local(SOUND_KEY));
        playback
            .set_switched_sounds(own_sounds.into_iter().map(|(song, own)| (song, sounds::from_core(&own))).collect());
        let correction = Correction::from_saved(local(sounds::CORRECTION_KEY));
        let remembered = local(RESUME_KEY).map(str::to_owned);
        let left_open = local(LISTENING_KEY).and_then(left_open);

        let runtime = tokio::runtime::Builder::new_current_thread().build().map_err(fail)?;
        let (inbox, messages) = channel();
        let (writes, jobs) = channel::<Job<H>>();
        let clerk = {
            let (host, runtime) = (host.clone(), runtime.handle().clone());
            std::thread::Builder::new()
                .name("nemora-clerk".into())
                .spawn(move || jobs.into_iter().for_each(|job| job(&host, &runtime)))
                .map_err(fail)?
        };
        let desk = Desk {
            host,
            shared,
            inbox: inbox.clone(),
            runtime: runtime.handle().clone(),
            writes,
            persister: Arc::default(),
            files: FileWrites::new(),
            opens: engine,
            player: None,
            invites: Invites::default(),
            since: Instant::now(),
        };
        // Before anything is heard now, whose own text takes the place of this one.
        if let Some((session, start)) = left_open {
            desk.write(move |host, runtime| {
                if let Err(error) = runtime.block_on(commands::record_session(host.clone(), host.app(), session, start))
                {
                    log::error!("the session of a process that was killed was not recorded: {error}");
                }
            });
            desk.save(LISTENING_KEY, "null".to_owned());
        }
        let outlets = Outlets::new(&playback)?;
        let saved = playback.model().local_storage().clone();
        let thread = std::thread::Builder::new()
            .name("nemora-music".into())
            .spawn(move || {
                let mut room = Room { playback, desk, outlets, watch, saved, write_at: None };
                room.begin(&correction, file, remembered.as_deref());
                room.run(&messages);
                room.quit(&messages);
                // The clerk ends when it has written everything.
                drop(room);
                let _ = clerk.join();
                runtime.shutdown_background();
            })
            .map_err(fail)?;
        Ok(Self { inbox, thread: Some(thread) })
    }

    /// Does something to the player, in the order asked.
    pub fn act(&self, act: impl FnOnce(&mut Playback, &mut Desk<H>) + Send + 'static) {
        let _ = self.inbox.send(Message::Act(Box::new(act)));
    }

    /// The media keys and the taskbar's buttons, which press by their events in the web view.
    pub fn keys(&self) -> Keys<H> {
        Keys(self.inbox.clone())
    }

    /// Answers what AI agents ask of the player (`crate::agent::Door`).
    pub fn agents(&self) -> impl Fn(ViewRequest, oneshot::Sender<Answer>) + Send + Sync + 'static {
        let inbox = self.inbox.clone();
        // Without the player the sender is dropped, and the agent is told that the window closed.
        move |request, reply| drop(inbox.send(Message::Ask(request, reply)))
    }

    /// Whether Windows is dark, which the taskbar's buttons are drawn for. They appear with the
    /// first call.
    pub fn system_dark(&self, is_dark: bool) {
        let _ = self.inbox.send(Message::SystemDark(is_dark));
    }

    /// The window shows which song comes next, or hides it again; the OBS widget does the same.
    pub fn show_up_next(&self, song: Option<Json>) {
        let _ = self.inbox.send(Message::UpNext(song));
    }
}

/// Takes the events of `crate::smtc` and `crate::taskbar` to the player.
pub struct Keys<H: Host>(Sender<Message<H>>);

impl<H: Host> Keys<H> {
    /// As [`Music::act`], for work that goes on without the owner of the player.
    pub fn act(&self, act: impl FnOnce(&mut Playback, &mut Desk<H>) + Send + 'static) {
        let _ = self.0.send(Message::Act(Box::new(act)));
    }
}

impl<H: Host> Clone for Keys<H> {
    fn clone(&self) -> Self {
        Self(self.0.clone())
    }
}

impl<H: Host> Events for Keys<H> {
    fn emit<S: Serialize + Clone>(&self, name: &str, _: S) -> Result<(), String> {
        let act: Act<H> = match name {
            "nemora://taskbar/play-pause" => Box::new(|playback, desk| playback.toggle(None, desk)),
            "nemora://taskbar/previous" => Box::new(|playback, desk| playback.skip_back(desk)),
            "nemora://taskbar/next" => Box::new(|playback, desk| playback.skip_forward(Skip::Player, desk)),
            other => return Err(format!("no key is named {other}")),
        };
        self.0.send(Message::Act(act)).map_err(|_| "the player has quit".to_owned())
    }
}

impl<H: Host> Drop for Music<H> {
    fn drop(&mut self) {
        let _ = self.inbox.send(Message::Quit);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// The thread's own.
struct Room<H: Host> {
    playback: Playback,
    desk: Desk<H>,
    outlets: Outlets,
    watch: Watch,
    /// The state as it was at its last change.
    saved: Json,
    write_at: Option<f64>,
}

impl<H: Host> Room<H> {
    fn begin(&mut self, correction: &Correction, file: Option<String>, remembered: Option<&str>) {
        let Self { playback, desk, .. } = self;
        playback.start(desk);
        desk.invite(playback, Invites::start);
        if correction.heard().is_some()
            && let Err(error) = desk.correct(correction)
        {
            log::warn!("the headphone correction is not applied: {error}");
        }
        let opened = file.and_then(|path| {
            let song = crate::appdata::song_from_path(desk.host.app(), path);
            song.inspect_err(|error| log::warn!("the file could not be opened: {error}")).ok()
        });
        playback.bring_back(opened.as_ref().map(json_of), remembered, desk);
        self.settle();
    }

    fn run(&mut self, messages: &Receiver<Message<H>>) {
        loop {
            let due = self.playback.wakes_at().into_iter().chain(self.write_at).chain(self.outlets.wakes_at());
            let due = due.min_by(f64::total_cmp);
            let message = match due {
                Some(at) => messages.recv_timeout(Duration::from_secs_f64((at - self.desk.now()).max(0.0) / 1000.0)),
                None => messages.recv().map_err(RecvTimeoutError::from),
            };
            let Self { playback, desk, outlets, .. } = self;
            match message {
                Ok(Message::Act(act)) => act(playback, desk),
                Ok(Message::Engine(event)) => playback.on_engine(event, desk),
                Ok(Message::Ask(request, reply)) => outlets.ask(request, reply, playback, desk),
                Ok(Message::SystemDark(is_dark)) => outlets.set_system_dark(is_dark),
                Ok(Message::UpNext(song)) => outlets.set_up_next(song.as_ref()),
                Ok(Message::Cover(cover, accent)) => outlets.cover_read(&cover, accent),
                Ok(Message::Quit) | Err(RecvTimeoutError::Disconnected) => return,
                Err(RecvTimeoutError::Timeout) => {}
            }
            if playback.wakes_at().is_some_and(|at| at <= desk.now()) {
                playback.wake(desk);
            }
            self.settle();
            let now = self.desk.now();
            if self.write_at.take_if(|at| *at <= now).is_some() {
                self.desk.write_state(self.playback.model());
            }
        }
    }

    /// Does what the step asked for and tells the others and the window.
    fn settle(&mut self) {
        let mut told = Vec::new();
        for request in self.playback.take_requests() {
            if request == Request::SongChanged {
                self.desk.retry_files(&self.playback);
            }
            told.extend(self.desk.serve(request));
        }
        let state = self.playback.model().local_storage();
        if *state != self.saved {
            self.saved = state.clone();
            self.write_at = Some(self.desk.now() + WRITE_DELAY);
        }
        let Self { playback, desk, outlets, .. } = self;
        if let Some(cover) = outlets.cover_to_read(playback) {
            let inbox = desk.inbox.clone();
            desk.runtime.spawn_blocking(move || {
                let accent = outlets::accent_of(&cover);
                let _ = inbox.send(Message::Cover(cover, accent));
            });
        }
        let now = desk.now();
        let errands = outlets.follow(playback, &told, now, desk.wall_clock());
        (self.watch)(&Step { playback, requests: &told, errands: &errands, now });
    }

    fn quit(&mut self, messages: &Receiver<Message<H>>) {
        self.playback.quit(&mut self.desk);
        self.settle();
        self.desk.write_state(self.playback.model());
        self.desk.retry_files(&self.playback);
        let until = Instant::now() + FILES_TIMEOUT;
        while !self.desk.files.is_idle() {
            match messages.recv_timeout(until.saturating_duration_since(Instant::now())) {
                Ok(Message::Act(act)) => act(&mut self.playback, &mut self.desk),
                Ok(_) => {}
                Err(_) => break,
            }
        }
    }
}

/// What is outside the player: the engine, the clock, the library.
pub struct Desk<H: Host> {
    host: H,
    shared: Shared,
    inbox: Sender<Message<H>>,
    runtime: Handle,
    writes: Sender<Job<H>>,
    persister: Arc<Mutex<Persister>>,
    files: FileWrites,
    opens: OpenEngine,
    player: Option<Player>,
    /// Earns the duels that wait for the user.
    invites: Invites,
    since: Instant,
}

impl<H: Host> Desk<H> {
    fn player(&mut self) -> Result<&Player, String> {
        if self.player.is_none() {
            let inbox = self.inbox.clone();
            let report = move |event| drop(inbox.send(Message::Engine(event_of(event))));
            self.player = Some((self.opens)(Box::new(report))?);
        }
        self.player.as_ref().ok_or_else(|| "no engine".to_owned())
    }

    /// How the sound has gone out so far; `None` before the engine was needed.
    pub fn telemetry(&self) -> Option<TelemetrySnapshot> {
        self.player.as_ref().map(Player::telemetry_snapshot)
    }

    fn send(&self, act: impl FnOnce(&mut Playback, &mut Self) + Send + 'static) {
        let _ = self.inbox.send(Message::Act(Box::new(act)));
    }

    /// Reads something beside the thread; the act it gives is done when it is ready.
    fn read(&self, read: impl FnOnce(&H, &Handle) -> Act<H> + Send + 'static) {
        let (host, runtime, inbox) = (self.host.clone(), self.runtime.clone(), self.inbox.clone());
        self.runtime.spawn_blocking(move || drop(inbox.send(Message::Act(read(&host, &runtime)))));
    }

    /// Writes something, after everything asked to be written before.
    fn write(&self, job: impl FnOnce(&H, &Handle) + Send + 'static) {
        let _ = self.writes.send(Box::new(job));
    }

    /// Does the request, or hands it back as the window's.
    fn serve(&mut self, request: Request) -> Option<Request> {
        match request {
            Request::FetchSong { token, song_id } => self.read(move |host, _| {
                let song = commands::library_song_for_playback_inner(host.app(), &song_id);
                let song = song.map(|song| Some(json_of(&song)));
                Box::new(move |playback, desk| playback.song_fetched(token, song, desk))
            }),
            Request::FetchFile { token, path } => self.read(move |host, _| {
                let file = crate::appdata::song_from_path(host.app(), path).map(|file| json_of(&file));
                Box::new(move |playback, desk| playback.file_fetched(token, file, desk))
            }),
            // No tags are rewritten to make a file play (`healSongForPlayback` of the web runtime).
            Request::Repair { token, .. } => {
                self.send(move |playback, desk| playback.repaired(token, Ok(false), desk));
            }
            Request::SmartData { purpose, intensity, options, steering } => {
                let map = Arc::clone(&self.shared.taste_map);
                self.read(move |host, runtime| {
                    let app = host.app();
                    let read = || -> Res<Option<MegaData>> {
                        // The mode goes on only when a tierlist feeds it.
                        if purpose == Purpose::TurnOn && !shuffle::has_influence(&app.read()).map_err(fail)? {
                            return Ok(None);
                        }
                        let (intensity, options) = (Some(intensity), Some(options));
                        let data = crate::duels::shuffle_data(app, &map, Vec::new(), intensity, options, steering);
                        serde_json::from_value(runtime.block_on(data)?).map(Some).map_err(fail)
                    };
                    match read() {
                        Ok(data) => Box::new(move |playback, desk| playback.smart_data(purpose, data, desk)),
                        Err(error) => {
                            log::error!("Smart Shuffle's weights were not read: {error}");
                            Box::new(|_, _| ())
                        }
                    }
                });
            }
            Request::Explain { question, intensity, options } => self.read(move |host, runtime| {
                let (songs, intensity, options) = (question.songs.clone(), Some(intensity), Some(options));
                let answer = runtime.block_on(crate::duels::shuffle_explain(host.app(), songs, intensity, options));
                let answer = answer.unwrap_or(Value::Null);
                let explained = question.songs.iter().map(|song| Explanation::deserialize(&answer[song.as_str()]));
                let explained = explained.collect::<Result<Vec<_>, _>>().unwrap_or_default();
                Box::new(move |playback, _| playback.explained(question, explained))
            }),
            Request::AnalyseEnergy => {
                let energy = Arc::clone(&self.shared.energy);
                self.write(move |host, runtime| {
                    let work = crate::energy::energy_analysis(host.clone(), host.app(), &energy, Some(true));
                    if let Err(error) = runtime.block_on(work) {
                        log::warn!("the energy of the songs is not measured: {error}");
                    }
                });
            }
            Request::RecordSession(session, start) => {
                let (song, inbox) = (parse_view_id(&session.song_id).0.to_owned(), self.inbox.clone());
                self.write(move |host, runtime| {
                    let work = commands::record_session(host.clone(), host.app(), session, start);
                    match runtime.block_on(work) {
                        Ok(play) if play.is_full => {
                            let act: Act<H> = Box::new(move |playback, desk| desk.heard_out(playback, &song));
                            let _ = inbox.send(Message::Act(act));
                        }
                        Ok(_) => {}
                        Err(error) => log::error!("the listening session was not recorded: {error}"),
                    }
                });
            }
            Request::Save { key, text } => self.save(key, text),
            Request::Like(like) => {
                let inbox = self.inbox.clone();
                self.write(move |host, _| {
                    let songs = vec![like.song.clone()];
                    let changed = commands::favorites_toggle(host.clone(), host.app(), songs, Some(like.is_liked));
                    let changed = changed.map(|changed| !(changed.likes.is_empty() && changed.dislikes.is_empty()));
                    let act: Act<H> = Box::new(move |playback, desk| playback.liked(like, changed, desk));
                    let _ = inbox.send(Message::Act(act));
                });
            }
            request => return Some(request),
        }
        None
    }

    fn invite<T>(&mut self, playback: &mut Playback, f: impl FnOnce(&mut Invites, &mut Model) -> T) -> T {
        let mut invites = std::mem::take(&mut self.invites);
        let done = playback.with_model(|model| f(&mut invites, model), self);
        self.invites = invites;
        done
    }

    /// A song was heard to its end, which may earn a duel. 3.0.5 waits for an event of 1.x that its
    /// core does not send, so no duel was earned there.
    fn heard_out(&mut self, playback: &mut Playback, song: &str) {
        let now = self.wall_clock();
        let Some(pick) = self.invite(playback, |invites, model| invites.full_listen(song, now, model)) else { return };
        self.read(move |host, _| {
            let heard = |one: Candidate| (parse_view_id(&one.song).0.to_owned(), one.listened_at as i64);
            let candidates: Vec<_> = pick.candidates.into_iter().map(heard).collect();
            let song = crate::duels::pick_anchor(host.app(), &candidates, &pick.taken.into_iter().collect());
            let song = song.unwrap_or_else(|error| {
                log::warn!("no duel is earned: {error}");
                None
            });
            Box::new(move |playback, desk| {
                let now = desk.wall_clock();
                desk.invite(playback, |invites, model| invites.picked(song.as_deref(), now, model));
            })
        });
    }

    /// Keeps a text of its own key in the profile.
    fn save(&self, key: &'static str, text: String) {
        self.write(move |host, _| {
            let slices = [(key.to_owned(), text)].into();
            if let Err(error) = write_quiet(host.app(), |db, stamp| store::write(db, &slices, stamp)) {
                log::error!("{key} was not saved: {error}");
            }
        });
    }

    /// Writes what has changed of the state since the last write.
    fn write_state(&self, model: &Model) {
        let (state, persister) = (model.local_storage().clone(), Arc::clone(&self.persister));
        self.write(move |host, _| {
            let mut persister = persister.lock().unwrap_or_else(|e| e.into_inner());
            match write_quiet(host.app(), |db, stamp| Ok(persister.write_now(db, &state, stamp))) {
                Ok(Outcome::Failed(error)) | Err(error) => log::error!("the state was not written: {error}"),
                Ok(_) => {}
            }
        });
    }
}

/// Writes of the state change nothing that the lists read.
fn write_quiet<T>(
    app: &App,
    write: impl FnOnce(&mut nemora_core::db::Db, Stamp<'_>) -> nemora_core::Result<T>,
) -> Res<T> {
    let stamp = Stamp { now: nemora_core::time::now_ms() as f64, lib_rev: app.revision(), by: NATIVE };
    app.write_quiet(|db| write(db, stamp)).map_err(fail)
}

fn json_of(value: &Value) -> Json {
    json::parse(&value.to_string()).unwrap_or(Json::Null)
}

fn event_of(event: Event) -> EngineEvent {
    match event {
        Event::Loaded { token, duration } => EngineEvent::Loaded { token, duration },
        Event::Playing { token, position } => EngineEvent::Playing { token, position },
        Event::Paused { token, position } => EngineEvent::Paused { token, position },
        Event::Position { token, position } => EngineEvent::Position { token, position },
        Event::Seeked { token, position } => EngineEvent::Seeked { token, position },
        Event::Ended { token, next } => EngineEvent::Ended { token, next },
        Event::Error { token, message } => EngineEvent::Error { token, message },
    }
}

impl<H: Host> Engine for Desk<H> {
    fn load(&mut self, token: u64, source: &str, play: bool, at: f64) -> Result<(), String> {
        let path = source.split(['?', '#']).next().unwrap_or(source);
        let path = local_path_from_asset_url(path).unwrap_or_else(|| path.to_owned());
        self.player().map(|player| player.load(token, path.into(), play, at))
    }

    fn queue_next(&mut self, token: u64, song_id: Option<&str>) -> Result<Option<String>, String> {
        let path = match song_id {
            Some(song) => {
                let rows = rows_for(&self.host.app().read(), &[song.to_owned()]).map_err(fail)?;
                rows.into_iter().next().and_then(|row| row.path)
            }
            None => None,
        };
        let source = path.as_deref().map(|path| asset_url(Path::new(path)));
        self.player()?.queue_next(token, path.map(PathBuf::from));
        Ok(source)
    }

    fn play(&mut self) -> Result<(), String> {
        self.player().map(Player::play)
    }

    fn pause(&mut self) -> Result<(), String> {
        self.player().map(Player::pause)
    }

    fn seek(&mut self, seconds: f64) -> Result<(), String> {
        self.player().map(|player| player.seek(seconds))
    }

    fn stop(&mut self) -> Result<(), String> {
        self.player().map(Player::stop)
    }

    fn set_speed(&mut self, speed: f64) -> Result<(), String> {
        self.player().map(|player| player.set_speed(speed))
    }

    fn set_varispeed(&mut self, factor: f64) -> Result<(), String> {
        self.player().map(|player| player.set_varispeed(factor))
    }

    fn set_reverb(&mut self, amount: f64, size: ReverbSize) -> Result<(), String> {
        let size = nemora_audio::reverb::Size::named(size.name());
        self.player().map(|player| player.set_reverb(amount, size))
    }

    fn set_volume(&mut self, percent: f64, muted: bool) -> Result<(), String> {
        self.player().map(|player| player.set_volume(percent, muted))
    }

    fn set_equalizer(&mut self, gains: [f64; 10]) -> Result<(), String> {
        self.player().map(|player| player.set_equalizer(gains))
    }
}

impl<H: Host> Outside for Desk<H> {
    fn now(&self) -> f64 {
        self.since.elapsed().as_secs_f64() * 1000.0
    }

    fn wall_clock(&self) -> i64 {
        nemora_core::time::now_ms()
    }

    fn utc_offset(&self) -> i64 {
        crate::clock::utc_offset_min()
    }

    fn random(&mut self) -> f64 {
        let bits = getrandom::u64().unwrap_or_else(|_| self.since.elapsed().as_nanos() as u64);
        (bits >> 11) as f64 / (1u64 << 53) as f64
    }
}
