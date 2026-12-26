//! What playing music means to the application: picking a song, moving through the queue, shuffle,
//! repeat, volume and sound, bringing back the last song at a start, getting over a file the engine
//! refuses, and what is recorded about listening (`app/usePlaybackController.tsx`,
//! `app/usePlayerListeners.ts`, `app/useQueueOperations.ts`, the playback parts of `App.tsx`,
//! `other/listeningDataSession.ts`, `other/playbackRecovery.ts`, `other/resumePosition.ts`, 3.0.5).
//!
//! [`Playback`] owns the [`Model`] and the [`Player`]. It has no thread and no timer. Its owner
//! passes the engine and the clock ([`Outside`]) to every call, and after each call takes
//! [`Playback::take_requests`] and does them: those with a token are answered later by the method
//! named at the request. The owner also calls [`Playback::wake`] when [`Playback::wakes_at`] comes.

use std::collections::{HashMap, HashSet};

use nemora_core::mega_order::MegaData;
use nemora_core::plays::{EndReason, Fact, Session, StartReason};
use nemora_core::shuffle::{self, Explanation, Options};

use crate::equalizer;
use crate::json::{self, Json, Object};
use crate::model::{Action, ActionKind, Model};
use crate::player::{Engine, EngineEvent, Host, Media, Player, ReverbSize};
use crate::queue::{Place, PlayQueue, ShuffleMode, Shuffler, Update};
use crate::smart_shuffle::{Explained, Explanations, Mode, Question, Steer, Steering};
use crate::sound::{Change, Owner, Sound, SoundBoard, Unit};
use crate::view_state::Repeat;

/// How long a reason for the next song holds, in milliseconds: a skip that plays nothing (the end
/// of the queue) must not label the user's next own pick.
const REASON_HOLDS: f64 = 10_000.0;
/// The position is written at most this often while a song plays, in milliseconds.
const REMEMBER_EVERY: f64 = 4000.0;
/// The key the panel's own sound is saved under.
pub const SOUND_KEY: &str = "nemora.sound";
/// The key of the position to resume at: the main state holds the whole queue, too heavy to write
/// every few seconds.
pub const RESUME_KEY: &str = "nemora.resumePosition";
/// The key of what is being heard, written with the position: a process that is killed cannot close
/// its session, so the next start records it ([`left_open`]).
pub const LISTENING_KEY: &str = "nemora.listening";

/// The engine, and what else is outside the model.
pub trait Outside: Engine {
    /// Milliseconds from a fixed moment; never goes back.
    fn now(&self) -> f64;
    /// Milliseconds since 1970.
    fn wall_clock(&self) -> i64;
    /// Minutes the local time is ahead of UTC.
    fn utc_offset(&self) -> i64;
    /// A number in 0..1.
    fn random(&mut self) -> f64;
}

/// What the owner is asked to do.
#[derive(Debug, Clone, PartialEq)]
pub enum Request {
    /// Read the song from the library; answered by [`Playback::song_fetched`].
    FetchSong { token: u64, song_id: String },
    /// Read a file from outside the library; answered by [`Playback::file_fetched`].
    FetchFile { token: u64, path: String },
    /// Rewrite what is wrong in the file's tags; `song` is its id, or its path when it has none.
    /// Answered by [`Playback::repaired`].
    Repair { token: u64, song: String },
    /// Read Smart Shuffle's weights of the whole library; answered by [`Playback::smart_data`].
    SmartData { purpose: Purpose, intensity: f64, options: Options, steering: Option<shuffle::Steering> },
    /// Read why these songs play where they do; answered by [`Playback::explained`].
    Explain { question: Question, intensity: f64, options: Options },
    /// Energy flow needs every song's energy: go on with the analysis of the library.
    AnalyseEnergy,
    /// Hand what was heard to the core (`nemora_core::plays::record_with`).
    RecordSession(Session, StartReason),
    /// Keep a small text of its own key in the profile.
    Save { key: &'static str, text: String },
    /// Music has begun or stopped: the taskbar, the media keys, the energy saver.
    PlayingChanged(bool),
    /// Another song is in the player, at its beginning.
    SongChanged,
    /// Save whether the user likes a song; answered by [`Playback::liked`].
    Like(Like),
    /// The position has jumped: a seek has landed.
    Sought,
    /// The length of the song has become known, or is another one now.
    LengthChanged,
    /// A passing notice.
    Tell(Told),
    /// A dialog: this song cannot be played.
    Unplayable(Option<String>),
}

/// The notices of the player.
#[derive(Debug, Clone, PartialEq)]
pub enum Told {
    NoSongToPlay,
    CouldNotBePlayed {
        title: String,
    },
    /// The playing song has been deleted.
    StoppedByDeletion,
    SmartShuffleOn,
    SmartShuffleNeedsSongs,
    /// No tierlist influences the shuffle.
    SmartShuffleNeedsTierlist,
}

/// What Smart Shuffle's weights are read for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Purpose {
    /// For the queues to come: the saved one is in its smart order already, and a duel does not
    /// move the songs.
    Refresh,
    /// The mode goes on, if any tierlist feeds it.
    TurnOn,
    /// What has not played yet is ordered again: other steering, other settings.
    Reorder,
}

/// A song becomes a favourite, or is one no more.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Like {
    pub song: String,
    pub is_liked: bool,
    /// The user's choice and not a turn of the switch: it shows even when nothing had to change.
    is_chosen: bool,
}

/// Why the player is asked to move on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Skip {
    /// Next was pressed.
    User,
    /// The song ended, or a media key was pressed: a song that repeats starts again.
    Player,
}

/// A song that has been asked for and not yet read.
#[derive(Debug, Clone, PartialEq)]
struct Pending {
    song_id: String,
    start_play: bool,
    as_current: bool,
    target: Option<usize>,
    reasons: (StartReason, EndReason),
}

/// What the player observed while one song was current, for the core to judge when the song stops.
#[derive(Debug, Clone, PartialEq)]
struct Listening {
    song_id: String,
    duration: f64,
    /// A file from outside the library is not recorded.
    is_known: bool,
    start_reason: StartReason,
    started_at: i64,
    facts: Vec<Fact>,
    /// Where the song was heard last: the origin of a seek.
    last_position: i64,
    is_over: bool,
}

impl Listening {
    /// The session, were it to end now; `None` for a song that is not recorded.
    fn closed(&self, at_ms: i64, utc_offset_min: i64, position_ms: i64, reason: EndReason) -> Option<Session> {
        let mut facts = self.facts.clone();
        facts.push(Fact::End { at_ms, position_ms, reason });
        (self.is_known && !self.song_id.is_empty()).then(|| Session {
            song_id: self.song_id.clone(),
            started_at: self.started_at,
            utc_offset_min,
            duration_ms: ms(self.duration),
            source_kind: None,
            source_id: None,
            facts,
        })
    }
}

/// The session a killed process left open, from the text of [`LISTENING_KEY`]: it ended when it was
/// written last. It is for [`Request::RecordSession`]'s way, and the key is to be cleared after.
pub fn left_open(kept: &str) -> Option<(Session, StartReason)> {
    serde_json::from_str(kept).ok()?
}

/// What has been tried for the files that fail now, by song id or path. Forgotten once music plays.
#[derive(Debug, Clone, Default, PartialEq)]
struct Recovery {
    attempts: HashMap<String, u32>,
    repaired: HashSet<String>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Step {
    Retry { after: f64 },
    Repair,
    GiveUp,
}

impl Recovery {
    /// Counts a failure of the file and says what to do about it. First the cheap move, loading it
    /// again after a wait: the file may still be on its way into the library or held by another
    /// program. The one that writes to the file comes once, and only where its tags can be the
    /// cause (`is_refused`: the engine could not open or decode it).
    fn next(&mut self, key: &str, is_refused: bool) -> Step {
        let attempt = self.attempts.entry(key.to_owned()).or_insert(0);
        *attempt += 1;
        match *attempt {
            1 => Step::Retry { after: 250.0 },
            2 | 3 if is_refused && self.repaired.insert(key.to_owned()) => Step::Repair,
            2 => Step::Retry { after: 1000.0 },
            3 => Step::Retry { after: 2000.0 },
            _ => Step::GiveUp,
        }
    }
}

#[derive(Debug, Clone)]
struct Core {
    model: Model,
    sound: SoundBoard,
    smart: MegaData,
    steering: Steering,
    explanations: Explanations,
    requests: Vec<Request>,
    /// Goes up with every choice of what plays: an answer to an older one is dropped.
    intent: u64,
    pending: Option<Pending>,
    /// Where the song brought back at the start was left, until it can be sought.
    resume: Option<f64>,
    /// When the refused song is loaded again, and where it was.
    reload: Option<(f64, f64)>,
    /// Where the song whose file is being repaired was.
    repairing: Option<f64>,
    recovery: Recovery,
    /// The song begins to play as soon as it is loaded.
    start_play: bool,
    end_reason: EndReason,
    start_reason: Option<(StartReason, f64)>,
    listening: Option<Listening>,
    remembered_at: f64,
    volume: (f64, bool),
    gains: Option<[f64; 10]>,
    reverb: Option<(f64, ReverbSize)>,
}

#[derive(Debug, Clone)]
pub struct Playback {
    player: Player,
    core: Core,
}

/// The core with the outside at hand: the player's host.
struct Stage<'a, O> {
    core: &'a mut Core,
    out: &'a mut O,
}

/// Seconds as whole milliseconds, halves up.
fn ms(seconds: f64) -> i64 {
    (seconds * 1000.0 + 0.5).floor() as i64
}

fn text<'a>(value: &'a Json, key: &str) -> &'a str {
    value.get(key).and_then(Json::as_str).unwrap_or("")
}

impl<O: Outside> Host for Stage<'_, O> {
    type Engine = O;

    fn engine(&mut self) -> &mut O {
        self.out
    }

    fn now(&self) -> f64 {
        self.out.now()
    }

    fn next_song(&self) -> Option<String> {
        self.core.model.next_song().map(str::to_owned)
    }

    fn media(&mut self, player: &mut Player, event: Media) {
        match event {
            Media::Ready => {
                self.adopt_duration(player);
                self.resume(player);
                if self.core.start_play {
                    self.toggle(player, Some(true));
                }
            }
            Media::Play => {
                // Sound is coming out: the next failure deserves the full set of moves again.
                self.core.recovery = Recovery::default();
                self.change(player, ActionKind::CurrentSongPlaybackState, Json::Bool(true));
                self.ask(Request::PlayingChanged(true));
                let at = (self.out.wall_clock(), ms(player.position(self.out.now())));
                self.observe(Fact::Play { at_ms: at.0, position_ms: at.1 });
            }
            Media::Pause => {
                self.remember(player, true);
                self.change(player, ActionKind::CurrentSongPlaybackState, Json::Bool(false));
                self.ask(Request::PlayingChanged(false));
                self.save_stopped_position(player);
                let at = (self.out.wall_clock(), ms(player.position(self.out.now())));
                self.observe(Fact::Pause { at_ms: at.0, position_ms: at.1 });
            }
            Media::Time => {
                self.remember(player, false);
                let position = ms(player.position(self.out.now()));
                if let Some(listening) = self.core.listening.as_mut().filter(|l| !l.is_over && !player.seeking()) {
                    listening.last_position = position;
                }
            }
            Media::Seeking => self.sought(ms(player.position(self.out.now()))),
            Media::Seeked => {
                self.remember(player, true);
                self.ask(Request::Sought);
            }
            Media::DurationChange => self.ask(Request::LengthChanged),
            Media::Ended => {
                // Before the queue moves on: a song that starts again opens another session.
                self.stop_listening(player, EndReason::Finished);
                self.skip_forward(player, Skip::Player);
            }
            Media::Error => self.refused(player),
            Media::LoadStart | Media::SpeedChange => {}
        }
    }
}

impl<O: Outside> Stage<'_, O> {
    fn ask(&mut self, request: Request) {
        self.core.requests.push(request);
    }

    /// The weights, under what the user has set and steers by now.
    fn ask_smart_data(&mut self, purpose: Purpose) {
        let Core { steering, model, .. } = &*self.core;
        let (intensity, options) = (steering.intensity(model), steering.options(model));
        let steering = steering.for_core(model);
        self.ask(Request::SmartData { purpose, intensity, options, steering });
    }

    // ----- the model and the engine that follows it ----------------------------------------------

    fn change(&mut self, player: &mut Player, kind: ActionKind, data: impl Into<Option<Json>>) {
        let _ = self.core.model.apply(&Action::new(kind, data));
        self.follow(player);
    }

    fn save(&mut self, player: &mut Player, slice: &str, key: &str, value: Json) {
        self.core.model.save(slice, key, value);
        self.follow(player);
    }

    /// The engine follows the model: volume, equalizer, speed and the song to continue with.
    fn follow(&mut self, player: &mut Player) {
        let volume = self.core.model.volume();
        if volume != self.core.volume {
            self.core.volume = volume;
            let _ = self.out.set_volume(volume.0, volume.1);
        }
        let saved = self.core.model.local_storage();
        let gains = equalizer::gains_of(saved.get("equalizerPreset").unwrap_or(&Json::Null));
        if self.core.gains != Some(gains) {
            self.core.gains = Some(gains);
            let _ = self.out.set_equalizer(gains);
        }
        player.set_speed(self.core.model.playback_rate(), self);
        player.queue_next(self);
    }

    /// The engine gets the sound that is to be heard.
    fn apply_sound(&mut self, player: &mut Player) {
        let sound = self.core.sound.heard().applied();
        player.set_varispeed(sound.varispeed, self);
        let reverb = Some((sound.reverb, sound.size));
        if reverb != self.core.reverb {
            self.core.reverb = reverb;
            player.set_reverb(sound.reverb, sound.size, self);
        }
        if self.core.model.playback_rate() != sound.speed {
            self.save(player, "playback", "playbackRate", Json::Number(sound.speed));
        }
    }

    /// Keeps the panel's own sound.
    fn save_sound(&mut self) {
        let text = self.core.sound.saved_text();
        self.ask(Request::Save { key: SOUND_KEY, text });
    }

    // ----- playing a song ------------------------------------------------------------------------

    /// Something else is to play, or nothing: whatever was on its way for the last choice is off.
    fn begin(&mut self) -> u64 {
        self.core.intent += 1;
        self.core.pending = None;
        self.core.resume = None;
        self.core.reload = None;
        self.core.repairing = None;
        self.core.intent
    }

    fn take_reasons(&mut self) -> (StartReason, EndReason) {
        let end = std::mem::replace(&mut self.core.end_reason, EndReason::UserSelected);
        (self.take_start_reason(), end)
    }

    fn take_start_reason(&mut self) -> StartReason {
        let now = self.out.now();
        let given = self.core.start_reason.take().filter(|(_, at)| now - at < REASON_HOLDS);
        given.map_or(StartReason::UserSelected, |(reason, _)| reason)
    }

    fn starts_for(&mut self, reason: StartReason) {
        self.core.start_reason = Some((reason, self.out.now()));
    }

    fn play_song(
        &mut self,
        player: &mut Player,
        song: Option<&str>,
        start_play: bool,
        as_current: bool,
        target: Option<usize>,
    ) {
        self.begin();
        self.core.recovery = Recovery::default();
        match song {
            Some(song) => self.load_song(player, song, start_play, as_current, target),
            None => self.ask(Request::Unplayable(None)),
        }
    }

    fn load_song(
        &mut self,
        player: &mut Player,
        song: &str,
        start_play: bool,
        as_current: bool,
        target: Option<usize>,
    ) {
        if self.core.model.song_id() == song {
            return self.toggle(player, None);
        }
        let reasons = self.take_reasons();
        self.core.pending = Some(Pending { song_id: song.to_owned(), start_play, as_current, target, reasons });
        self.ask(Request::FetchSong { token: self.core.intent, song_id: song.to_owned() });
    }

    fn set_source(&mut self, player: &mut Player, path: &str) {
        // The stamp makes it a new source even for the file that played last.
        let source = format!("{path}?ts={}", self.out.wall_clock());
        player.set_source(&source, self);
    }

    fn song_fetched(&mut self, player: &mut Player, song: Json) {
        let Some(pending) = self.core.pending.take() else { return };
        let path = text(&song, "path").to_owned();
        let duration = song.get("duration").and_then(Json::as_f64).unwrap_or(0.0);
        self.change(player, ActionKind::CurrentSongDataChange, song);

        let song = self.core.model.song().clone();
        let id = text(&song, "songId");
        // A version plays with its own sound, a switched song with the one it was given; any other
        // with the panel's.
        let version = song.get("version").filter(|version| version.is_truthy());
        let version = version.map(|version| {
            let row = version.get("id").and_then(Json::as_f64).unwrap_or(0.0) as i64;
            (row, text(version, "name"), Sound::from_json(version))
        });
        self.core.sound.song_started(id, version);
        self.apply_sound(player);

        self.set_source(player, &path);
        self.ask(Request::SongChanged);
        self.core.start_play = pending.start_play;
        self.listen(player, &pending.song_id, duration, false, true, Some(pending.reasons));

        let mut queue = self.core.model.queue();
        queue.song_started(id, pending.as_current, pending.target);
        self.set_queue(player, &queue);
    }

    fn play_file(&mut self, player: &mut Player, file: Json, start_play: bool) {
        let id = text(&file, "songId").to_owned();
        if file.get("isKnownSource").is_some_and(Json::is_truthy) {
            return self.load_song(player, &id, start_play, false, None);
        }
        let reasons = self.take_reasons();
        self.core.recovery = Recovery::default();
        let path = text(&file, "path").to_owned();
        let duration = file.get("duration").and_then(Json::as_f64).unwrap_or(0.0);
        self.change(player, ActionKind::CurrentSongDataChange, file);
        // Not with the sound of the version that played before.
        self.core.sound.nothing_plays();
        self.apply_sound(player);
        self.set_source(player, &path);
        self.core.start_play = start_play;
        if start_play {
            self.toggle(player, None);
        }
        self.listen(player, &id, duration, false, false, Some(reasons));
    }

    /// Plays or pauses; with `to_play` only if that changes anything. A song still loading is left
    /// alone: it begins by itself if it was picked to play.
    fn toggle(&mut self, player: &mut Player, to_play: Option<bool>) {
        if self.core.model.song_id().is_empty() {
            return self.ask(Request::Tell(Told::NoSongToPlay));
        }
        if to_play.is_some_and(|play| play != player.paused()) || !player.ready() {
            return;
        }
        if !player.paused() {
            let _ = player.pause(self);
        } else if player.play(self).is_err() {
            self.refused(player);
        }
    }

    fn adopt_duration(&mut self, player: &mut Player) {
        let is_known = self.core.model.song().get("duration").and_then(Json::as_f64).is_some_and(|d| d > 0.0);
        if let Some(decoded) = player.duration().filter(|decoded| *decoded > 0.0 && !is_known) {
            self.core.model.set_song_duration(decoded);
            self.follow(player);
        }
    }

    /// The song brought back at the start goes to where it was left.
    fn resume(&mut self, player: &mut Player) {
        let Some(at) = self.core.resume.take() else { return };
        // A song that was over starts again from the top.
        if player.duration().is_some_and(|length| at > length - 3.0) {
            return;
        }
        player.seek(at, self);
        self.change(player, ActionKind::UpdateSongPosition, Json::Number(at));
    }

    // ----- the queue -----------------------------------------------------------------------------

    fn set_queue(&mut self, player: &mut Player, queue: &PlayQueue) {
        self.change(player, ActionKind::UpdateQueue, queue.to_json());
    }

    /// Runs `f` on the queue with a shuffler of the mode that is on.
    fn with_queue<R>(&mut self, f: impl FnOnce(&mut PlayQueue, &mut Shuffler<'_>) -> R) -> (PlayQueue, R) {
        let mut queue = self.core.model.queue();
        let mode = self.core.model.shuffle_mode();
        let mut random = || self.out.random();
        let result = f(&mut queue, &mut Shuffler { mode, smart: &self.core.smart, random: &mut random });
        (queue, result)
    }

    /// The mode after the queue was made anew. The two shuffles exclude each other.
    fn set_shuffle_mode(&mut self, player: &mut Player, mode: ShuffleMode) {
        if mode == ShuffleMode::Smart {
            return;
        }
        self.change(player, ActionKind::ToggleShuffleState, Json::Bool(mode == ShuffleMode::Random));
        if self.core.model.shuffle_mode() == ShuffleMode::Smart {
            self.change(player, ActionKind::ToggleTierShuffleState, Json::Bool(false));
        }
    }

    fn create_queue(
        &mut self,
        player: &mut Player,
        songs: Vec<String>,
        kind: &str,
        id: Option<String>,
        shuffle: Option<bool>,
        start: bool,
    ) {
        let shuffle = shuffle.unwrap_or(self.core.model.shuffle_mode() != ShuffleMode::Off);
        let (queue, mode) = self.with_queue(|queue, shuffler| {
            let mode;
            (*queue, mode) = PlayQueue::create(songs, kind, id, shuffle, shuffler);
            mode
        });
        self.set_shuffle_mode(player, mode);
        self.set_queue(player, &queue);
        if start {
            // The user chose the list, the queue chose its first song.
            self.starts_for(StartReason::Auto);
            self.go_to(player, 0);
        }
    }

    fn update_queue(&mut self, player: &mut Player, update: Update, play: bool) {
        let asked = update.current;
        let (queue, mode) = self.with_queue(|queue, shuffler| queue.update(update, shuffler));
        self.set_shuffle_mode(player, mode);
        self.set_queue(player, &queue);
        if let (true, Place::At(asked)) = (play, asked) {
            let at = queue.current.unwrap_or(asked);
            self.play_song(player, queue.songs.get(at).map(String::as_str), true, false, Some(at));
        }
    }

    /// Plays the song at this place of the queue.
    fn go_to(&mut self, player: &mut Player, at: usize) {
        self.save(player, "queue", "currentSongIndex", Json::Number(at as f64));
        let queue = self.core.model.queue();
        self.play_song(player, queue.songs.get(at).map(String::as_str), true, false, Some(at));
    }

    /// The song in the player starts from the top, as another listen.
    fn start_again(&mut self, player: &mut Player) {
        player.seek(0.0, self);
        self.toggle(player, Some(true));
        let duration = self.core.model.song().get("duration").and_then(Json::as_f64).unwrap_or(0.0);
        let id = self.core.model.song_id().to_owned();
        self.listen(player, &id, duration, true, true, None);
    }

    /// The queue moves to this place. Where the song in the player follows itself (the only one of
    /// the queue, the same one twice in a row) it starts again; picked by the user it would pause.
    fn move_to(&mut self, player: &mut Player, at: usize) {
        let song = self.core.model.song_id();
        if song.is_empty() || self.core.model.queue().songs.get(at).is_none_or(|next| next != song) {
            return self.go_to(player, at);
        }
        self.save(player, "queue", "currentSongIndex", Json::Number(at as f64));
        self.begin();
        self.core.recovery = Recovery::default();
        self.start_again(player);
    }

    fn skip_back(&mut self, player: &mut Player) {
        if player.position(self.out.now()) > 5.0 {
            return player.seek(0.0, self);
        }
        self.core.end_reason = EndReason::UserPrevious;
        self.starts_for(StartReason::UserPrevious);
        let queue = self.core.model.queue();
        match queue.current {
            Some(0) if queue.songs.is_empty() => {}
            Some(0) => self.move_to(player, queue.songs.len() - 1),
            Some(at) => self.move_to(player, at - 1),
            None => self.move_to(player, 0),
        }
    }

    fn skip_forward(&mut self, player: &mut Player, skip: Skip) {
        if skip == Skip::User {
            self.core.end_reason = EndReason::UserNext;
        }
        // The queue brings the next song, the user did not pick it.
        self.starts_for(StartReason::Auto);
        let repeat = self.core.model.repeat();
        if repeat == Repeat::One && skip == Skip::Player {
            return self.start_again(player);
        }
        let queue = self.core.model.queue();
        if queue.songs.is_empty() {
            return;
        }
        match queue.current {
            Some(at) if at + 1 != queue.songs.len() => self.move_to(player, at + 1),
            Some(_) if repeat != Repeat::All => {}
            _ => self.move_to(player, 0),
        }
    }

    // ----- a file the engine refuses -------------------------------------------------------------

    fn refused(&mut self, player: &mut Player) {
        let song = self.core.model.song();
        let name = |keys: &[&str]| keys.iter().map(|key| text(song, key)).find(|s| !s.is_empty()).map(str::to_owned);
        let key = name(&["songId", "path"]);
        let title = name(&["title", "path"]).unwrap_or_default();
        let position = player.position(self.out.now());
        let step = self.core.recovery.next(key.as_deref().unwrap_or("unknown-source"), player.error().is_some());
        match step {
            Step::Retry { after } => self.core.reload = Some((self.out.now() + after, position)),
            Step::Repair => {
                self.core.repairing = Some(position);
                self.ask(Request::Repair { token: self.core.intent, song: key.unwrap_or_default() });
            }
            Step::GiveUp => {
                let _ = player.pause(self);
                self.ask(Request::Tell(Told::CouldNotBePlayed { title }));
            }
        }
    }

    fn repaired(&mut self, player: &mut Player, changed: bool) {
        let Some(position) = self.core.repairing.take() else { return };
        if changed {
            return self.reload(player, position);
        }
        // Nothing to repair, or a file that cannot even be read: very often one that has not fully
        // arrived. The ladder has a longer wait left.
        self.core.reload = Some((self.out.now() + 1000.0, position));
    }

    fn reload(&mut self, player: &mut Player, position: f64) {
        if player.source().is_empty() {
            return;
        }
        let path = player.source().split('?').next().unwrap_or("").to_owned();
        self.set_source(player, &path);
        player.seek(position, self);
    }

    // ----- what is heard -------------------------------------------------------------------------

    /// The song that is to be observed from now on; the one before is closed.
    fn listen(
        &mut self,
        player: &mut Player,
        song: &str,
        duration: f64,
        is_repeated: bool,
        is_known: bool,
        reasons: Option<(StartReason, EndReason)>,
    ) {
        if !is_repeated && self.core.listening.as_ref().is_some_and(|listening| listening.song_id == song) {
            return;
        }
        let (start_reason, end) = reasons.unwrap_or_else(|| self.take_reasons());
        self.stop_listening(player, end);
        let mut facts = Vec::new();
        if !player.paused() {
            let position_ms = ms(player.position(self.out.now()));
            facts.push(Fact::Play { at_ms: self.out.wall_clock(), position_ms });
        }
        self.core.listening = Some(Listening {
            song_id: song.to_owned(),
            duration,
            is_known,
            start_reason,
            started_at: self.out.wall_clock(),
            facts,
            last_position: 0,
            is_over: false,
        });
    }

    fn observe(&mut self, fact: Fact) {
        if let Some(listening) = self.core.listening.as_mut().filter(|listening| !listening.is_over) {
            listening.facts.push(fact);
        }
    }

    fn sought(&mut self, to_ms: i64) {
        let at_ms = self.out.wall_clock();
        let Some(listening) = self.core.listening.as_mut().filter(|listening| !listening.is_over) else { return };
        let from_ms = std::mem::replace(&mut listening.last_position, to_ms);
        // Before the song first plays, a seek only sets where it starts.
        if listening.facts.iter().any(|fact| matches!(fact, Fact::Play { .. })) {
            listening.facts.push(Fact::Seek { at_ms, from_ms, to_ms });
        }
    }

    fn stop_listening(&mut self, player: &Player, reason: EndReason) {
        let (now, at_ms, utc_offset_min) = (self.out.now(), self.out.wall_clock(), self.out.utc_offset());
        let Some(listening) = self.core.listening.as_mut().filter(|listening| !listening.is_over) else { return };
        listening.is_over = true;
        let position_ms = match (reason, ms(player.position(now))) {
            (EndReason::Finished, _) => ms(listening.duration),
            (_, 0) => listening.last_position,
            (_, position) => position,
        };
        let Some(session) = listening.closed(at_ms, utc_offset_min, position_ms, reason) else { return };
        let start_reason = listening.start_reason;
        self.ask(Request::RecordSession(session, start_reason));
        // After the session itself: were it lost in between, the next start would record it.
        self.ask(Request::Save { key: LISTENING_KEY, text: "null".to_owned() });
    }

    /// Keeps what was heard so far, as if the application closed now.
    fn keep_listening(&mut self, position: f64) {
        let Some(listening) = self.core.listening.as_ref().filter(|listening| !listening.is_over) else { return };
        if !listening.facts.iter().any(|fact| matches!(fact, Fact::Play { .. })) {
            return;
        }
        let (at_ms, utc_offset_min) = (self.out.wall_clock(), self.out.utc_offset());
        let session = listening.closed(at_ms, utc_offset_min, ms(position), EndReason::AppClosed);
        let Some(session) = session else { return };
        match serde_json::to_string(&(session, listening.start_reason)) {
            Ok(text) => self.ask(Request::Save { key: LISTENING_KEY, text }),
            Err(error) => log::warn!("what is being heard is not kept: {error}"),
        }
    }

    /// Keeps where the song is for the next start; `at_once` on a pause, a seek and at the end.
    fn remember(&mut self, player: &Player, at_once: bool) {
        let (id, now) = (self.core.model.song_id(), self.out.now());
        if id.is_empty() || !at_once && now - self.core.remembered_at < REMEMBER_EVERY {
            return;
        }
        let saved: Object = [("songId", Json::String(id.to_owned())), ("position", Json::Number(player.position(now)))]
            .into_iter()
            .map(|(key, value)| (key.to_owned(), value))
            .collect();
        self.core.remembered_at = now;
        self.ask(Request::Save { key: RESUME_KEY, text: Json::Object(saved).stringify() });
        self.keep_listening(player.position(now));
    }

    fn save_stopped_position(&mut self, player: &mut Player) {
        let saved = self.core.model.local_storage().get("playback").and_then(|p| p.get("currentSong"));
        let Some(Json::Object(song)) = saved else { return };
        let mut song = song.clone();
        song.insert("stoppedPosition", Json::Number(player.position(self.out.now())));
        self.save(player, "playback", "currentSong", Json::Object(song));
    }
}

/// The position [`RESUME_KEY`] keeps for this song, if the last song remembered is that one.
fn remembered_position(saved: Option<&str>, song: &str) -> Option<f64> {
    let saved = json::parse(saved?).ok()?;
    saved.get("position").and_then(Json::as_f64).filter(|_| text(&saved, "songId") == song)
}

impl Playback {
    /// Over the model as it was saved, and the panel's sound (the text of [`SOUND_KEY`]).
    pub fn new(model: Model, sound: Option<&str>) -> Self {
        let sound = SoundBoard::new(sound, model.playback_rate());
        let core = Core {
            model,
            sound,
            smart: MegaData::default(),
            steering: Steering::default(),
            explanations: Explanations::default(),
            requests: Vec::new(),
            intent: 0,
            pending: None,
            resume: None,
            reload: None,
            repairing: None,
            recovery: Recovery::default(),
            start_play: false,
            end_reason: EndReason::UserSelected,
            start_reason: None,
            listening: None,
            remembered_at: 0.0,
            // What a new engine plays with.
            volume: (100.0, false),
            gains: None,
            reverb: None,
        };
        Self { player: Player::new(), core }
    }

    fn with<O: Outside, R>(&mut self, out: &mut O, f: impl FnOnce(&mut Stage<'_, O>, &mut Player) -> R) -> R {
        f(&mut Stage { core: &mut self.core, out }, &mut self.player)
    }

    pub fn model(&self) -> &Model {
        &self.core.model
    }

    pub fn player(&self) -> &Player {
        &self.player
    }

    pub fn sound(&self) -> &SoundBoard {
        &self.core.sound
    }

    /// What the owner has to do now, in order.
    pub fn take_requests(&mut self) -> Vec<Request> {
        std::mem::take(&mut self.core.requests)
    }

    /// When [`Playback::wake`] has something to do; a moment that has passed means at once.
    pub fn wakes_at(&self) -> Option<f64> {
        let reload = self.core.reload.map(|(at, _)| at);
        let explain = self.core.explanations.wakes_at();
        self.player.wakes_at().into_iter().chain(reload).chain(explain).min_by(f64::total_cmp)
    }

    pub fn wake(&mut self, out: &mut impl Outside) {
        self.with(out, |stage, player| {
            if let Some((_, position)) = stage.core.reload.take_if(|(at, _)| *at <= stage.out.now()) {
                stage.reload(player, position);
            }
            if let Some(question) = stage.core.explanations.wake(stage.out.now()) {
                let Core { steering, model, .. } = &*stage.core;
                let (intensity, options) = (steering.intensity(model), steering.options(model));
                stage.ask(Request::Explain { question, intensity, options });
            }
            player.wake(stage);
        });
    }

    pub fn on_engine(&mut self, event: EngineEvent, out: &mut impl Outside) {
        self.with(out, |stage, player| player.on_engine(event, stage));
    }

    // ----- the start and the end of the application ----------------------------------------------

    /// The engine gets the saved volume, equalizer and sound; the saved modes go on.
    pub fn start(&mut self, out: &mut impl Outside) {
        self.with(out, |stage, player| {
            stage.follow(player);
            stage.apply_sound(player);
            let saved = stage.core.model.local_storage().get("playback").cloned().unwrap_or(Json::Null);
            stage.change(player, ActionKind::ToggleShuffleState, saved.get("isShuffling").cloned());
            // The saved queue is in its smart order already: only the weights are read.
            if saved.get("isTierShuffling").is_some_and(Json::is_truthy) {
                stage.change(player, ActionKind::ToggleTierShuffleState, Json::Bool(true));
                stage.ask_smart_data(Purpose::Refresh);
            }
        });
    }

    /// After [`Playback::start`]: plays the file the application was opened with, or else brings
    /// back the last song, paused where it was. `remembered` is the text of [`RESUME_KEY`]. Not to
    /// be called once the user has picked a song.
    pub fn bring_back(&mut self, file: Option<Json>, remembered: Option<&str>, out: &mut impl Outside) {
        if let Some(file) = file {
            return self.play_file(file, true, out);
        }
        let saved = self.core.model.local_storage().get("playback").and_then(|p| p.get("currentSong"));
        let Some(saved) = saved else { return };
        let song = text(saved, "songId").to_owned();
        if song.is_empty() {
            return;
        }
        let stopped = saved.get("stoppedPosition").and_then(Json::as_f64).unwrap_or(0.0);
        let at = remembered_position(remembered, &song).unwrap_or(stopped);
        self.with(out, |stage, player| {
            stage.starts_for(StartReason::Resume);
            stage.play_song(player, Some(&song), false, false, None);
            stage.core.resume = Some(at).filter(|at| *at > 1.0);
        });
    }

    /// The application quits: where the song is and what was heard of it are kept.
    pub fn quit(&mut self, out: &mut impl Outside) {
        self.with(out, |stage, player| {
            stage.remember(player, true);
            stage.save_stopped_position(player);
            for key in ["isRepeating", "isShuffling", "isTierShuffling"] {
                let value = stage.core.model.player().get(key).cloned().unwrap_or(Json::Undefined);
                stage.save(player, "playback", key, value);
            }
            stage.stop_listening(player, EndReason::AppClosed);
        });
    }

    // ----- playing -------------------------------------------------------------------------------

    /// Plays a song of the library. The song that is in the player already is played or paused.
    /// `target` is the place of the queue it is played from; with `as_current` the song is moved
    /// to follow the one that played.
    pub fn play_song(&mut self, song: &str, as_current: bool, target: Option<usize>, out: &mut impl Outside) {
        self.with(out, |stage, player| stage.play_song(player, Some(song), true, as_current, target));
    }

    /// Answers [`Request::FetchSong`]. `Ok(None)`: there is no such song.
    pub fn song_fetched(&mut self, token: u64, song: Result<Option<Json>, String>, out: &mut impl Outside) {
        if token != self.core.intent {
            return;
        }
        self.with(out, |stage, player| match song {
            Ok(Some(song)) => stage.song_fetched(player, song),
            Ok(None) => {}
            Err(error) => stage.ask(Request::Unplayable(Some(error))),
        });
    }

    /// Plays a file that may be outside the library, as the core describes it.
    pub fn play_file(&mut self, file: Json, start_play: bool, out: &mut impl Outside) {
        self.with(out, |stage, player| {
            stage.begin();
            stage.play_file(player, file, start_play);
        });
    }

    /// Plays the file at this path.
    pub fn open_file(&mut self, path: &str, out: &mut impl Outside) {
        self.with(out, |stage, _| {
            let token = stage.begin();
            stage.core.recovery = Recovery::default();
            stage.ask(Request::FetchFile { token, path: path.to_owned() });
        });
    }

    /// Answers [`Request::FetchFile`].
    pub fn file_fetched(&mut self, token: u64, file: Result<Json, String>, out: &mut impl Outside) {
        if token != self.core.intent {
            return;
        }
        self.with(out, |stage, player| match file {
            Ok(file) => stage.play_file(player, file, true),
            Err(error) => stage.ask(Request::Unplayable(Some(error))),
        });
    }

    /// Answers [`Request::Repair`]: whether the file was changed.
    pub fn repaired(&mut self, token: u64, changed: Result<bool, String>, out: &mut impl Outside) {
        if token == self.core.intent {
            self.with(out, |stage, player| stage.repaired(player, changed == Ok(true)));
        }
    }

    /// Plays or pauses; with `to_play` only if that changes anything.
    pub fn toggle(&mut self, to_play: Option<bool>, out: &mut impl Outside) {
        self.with(out, |stage, player| stage.toggle(player, to_play));
    }

    /// To the song before; a song that has played for over five seconds starts again instead.
    pub fn skip_back(&mut self, out: &mut impl Outside) {
        self.with(out, |stage, player| stage.skip_back(player));
    }

    pub fn skip_forward(&mut self, skip: Skip, out: &mut impl Outside) {
        self.with(out, |stage, player| stage.skip_forward(player, skip));
    }

    /// Seeks within the song.
    pub fn seek(&mut self, seconds: f64, out: &mut impl Outside) {
        self.with(out, |stage, player| {
            if player.duration().is_some_and(|length| (0.0..=length).contains(&seconds)) {
                player.seek(seconds, stage);
            }
        });
    }

    /// The song in the player has other data (its tags were edited, its cover changed).
    pub fn update_song(&mut self, song: Json, out: &mut impl Outside) {
        let (now, then) = (self.core.model.song_id(), text(&song, "songId"));
        if now.is_empty() || then.is_empty() || now == then {
            self.with(out, |stage, player| stage.change(player, ActionKind::CurrentSongDataChange, song));
        }
    }

    /// The song in the player becomes a favourite or not; `None` turns it over. `is_saved`: that was
    /// done where the song is shown too, and only the player has to follow.
    pub fn like(&mut self, is_liked: Option<bool>, is_saved: bool, out: &mut impl Outside) {
        let model = &self.core.model;
        let is_now = model.song().get("isAFavorite").is_some_and(Json::is_truthy);
        let like = Like {
            song: model.song_id().to_owned(),
            is_liked: is_liked.unwrap_or(!is_now),
            is_chosen: is_liked.is_some(),
        };
        if like.song.is_empty() {
            return;
        }
        if like.is_liked != is_now && !is_saved {
            self.core.requests.push(Request::Like(like));
        } else {
            self.liked(like, Ok(false), out);
        }
    }

    /// Answers [`Request::Like`]: whether the library had to change.
    pub fn liked(&mut self, like: Like, changed: Result<bool, String>, out: &mut impl Outside) {
        let is_shown = changed.is_ok_and(|changed| changed || like.is_chosen);
        if is_shown && like.song == self.core.model.song_id() {
            self.with(out, |stage, player| {
                stage.change(player, ActionKind::ToggleIsFavoriteState, Json::Bool(like.is_liked));
            });
        }
    }

    /// The song in the player has been deleted: it stops and leaves the queue.
    pub fn song_deleted(&mut self, out: &mut impl Outside) {
        self.with(out, |stage, player| {
            stage.begin();
            stage.toggle(player, Some(false));
            player.seek(0.0, stage);
            let _ = player.pause(stage);
            let mut songs = stage.core.model.queue().songs;
            songs.retain(|song| song != stage.core.model.song_id());
            let update = Update { current: Place::Nowhere, songs: Some(songs), ..Update::default() };
            stage.update_queue(player, update, false);
            stage.change(player, ActionKind::CurrentSongDataChange, Json::Object(Object::new()));
            stage.ask(Request::Tell(Told::StoppedByDeletion));
        });
    }

    // ----- the queue -----------------------------------------------------------------------------

    /// Makes a queue of these songs. `shuffle` left out keeps the shuffle that is on. With `start`
    /// its first song plays.
    pub fn create_queue(
        &mut self,
        songs: Vec<String>,
        kind: &str,
        id: Option<String>,
        shuffle: Option<bool>,
        start: bool,
        out: &mut impl Outside,
    ) {
        self.with(out, |stage, player| stage.create_queue(player, songs, kind, id, shuffle, start));
    }

    /// Changes the queue; with `play` the song at the place it names plays. A change that does not
    /// shuffle turns either shuffle off.
    pub fn update_queue(&mut self, update: Update, play: bool, out: &mut impl Outside) {
        self.with(out, |stage, player| stage.update_queue(player, update, play));
    }

    /// Puts these songs right after the one that plays.
    pub fn play_next(&mut self, songs: &[String], out: &mut impl Outside) {
        let (songs, current) = self.core.model.queue().with_next(songs, self.core.model.song_id());
        let current = current.map_or(Place::Same, Place::At);
        self.update_queue(Update { current, songs: Some(songs), ..Update::default() }, false, out);
    }

    /// Puts these songs at the end of the queue.
    pub fn add_to_queue(&mut self, added: &[String], out: &mut impl Outside) {
        let mut songs = self.core.model.queue().songs;
        songs.extend_from_slice(added);
        self.update_queue(Update { songs: Some(songs), ..Update::default() }, false, out);
    }

    /// Takes a song of the queue to another place. The shuffle that is on stays on.
    pub fn move_in_queue(&mut self, from: usize, to: usize, out: &mut impl Outside) {
        self.with(out, |stage, player| {
            let mut queue = stage.core.model.queue();
            if queue.move_song(from, to) {
                stage.set_queue(player, &queue);
            }
        });
    }

    /// Takes the songs at these places out of the queue; one that plays goes on. The shuffle that is
    /// on stays on.
    pub fn remove_from_queue(&mut self, places: &HashSet<usize>, out: &mut impl Outside) {
        self.with(out, |stage, player| {
            let mut queue = stage.core.model.queue();
            queue.take_out(places);
            stage.set_queue(player, &queue);
        });
    }

    /// Plays the song at this place of the queue.
    pub fn go_to(&mut self, at: usize, out: &mut impl Outside) {
        self.with(out, |stage, player| stage.go_to(player, at));
    }

    /// The plain shuffle's switch alone: the queue stays in its order, and only one made from now on
    /// is shuffled.
    pub fn set_shuffle(&mut self, on: bool, out: &mut impl Outside) {
        self.with(out, |stage, player| stage.change(player, ActionKind::ToggleShuffleState, Json::Bool(on)));
    }

    /// Smart Shuffle goes on or off; `None` turns it over. On, it orders the same queue by the
    /// weights and the song goes on playing; off, the order from before comes back.
    pub fn toggle_smart_shuffle(&mut self, on: Option<bool>, out: &mut impl Outside) {
        self.with(out, |stage, player| {
            let was_on = stage.core.model.shuffle_mode() == ShuffleMode::Smart;
            if !on.unwrap_or(!was_on) {
                stage.change(player, ActionKind::ToggleTierShuffleState, Json::Bool(false));
                if was_on {
                    let mut queue = stage.core.model.queue();
                    queue.smart_shuffle_off();
                    stage.set_queue(player, &queue);
                }
            } else if stage.core.model.queue().songs.is_empty() {
                stage.ask(Request::Tell(Told::SmartShuffleNeedsSongs));
            } else {
                stage.ask_smart_data(Purpose::TurnOn);
            }
        });
    }

    /// Answers [`Request::SmartData`], with its purpose; not called when the core has failed.
    /// `None`, to [`Purpose::TurnOn`] only: no tierlist feeds the shuffle.
    pub fn smart_data(&mut self, purpose: Purpose, data: Option<MegaData>, out: &mut impl Outside) {
        self.with(out, |stage, player| {
            let Some(data) = data else {
                return stage.ask(Request::Tell(Told::SmartShuffleNeedsTierlist));
            };
            stage.core.smart = data;
            stage.core.explanations.forget();
            match purpose {
                Purpose::Refresh => {}
                Purpose::TurnOn => {
                    let (queue, ()) =
                        stage.with_queue(|queue, shuffler| queue.smart_shuffle_on(shuffler.smart, shuffler.random));
                    stage.set_queue(player, &queue);
                    stage.change(player, ActionKind::ToggleShuffleState, Json::Bool(false));
                    stage.change(player, ActionKind::ToggleTierShuffleState, Json::Bool(true));
                    stage.ask(Request::Tell(Told::SmartShuffleOn));
                }
                // The mode may have been switched off while the weights were read.
                Purpose::Reorder if stage.core.model.shuffle_mode() != ShuffleMode::Smart => {}
                Purpose::Reorder => {
                    let not_now: HashSet<String> = stage.core.steering.not_now.iter().cloned().collect();
                    let (queue, is_ordered) = stage
                        .with_queue(|queue, shuffler| queue.reorder_rest(shuffler.smart, &not_now, shuffler.random));
                    if is_ordered {
                        stage.set_queue(player, &queue);
                    }
                }
            }
        });
    }

    /// What the user steers Smart Shuffle by this session.
    pub fn steering(&self) -> &Steering {
        &self.core.steering
    }

    /// Steers Smart Shuffle; while it is on, what has not played yet is ordered again and the song
    /// goes on playing.
    pub fn steer(&mut self, act: Steer, out: &mut impl Outside) {
        if act == Steer::Mode(Some(Mode::Flow)) {
            self.core.requests.push(Request::AnalyseEnergy);
        }
        self.core.steering.steer(act);
        self.smart_settings_changed(out);
    }

    /// Smart Shuffle's settings have changed: the same as after steering.
    pub fn smart_settings_changed(&mut self, out: &mut impl Outside) {
        if self.core.model.shuffle_mode() == ShuffleMode::Smart {
            self.with(out, |stage, _| stage.ask_smart_data(Purpose::Reorder));
        }
    }

    /// A duel was played: its result counts from the next queue on.
    pub fn duels_changed(&mut self, out: &mut impl Outside) {
        if self.core.model.shuffle_mode() == ShuffleMode::Smart {
            self.with(out, |stage, _| stage.ask_smart_data(Purpose::Refresh));
        }
    }

    /// The intensity and the options Smart Shuffle runs by now: the smart lists and the mix are made
    /// by the same.
    pub fn smart_settings(&self) -> (f64, Options) {
        let Core { steering, model, .. } = &self.core;
        (steering.intensity(model), steering.options(model))
    }

    /// Why a song plays where it does; asks for it when it is not known yet.
    pub fn explain(&mut self, song: &str, out: &impl Outside) -> Explained<'_> {
        self.core.explanations.of(song, out.now())
    }

    /// Answers [`Request::Explain`]; with nothing when the core has failed.
    pub fn explained(&mut self, question: Question, explanations: Vec<Explanation>) {
        self.core.explanations.answered(question, explanations);
    }

    /// Changes the model from outside of playback; the engine follows it.
    pub fn with_model<R>(&mut self, f: impl FnOnce(&mut Model) -> R, out: &mut impl Outside) -> R {
        self.with(out, |stage, player| {
            let result = f(&mut stage.core.model);
            stage.follow(player);
            result
        })
    }

    /// Off, the queue, the song; or the mode given.
    pub fn toggle_repeat(&mut self, to: Option<Repeat>, out: &mut impl Outside) {
        let to = to.unwrap_or(match self.core.model.repeat() {
            Repeat::Off => Repeat::All,
            Repeat::All => Repeat::One,
            Repeat::One => Repeat::Off,
        });
        let name = match to {
            Repeat::Off => "false",
            Repeat::All => "repeat",
            Repeat::One => "repeat-1",
        };
        self.with(out, |stage, player| {
            stage.change(player, ActionKind::UpdateIsRepeatingState, Json::String(name.to_owned()));
        });
    }

    // ----- how it sounds -------------------------------------------------------------------------

    /// The slider's place, 0 to 100; at 0 the sound is off.
    pub fn set_volume(&mut self, percent: f64, out: &mut impl Outside) {
        self.with(out, |stage, player| {
            let saved = stage.core.model.local_storage().get("playback").and_then(|p| p.get("volume"));
            if let Some(Json::Object(volume)) = saved {
                let mut volume = volume.clone();
                volume.insert("value", Json::Number(percent));
                stage.save(player, "playback", "volume", Json::Object(volume));
            }
            stage.change(player, ActionKind::UpdateVolumeValue, Json::Number(percent));
        });
    }

    /// Turns the sound off or on; `None` turns it over.
    pub fn mute(&mut self, off: Option<bool>, out: &mut impl Outside) {
        let was_off = self.core.model.volume().1;
        let off = off.unwrap_or(!was_off);
        if off != was_off {
            self.with(out, |stage, player| stage.change(player, ActionKind::UpdateMutedState, Json::Bool(off)));
        }
    }

    pub fn set_equalizer(&mut self, gains: &[f64; 10], out: &mut impl Outside) {
        self.with(out, |stage, player| {
            let mut saved = stage.core.model.local_storage().clone();
            if let Json::Object(slices) = &mut saved {
                slices.insert("equalizerPreset", equalizer::to_json(gains));
            }
            stage.change(player, ActionKind::UpdateLocalStorage, saved);
        });
    }

    /// The panel sets the sound: the playing version's while one plays, or else its own.
    pub fn set_sound(&mut self, change: Change, out: &mut impl Outside) {
        self.with(out, |stage, player| {
            if stage.core.sound.set(change) {
                stage.save_sound();
            }
            stage.apply_sound(player);
        });
    }

    /// How the panel shows the speed.
    pub fn set_sound_unit(&mut self, unit: Unit, out: &mut impl Outside) {
        self.core.sound.unit = unit;
        self.with(out, |stage, _| stage.save_sound());
    }

    /// The playback speed of the settings page: what is heard follows it with the pitch kept.
    pub fn set_playback_rate(&mut self, rate: f64, out: &mut impl Outside) {
        self.with(out, |stage, player| {
            stage.save(player, "playback", "playbackRate", Json::Number(rate));
            if stage.core.sound.set_playback_rate(rate) {
                stage.save_sound();
            }
            stage.apply_sound(player);
        });
    }

    /// Switches a song to a sound, or back to the original with `None`; heard at once if it plays.
    pub fn switch_sound(&mut self, song: &str, sound: Option<Sound>, out: &mut impl Outside) {
        self.with(out, |stage, player| {
            // A version keeps its own sound.
            let is_version = stage.core.model.song().get("version").is_some_and(Json::is_truthy);
            let playing = (!is_version).then_some(stage.core.model.song_id());
            stage.core.sound.switch(song, sound, playing);
            stage.apply_sound(player);
        });
    }

    /// The sounds the library's songs were switched to, read at the start.
    pub fn set_switched_sounds(&mut self, sounds: HashMap<String, Sound>) {
        self.core.sound.set_all_own(sounds);
    }

    /// The version has been removed. One that plays is heard with its sound to the end.
    pub fn version_removed(&mut self, version: i64) {
        if self.core.sound.playing().is_some_and(|playing| playing.owner == Owner::Version(version)) {
            self.core.sound.nothing_plays();
        }
    }

    /// The change of the playing version has been saved.
    pub fn version_saved(&mut self) {
        self.core.sound.playing_saved();
    }
}
