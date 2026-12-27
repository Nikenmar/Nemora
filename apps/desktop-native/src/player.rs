//! The player behind the window: `nemora_shell::music` over the profile, what the player bar shows
//! of it, and what its controls ask of it.
//!
//! The controls do what the web view's do (`SongControlsAndSeekbarContainer.tsx`,
//! `CurrentlyPlayingSongInfoContainer.tsx`, `SongsPage.tsx`); how the player answers is
//! `nemora_app::playback`.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use async_channel::{Receiver, Sender};
use gpui_kit::{AppContext, Task};
use nemora_app::cloud::Cloud;
use nemora_app::for_you::Question;
use nemora_app::json::{self, Json};
use nemora_app::model::{Action, ActionKind};
use nemora_app::notices::Message;
use nemora_app::playback::{Outside, Playback, Request, Skip, Told};
use nemora_app::queue::{Place as QueuePlace, PlayQueue, ShuffleMode, Update};
use nemora_app::smart_shuffle::{INTENSITY, Steer, Steering};
use nemora_app::sound::{Change, SoundBoard, Unit};
use nemora_app::version_menu::Act;
use nemora_app::view_state::Repeat;
use nemora_core::library::SongRow;
use nemora_core::shuffle::{Explanation, Options};
use nemora_core::smartlists::{Mix, SmartList};
use nemora_core::tastemap::TasteMap;
use nemora_core::window_geometry::Rect;
use nemora_shell::Host;
use nemora_shell::agent::{self, Door};
use nemora_shell::app::App;
use nemora_shell::energy::EnergyJob;
use nemora_shell::foryou;
use nemora_shell::lyrics_library::{LyricsIndex, LyricsJob, refresh_index};
use nemora_shell::music::{Errand, Keys, Music, OpenEngine, Shared, Step};
use nemora_shell::native::Native;
use nemora_shell::tastemap::{self, TasteMapCache};
use nemora_shell::view::local_path_from_asset_url;
use serde::Deserialize;

use crate::data::{self, Library, LyricsTiming, NowPlaying, Preferences};
use crate::games::voice::{self, OpenVoice};
use crate::pins::Pinned;
use crate::settings::Settings;
use crate::sound_file::SoundFile;

mod games;
mod lyrics;
mod settings;

pub use games::Dealt;
pub use lyrics::{Change as LyricsChange, Look as LyricsLook};

/// The bar is drawn again when the song has moved on by this much, as the view's slider reads the
/// position (`SeekBarSlider.tsx`), in milliseconds.
const POSITION_STEP: i64 = 500;

/// What the player bar shows.
#[derive(Debug, Clone, PartialEq)]
pub struct Bar {
    pub song: Option<NowPlaying>,
    /// The row that plays after it, when that is another one.
    pub next: Option<String>,
    pub is_playing: bool,
    /// Waiting for the song to load: play does nothing meanwhile.
    pub is_stalled: bool,
    pub is_liked: bool,
    /// A song of the library, which can be a favourite; a file opened from outside cannot.
    pub is_known: bool,
    pub repeat: Repeat,
    pub is_shuffling: bool,
    pub is_smart: bool,
    /// What this session steers Smart Shuffle by.
    pub steering: Steering,
    /// How strongly Smart Shuffle leans to the user's taste, and by what.
    pub weighs: (f64, Options),
    pub queue: Arc<PlayQueue>,
    pub is_muted: bool,
    /// 0 to 100.
    pub volume: f64,
    /// The speed of everything that plays, 1 as it is.
    pub rate: f64,
    /// Every sound there is: what is heard now, and the songs' own.
    pub sound: SoundBoard,
    pub preferences: Preferences,
    pub lyrics_timing: LyricsTiming,
    /// All of the saved settings, for the page that changes them.
    pub settings: Arc<Settings>,
}

impl Bar {
    /// The bar over a profile that is only read: the saved song and controls, paused.
    pub fn saved(library: &Library) -> Self {
        let playback = &library.playback;
        Self {
            song: library.now_playing.clone(),
            next: None,
            is_playing: false,
            is_stalled: false,
            is_liked: false,
            is_known: true,
            repeat: playback.repeat,
            is_shuffling: playback.shuffling,
            is_smart: playback.tier_shuffling,
            steering: library.steering.clone(),
            weighs: (INTENSITY, Options::default()),
            queue: library.queue.clone(),
            is_muted: playback.muted,
            volume: playback.volume,
            rate: playback.rate,
            sound: SoundBoard::default(),
            preferences: library.preferences,
            lyrics_timing: library.lyrics_timing,
            settings: library.settings.clone(),
        }
    }

    /// `queue` and `settings` are the player's, made out already.
    fn of(playback: &Playback, queue: Arc<PlayQueue>, settings: Arc<Settings>, now: f64) -> Self {
        let model = playback.model();
        let saved = |slice| model.local_storage().get(slice);
        let is_on = |object: &Json, key| object.get(key).is_some_and(Json::is_truthy);
        let mode = model.shuffle_mode();
        let (volume, is_muted) = model.volume();
        Self {
            song: song_of(model.song(), playback.player().position(now)),
            next: model.next_song().filter(|next| *next != model.song_id()).map(str::to_owned),
            is_playing: is_on(model.player(), "isCurrentSongPlaying"),
            is_stalled: is_on(model.player(), "isPlayerStalled"),
            is_liked: is_on(model.song(), "isAFavorite"),
            is_known: is_on(model.song(), "isKnownSource"),
            repeat: model.repeat(),
            is_shuffling: mode == ShuffleMode::Random,
            is_smart: mode == ShuffleMode::Smart,
            steering: playback.steering().clone(),
            weighs: (playback.steering().intensity(model), playback.steering().options(model)),
            queue,
            is_muted,
            volume,
            rate: model.playback_rate(),
            sound: playback.sound().clone(),
            preferences: saved("preferences").map(Preferences::of).unwrap_or_default(),
            lyrics_timing: saved(LyricsTiming::SLICE).map(LyricsTiming::of).unwrap_or_default(),
            settings,
        }
    }

    /// What a file with the sound heard now is named after; none for the original.
    pub fn sound_name(&self) -> Option<String> {
        self.sound.tag().or_else(|| self.sound.playing().map(|playing| playing.name.clone()))
    }

    /// Whether the user is told why Smart Shuffle plays a song.
    pub fn shows_reasons(&self) -> bool {
        self.is_smart && !self.preferences.hides_reasons
    }

    /// Whether the bar would be drawn differently from `shown`; the position counts by steps.
    fn differs(&self, shown: &Self) -> bool {
        let (Some(song), Some(old)) = (&self.song, &shown.song) else { return self != shown };
        let position_ms = old.position_ms;
        (song.position_ms - position_ms).abs() >= POSITION_STEP
            || Self { song: Some(NowPlaying { position_ms, ..song.clone() }), ..self.clone() } != *shown
    }
}

/// The player's song, or `None` before there is one (its data is an empty object then).
fn song_of(song: &Json, position: f64) -> Option<NowPlaying> {
    let text = |value: &Json, key: &str| value.get(key).and_then(Json::as_str).map(str::to_owned);
    let title = text(song, "title").filter(|title| !title.is_empty())?;
    let artists = song.get("artists").and_then(Json::as_array).unwrap_or_default();
    let length = song.get("duration").and_then(Json::as_f64).unwrap_or(0.0);
    Some(NowPlaying {
        id: text(song, "songId").unwrap_or_default(),
        title,
        artists: artists.iter().filter_map(|artist| text(artist, "name")).collect(),
        album: song.get("album").and_then(|album| text(album, "albumId")),
        path: text(song, "path").as_deref().and_then(local_file),
        is_blocked: song.get("isBlacklisted").is_some_and(Json::is_truthy),
        cover: text(song, "artworkPath").as_deref().and_then(local_file),
        position_ms: (position * 1000.0) as i64,
        duration_ms: (length * 1000.0) as i64,
    })
}

/// The file behind the address the view reads it by.
fn local_file(address: &str) -> Option<PathBuf> {
    let address = address.split(['?', '#']).next().unwrap_or(address);
    local_path_from_asset_url(address).map(PathBuf::from)
}

/// What a queue is made from (`queueType`, `queueId`): the Songs page is `songs` without an id.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Source {
    pub kind: &'static str,
    pub id: Option<String>,
}

impl Source {
    pub const SONGS: Self = Self { kind: "songs", id: None };

    pub fn of(kind: &'static str, id: impl Into<String>) -> Self {
        Self { kind, id: Some(id.into()) }
    }
}

/// What a control asks for.
#[derive(Debug, Clone, PartialEq)]
pub enum Press {
    PlayPause,
    Back,
    Next,
    Shuffle,
    SmartShuffle,
    /// Steers Smart Shuffle, which goes on when it is off.
    Steer(Steer),
    Repeat,
    Mute,
    Like,
    /// The slider's place, 0 to 100.
    Volume(f64),
    /// The speed of everything that plays.
    Rate(f64),
    /// The sound heard now is changed: the playing version's, or else the panel's own.
    Sound(Change),
    SoundUnit(Unit),
    /// The place in the song, in seconds.
    Seek(f64),
    /// A song of the list, which becomes the queue.
    Song {
        list: Vec<String>,
        song: String,
        from: Source,
    },
    /// The whole list from its first song, or mixed.
    List {
        list: Vec<String>,
        is_shuffled: bool,
        from: Source,
    },
    /// The song alone, with the queue as it is.
    Play(String),
    /// Songs right after the one that plays.
    PlayNext(Vec<String>),
    AddToQueue(Vec<String>),
    /// The song at this place of the queue.
    GoTo(usize),
    /// Mixes the queue; the song that plays comes first.
    MixQueue,
    /// Takes the song at a place of the queue to another place.
    MoveInQueue {
        song: String,
        from: usize,
        to: usize,
    },
    /// Takes songs out of the queue, by their places.
    RemoveFromQueue(Vec<(usize, String)>),
    ClearQueue,
}

/// What the window hears from the player and the core behind it.
#[derive(Debug, Clone)]
pub enum News {
    Errand(Errand),
    /// The core's word for the user: a code and its data.
    Message(Message),
    Told(Told),
    /// A song cannot be played, and why.
    Unplayable(Option<String>),
    /// These kinds of the core's data have changed.
    Changed(Vec<String>),
    /// Cloud Sync says something else of itself.
    Cloud,
}

/// The song after the one that plays, as the window names it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NextSong {
    pub id: String,
    pub title: String,
    pub artists: Vec<String>,
}

/// A song's file, for the question whether to delete it.
#[derive(Debug, Clone)]
pub struct SongFile {
    /// The row's id.
    pub song: String,
    pub title: String,
    pub path: PathBuf,
}

/// The player of an open profile. It stops, with everything kept, when this is dropped.
pub struct Live {
    /// Shut before the player it asks.
    _door: Option<Door>,
    music: Music<Native>,
    /// After the player, whose last song goes out with the last sync.
    cloud: Option<LastSync>,
    host: Native,
    profile: PathBuf,
    bar: Arc<Mutex<Bar>>,
    place: Arc<Mutex<Place>>,
    changed: Receiver<()>,
    news: Receiver<News>,
    /// Where the news comes from.
    hand: Sender<News>,
    lyrics_index: Arc<LyricsIndex>,
    lyrics_job: Arc<LyricsJob>,
    energy: Arc<EnergyJob>,
    taste_map: Arc<TasteMapCache>,
    is_offline: bool,
    games_voice: OpenVoice,
}

/// Cloud Sync, which sends what is left when it is dropped, unless that takes too long: then it goes
/// with the next start. `leaving` is called first: nobody is to be sent to a Nemora without a window.
struct LastSync {
    cloud: Cloud,
    leaving: Option<Box<dyn FnOnce() + Send>>,
}

impl Drop for LastSync {
    fn drop(&mut self) {
        if let Some(leaving) = self.leaving.take() {
            leaving();
        }
        self.cloud.finish(Duration::from_secs(5));
    }
}

/// Where the song was at a moment, and how fast it went on.
#[derive(Debug, Clone, Copy)]
struct Place {
    at: Instant,
    /// In seconds of the song.
    position: f64,
    /// Seconds of the song in a second; 0 at rest.
    pace: f64,
}

impl Live {
    /// Opens the profile for writing and goes on from where it stopped.
    pub fn open(profile: &Path, engine: OpenEngine) -> Result<Self, String> {
        Self::open_with(profile, engine, None, false)
    }

    /// The same, playing the file at `opening` instead of going on (a file opened with Nemora). The
    /// installed Nemora (`is_installed`) answers AI agents under the pipe's usual name.
    pub fn open_with(
        profile: &Path,
        engine: OpenEngine,
        opening: Option<String>,
        is_installed: bool,
    ) -> Result<Self, String> {
        // Windows opens the cover of its media controls only by a whole path with its own slashes.
        let profile = std::path::absolute(profile).map_err(|e| format!("the profile's path: {e}"))?;
        let app = App::open(&profile).map_err(|e| format!("open the profile: {e}"))?;
        let (hand, news) = async_channel::unbounded();
        let messages = hand.clone();
        let host = Native::new(app, move |name, payload| {
            let news = match name {
                "nemora://message" => payload["code"].as_str().map(|code| {
                    News::Message(Message { code: code.to_owned(), data: payload["data"].as_object().cloned() })
                }),
                "nemora://data-updated" => Vec::deserialize(&payload).ok().map(News::Changed),
                nemora_shell::cloud::TOLD => Some(News::Cloud),
                _ => None,
            };
            if let Some(news) = news {
                let _ = messages.try_send(news);
            }
        });
        let bar = Arc::new(Mutex::new(Bar::saved(&Library::empty())));
        // One wake-up waiting is enough: whoever takes it reads the bar as it is then.
        let (wake, changed) = async_channel::bounded(1);
        let place = Arc::new(Mutex::new(Place { at: Instant::now(), position: 0.0, pace: 0.0 }));
        let watch = watch(Arc::clone(&bar), Arc::clone(&place), wake, hand.clone());
        let shared = Shared::default();
        let (taste_map, energy) = (Arc::clone(&shared.taste_map), Arc::clone(&shared.energy));
        let music = Music::start(host.clone(), shared, engine, opening, Box::new(watch))?;
        // The pipe's usual name is the installed Nemora's, and agents sent there would change a
        // copy of the profile. So any other run answers them only under a name given to it.
        let door = if is_installed || std::env::var_os(agent::PIPE_ENV).is_some() {
            Door::open(host.clone(), music.agents())?
        } else {
            None
        };
        let lyrics_index = Arc::default();
        Ok(Self {
            _door: door,
            music,
            cloud: None,
            host,
            profile,
            bar,
            place,
            changed,
            news,
            hand,
            lyrics_index,
            lyrics_job: Arc::default(),
            energy,
            taste_map,
            is_offline: false,
            games_voice: voice::device(),
        })
    }

    /// The same, and nothing is asked of the internet.
    pub fn offline(mut self) -> Self {
        self.is_offline = true;
        self
    }

    /// The same, and the library goes to the user's other devices if they have asked for it. The last
    /// time it does is after the window is gone, and `leaving` is called just before.
    pub fn with_cloud(mut self, leaving: impl FnOnce() + Send + 'static) -> Self {
        match nemora_shell::cloud::start(self.host.clone()) {
            Ok(cloud) => self.cloud = Some(LastSync { cloud, leaving: Some(Box::new(leaving)) }),
            Err(error) => log::warn!("{error}"),
        }
        self
    }

    pub fn cloud(&self) -> Option<&Cloud> {
        self.cloud.as_ref().map(|last| &last.cloud)
    }

    /// Whether the storage of Cloud Sync has the file of one of these songs.
    pub fn is_in_cloud(&self, songs: &[String]) -> bool {
        nemora_core::sync::music::is_there(&self.host.app().read(), songs).unwrap_or_default()
    }

    /// Whether anything is asked of the internet.
    pub fn is_offline(&self) -> bool {
        self.is_offline
    }

    /// [`work`](Self::work) that asks the internet, or nothing where that is not done.
    pub fn ask_internet<T: Send + 'static>(
        &self,
        what: &'static str,
        cx: &gpui_kit::App,
        work: impl FnOnce(&Native) -> Result<T, String> + Send + 'static,
    ) -> Option<Task<Result<T, String>>> {
        (!self.is_offline).then(|| self.work(what, cx, work))
    }

    pub fn bar(&self) -> Bar {
        self.bar.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }

    /// The place in the song at this moment, in seconds.
    pub fn position(&self) -> f64 {
        let place = *self.place.lock().unwrap_or_else(PoisonError::into_inner);
        place.position + place.at.elapsed().as_secs_f64() * place.pace
    }

    /// Wakes after the bar has changed; it ends with the player.
    pub fn changed(&self) -> Receiver<()> {
        self.changed.clone()
    }

    /// What the window is told and asked for ([`crate::outside`]); it ends with the player.
    pub fn news(&self) -> Receiver<News> {
        self.news.clone()
    }

    /// The media keys and the taskbar's buttons.
    pub fn keys(&self) -> Keys<Native> {
        self.music.keys()
    }

    /// Whether Windows is dark, for the taskbar's buttons.
    pub fn system_dark(&self, is_dark: bool) {
        self.music.system_dark(is_dark);
    }

    pub fn profile(&self) -> &Path {
        &self.profile
    }

    /// Keeps the theme the user chose, for the next window and the buttons over the taskbar; one that
    /// `follows_windows` is dark as Windows is now.
    pub fn choose_theme(&self, is_dark: bool, follows_windows: bool) {
        let theme = serde_json::json!({ "isDarkMode": is_dark, "useSystemTheme": follows_windows });
        let app = self.host.app();
        if let Err(error) = nemora_shell::commands::user_data_set(app, "theme".to_owned(), theme.clone()) {
            log::warn!("keep the theme: {error}");
        }
        let theme = json::parse(&theme.to_string()).expect("JSON");
        self.music.act(move |playback, desk| {
            let changed =
                playback.with_model(|model| model.apply(&Action::new(ActionKind::AppThemeChange, theme)), desk);
            if let Err(error) = changed {
                log::warn!("the player's theme: {error}");
            }
        });
    }

    /// Keeps the place of a window, for the next time it opens.
    pub fn keep_place(&self, window: &str, rect: Rect) {
        self.keep_in("windowPositions", window, serde_json::json!({ "x": rect.x, "y": rect.y }));
        self.keep_in("windowDiamensions", window, serde_json::json!({ "x": rect.width, "y": rect.height }));
    }

    /// Keeps whether the mini player stays over the other windows.
    pub fn keep_on_top(&self, is_on_top: bool) {
        self.keep_in("preferences", "isMiniPlayerAlwaysOnTop", is_on_top.into());
    }

    /// Keeps one value in an object of the user data.
    fn keep_in(&self, object: &str, key: &str, value: serde_json::Value) {
        let app = self.host.app();
        let kept = nemora_shell::commands::user_data_get(app).and_then(|mut data| {
            let mut object_data = data[object].take();
            object_data[key] = value;
            nemora_shell::commands::user_data_set(app, object.to_owned(), object_data)
        });
        if let Err(error) = kept {
            log::warn!("keep {object}.{key}: {error}");
        }
    }

    /// The playlists pinned to the sidebar, and the ids of those pinned to the top of their page.
    pub fn pinned(&self) -> Result<(Vec<Pinned>, Vec<String>), String> {
        let app = self.host.app();
        data::pinned(&app.read(), &app.covers)
    }

    /// Keeps the playlists pinned to the top of their page, on every device.
    pub fn pin_first(&self, playlists: &[String]) {
        if let Err(error) = self.host.app().write(|db| nemora_core::playlists::pin(db, playlists)) {
            log::warn!("pin playlists: {error}");
        }
    }

    /// Pins a playlist to the sidebar after the others, or unpins it.
    pub fn toggle_pin(&self, playlist: &str) {
        let toggled = self.host.app().write(|db| nemora_app::user_data::toggle_pinned_playlist(db, playlist));
        if let Err(error) = toggled {
            log::warn!("pin a playlist: {error}");
        }
    }

    /// Whether the plays of this session teach Smart Shuffle; none when no session goes on.
    pub fn is_listening(&self) -> Receiver<Option<bool>> {
        self.ask("nemora-session", |host| async move {
            let context = nemora_shell::duels::skip_context(host.app()).await;
            let context = context.map_err(|error| log::warn!("the session: {error}")).ok()?;
            context.current.map(|now| !now.browsing && now.listening != 0.0)
        })
    }

    /// The ids and names of the tierlists, the oldest first.
    pub fn tierlists(&self) -> Vec<(String, String)> {
        let lists = nemora_core::playlists::tierlists(&self.host.app().read()).unwrap_or_else(|error| {
            log::warn!("the tierlists: {error}");
            Vec::new()
        });
        lists.into_iter().map(|(id, doc)| (id, doc["name"].as_str().unwrap_or_default().to_owned())).collect()
    }

    /// Plays the file at this path: the library's own song if it is one, else the file alone, not
    /// recorded (a file opened with Nemora while it runs).
    pub fn open_file(&self, path: String) {
        self.music.act(move |playback, desk| playback.open_file(&path, desk));
    }

    /// Looks through the music folders again; what comes of it is told by messages.
    pub fn rescan(&self) {
        self.host.run("nemora-rescan", |host| async move {
            if let Err(error) = nemora_shell::commands::library_rescan(host.clone(), host.app()).await {
                log::warn!("rescan the library: {error}");
            }
        });
    }

    /// Keeps the panel's change in the version that plays, or in the song switched to a sound.
    pub fn keep_sound(&self) {
        self.music.act(|playback, desk| desk.keep_sound(playback));
    }

    /// Does what an item of the versions' menu does to the row `song`.
    pub fn version(&self, song: String, act: Act) {
        self.music.act(move |playback, desk| {
            if let Some(act) = desk.do_version(playback, &song, act) {
                log::warn!("the window was to do this: {act:?}");
            }
        });
    }

    pub fn rename_version(&self, id: i64, name: String) {
        let _ = self.ask("nemora-version", move |host| async move {
            let renamed = nemora_shell::versions::version_rename(host.clone(), host.app(), id, name).await;
            if let Err(error) = renamed {
                log::warn!("rename a version: {error}");
            }
        });
    }

    /// Why Smart Shuffle plays these songs where it does, as it is steered now; a song the core knows
    /// nothing of is left out.
    pub fn explain(&self, songs: Vec<String>) -> Receiver<HashMap<String, Explanation>> {
        let (answer, asked) = async_channel::bounded(1);
        let host = self.host.clone();
        self.music.act(move |playback, _| {
            let (steering, model) = (playback.steering(), playback.model());
            let (intensity, options) = (Some(steering.intensity(model)), Some(steering.options(model)));
            host.run("nemora-explain", move |host| async move {
                let explained = nemora_shell::duels::shuffle_explain(host.app(), songs, intensity, options).await;
                let explained = explained.unwrap_or_else(|error| {
                    log::warn!("explain the shuffle: {error}");
                    serde_json::Value::Null
                });
                let explained = explained.as_object().into_iter().flatten();
                let known = |(song, said): (&String, _)| Some((song.clone(), Explanation::deserialize(said).ok()?));
                let _ = answer.try_send(explained.filter_map(known).collect());
            });
        });
        asked
    }

    /// Where the user keeps coming back to in this song, in milliseconds, the most visited first.
    pub fn moments(&self, song: String) -> Receiver<Vec<i64>> {
        self.ask("nemora-moments", |host| async move {
            let moments = nemora_shell::guessr::song_moments(host.app(), song).await.unwrap_or_else(|error| {
                log::warn!("a song's moments: {error}");
                Vec::new()
            });
            moments.into_iter().map(|(at, _)| at).collect()
        })
    }

    /// Puts songs in the blacklist or takes them out of it.
    pub fn block(&self, songs: Vec<String>, is_blocked: bool) {
        let app = self.host.app();
        let blocked = nemora_shell::commands::blacklist_songs(self.host.clone(), app, songs.clone(), is_blocked);
        if let Err(error) = blocked {
            return log::warn!("the blacklist: {error}");
        }
        // 3.0.5 leaves the song in the player as it was read, so its menu offered the same again.
        self.music.act(move |playback, desk| {
            let playing = nemora_app::sound::song_of(playback.model().song_id());
            let is_playing =
                !playing.is_empty() && songs.iter().any(|song| nemora_app::sound::song_of(song) == playing);
            if let (true, Json::Object(song)) = (is_playing, playback.model().song()) {
                let mut song = song.clone();
                song.insert("isBlacklisted", Json::Bool(is_blocked));
                playback.update_song(Json::Object(song), desk);
            }
        });
    }

    /// Makes artists favourites or not; `None` turns each of them over.
    pub fn like_artists(&self, artists: Vec<String>, is_liked: Option<bool>) {
        let changed =
            nemora_shell::commands::artists_toggle_like(self.host.clone(), self.host.app(), artists, is_liked);
        if let Err(error) = changed {
            log::warn!("like artists: {error}");
        }
    }

    /// Makes songs favourites or not; `None` turns each of them over.
    pub fn like(&self, songs: Vec<String>, is_liked: Option<bool>) {
        let liked = nemora_shell::commands::favorites_toggle(self.host.clone(), self.host.app(), songs, is_liked);
        let changed = match liked {
            Ok(changed) => changed,
            Err(error) => return log::warn!("like songs: {error}"),
        };
        self.music.act(move |playback, desk| {
            let playing = nemora_app::sound::song_of(playback.model().song_id()).to_owned();
            let is_in = |songs: &[String]| songs.iter().any(|song| nemora_app::sound::song_of(song) == playing);
            if !playing.is_empty() && (is_in(&changed.likes) || is_in(&changed.dislikes)) {
                playback.like(Some(is_in(&changed.likes)), true, desk);
            }
        });
    }

    /// The heart of the playing song as the library has it now: it may have come from another device.
    pub fn follow_heart(&self) {
        let host = self.host.clone();
        self.music.act(move |playback, desk| {
            let playing = nemora_app::sound::song_of(playback.model().song_id()).to_owned();
            if playing.is_empty() {
                return;
            }
            match nemora_core::playlists::favorites(&host.app().read()) {
                Ok(liked) => {
                    let is_liked = liked.contains(&playing);
                    let was_liked = playback.model().song().get("isAFavorite").is_some_and(Json::is_truthy);
                    if is_liked != was_liked {
                        playback.like(Some(is_liked), true, desk);
                    }
                }
                Err(error) => log::warn!("the heart of the playing song: {error}"),
            }
        });
    }

    /// Reads the song's file again, after a change made outside.
    pub fn reparse(&self, path: String) {
        self.host.run("nemora-reparse", |host| async move {
            if let Err(error) = nemora_shell::tags_cmd::song_reparse(host.clone(), host.app(), path).await {
                log::warn!("read a song again: {error}");
            }
        });
    }

    /// Keeps the order of a list (`sortingStates`).
    pub fn keep_sort(&self, list: &'static str, order: String) {
        self.music.act(move |playback, desk| {
            playback.with_model(|model| model.save("sortingStates", list, Json::String(order)), desk);
        });
    }

    /// Adds a text to a list of the saved state: to the slice, or under a key of it.
    pub fn remember(&self, slice: &'static str, key: Option<&'static str>, entry: &str) {
        let entry = entry.to_owned();
        self.music.act(move |playback, desk| {
            playback.with_model(|model| model.remember(slice, key, &entry), desk);
        });
    }

    /// The application behind the player, for reading its library.
    pub fn host(&self) -> &Native {
        &self.host
    }

    /// The song of this row, to be shown as the next one.
    pub fn next_song(&self, song: &str) -> Option<NextSong> {
        let row = self.rows(&[song.to_owned()]).pop()?;
        Some(NextSong { id: song.to_owned(), title: row.title, artists: row.artists })
    }

    /// Tells the OBS widget what the window shows as the next song.
    pub fn show_up_next(&self, song: Option<&NextSong>) {
        let song = song.map(|song| {
            let artists: Vec<_> = song.artists.iter().map(|name| serde_json::json!({ "name": name })).collect();
            let song = serde_json::json!({ "title": song.title, "artists": artists });
            json::parse(&song.to_string()).expect("JSON")
        });
        self.music.show_up_next(song);
    }

    fn rows(&self, songs: &[String]) -> Vec<SongRow> {
        nemora_shell::commands::song_rows(self.host.app(), songs).unwrap_or_else(|error| {
            log::warn!("read songs: {error}");
            Vec::new()
        })
    }

    /// Keeps a setting of `localStorage.preferences`.
    pub fn prefer(&self, key: &'static str, is_on: bool) {
        self.set("preferences", key, Json::Bool(is_on));
    }

    /// Keeps a value of the saved state.
    pub fn set(&self, slice: &'static str, key: &'static str, value: Json) {
        self.music.act(move |playback, desk| playback.with_model(|model| model.save(slice, key, value), desk));
    }

    /// The files of these rows; a song without one on this device is left out.
    pub fn files(&self, songs: &[String]) -> Vec<SongFile> {
        self.rows(songs)
            .into_iter()
            .filter_map(|row| {
                let song = nemora_shell::view::row_view_id(&row);
                Some(SongFile { song, title: row.title, path: row.path?.into() })
            })
            .collect()
    }

    /// Deletes files, for good or into the recycle bin. The song that plays stops when its file is
    /// among them.
    pub fn delete(&self, files: Vec<SongFile>, is_for_good: bool) -> Receiver<Result<(), String>> {
        let keys = self.music.keys();
        self.ask("nemora-delete", move |host| async move {
            let paths = files.iter().map(|file| file.path.to_string_lossy().into_owned()).collect();
            let deleted =
                nemora_shell::commands::songs_delete_files(host.clone(), host.app(), paths, is_for_good).await;
            match deleted {
                Ok(outcome) if outcome.success => {
                    keys.act(move |playback, desk| {
                        if files.iter().any(|file| file.song == playback.model().song_id()) {
                            playback.song_deleted(desk);
                        }
                    });
                    Ok(())
                }
                Ok(outcome) => Err(outcome.message.unwrap_or_else(|| "Some songs could not be deleted.".to_owned())),
                Err(error) => Err(error.to_string()),
            }
        })
    }

    /// Runs a command of the core off the window's thread and answers what came of it.
    pub fn work<T: Send + 'static>(
        &self,
        what: &'static str,
        cx: &gpui_kit::App,
        work: impl FnOnce(&Native) -> Result<T, String> + Send + 'static,
    ) -> Task<Result<T, String>> {
        let host = self.host.clone();
        cx.background_spawn(async move { work(&host).inspect_err(|error| log::warn!("{what}: {error}")) })
    }

    /// The mix of the day: the one kept for it, or a new one.
    pub fn mix_of_day(&self, question: &Question, cx: &gpui_kit::App) -> Task<Result<Mix, String>> {
        let (host, map) = (self.host.clone(), self.taste_map.clone());
        let (today, options) = (question.today().to_owned(), Some(question.options()));
        let (is_fresh, intensity) = (Some(question.fresh()), Some(question.intensity()));
        cx.background_spawn(
            async move { foryou::mix_of_day(host.app(), &map, today, is_fresh, options, intensity).await },
        )
    }

    /// The smart lists that have songs.
    pub fn smart_lists(&self, question: &Question, cx: &gpui_kit::App) -> Task<Result<Vec<SmartList>, String>> {
        let (host, map) = (self.host.clone(), self.taste_map.clone());
        let (options, intensity) = (Some(question.options()), Some(question.intensity()));
        cx.background_spawn(async move { foryou::smart_lists(host.app(), &map, options, intensity).await })
    }

    /// The taste map with what Smart Shuffle weighs the songs at, made ready by `then` on the same
    /// other thread; laid out from nothing when it `is_fresh`.
    pub fn taste_map<T: Send + 'static>(
        &self,
        (intensity, options): (f64, Options),
        is_fresh: bool,
        cx: &gpui_kit::App,
        then: impl FnOnce(TasteMap) -> T + Send + 'static,
    ) -> Task<Result<T, String>> {
        let (host, map) = (self.host.clone(), self.taste_map.clone());
        cx.background_spawn(async move {
            tastemap::taste_map_here(host.app(), &map, &options, intensity, is_fresh).map(then)
        })
    }

    /// Gives an island of the map a name; an empty one gives back its own.
    pub fn name_island(&self, island: usize, name: String, cx: &gpui_kit::App) -> Task<Result<(), String>> {
        let (host, map) = (self.host.clone(), self.taste_map.clone());
        cx.background_spawn(async move { tastemap::taste_map_rename(host.app(), &map, island, name).await })
    }

    /// The way across the map from one song to another; empty when nothing joins them.
    pub fn journey(&self, from: String, to: String, cx: &gpui_kit::App) -> Task<Result<Vec<String>, String>> {
        let map = self.taste_map.clone();
        cx.background_spawn(async move { tastemap::taste_map_journey(&map, from, to, None).await })
    }

    /// Brings what the search reads of the lyrics up to them, in steps on another thread.
    pub fn index_lyrics(&self, cx: &gpui_kit::App) {
        let (host, index) = (self.host.clone(), self.lyrics_index.clone());
        cx.background_spawn(async move { refresh_index(&host, host.app(), &index) }).detach();
    }

    /// Adds music folders and reads the songs in them; answers when that is done.
    pub fn add_folders(&self, paths: Vec<String>) -> Receiver<Result<(), String>> {
        self.ask("nemora-add-folders", |host| async move {
            nemora_shell::commands::folders_add(host.clone(), host.app(), paths).await.map(|_| ())
        })
    }

    /// Runs work of the core on a thread of its own and answers what came of it.
    fn ask<T: Send + 'static, F: Future<Output = T>>(
        &self,
        name: &str,
        work: impl FnOnce(Native) -> F + Send + 'static,
    ) -> Receiver<T> {
        let (answer, asked) = async_channel::bounded(1);
        self.host.run(name, move |host| async move {
            let _ = answer.try_send(work(host).await);
        });
        asked
    }

    /// Writes a song with a sound into a file; answers how many samples went past full scale.
    pub fn write_sound_file(&self, file: SoundFile, path: PathBuf) -> Receiver<Result<u64, String>> {
        self.ask("nemora-sound-file", move |host| async move {
            let SoundFile { song, name, sound, format, .. } = file;
            let sound = sound.map(|sound| nemora_shell::music::version(name, &sound));
            let path = path.to_string_lossy().into_owned();
            let saved =
                nemora_shell::versions::version_render(host.app(), song, sound, format.name().to_owned(), path).await;
            saved.map(|saved| saved.overs).map_err(|error| error.to_string())
        })
    }

    pub fn press(&self, press: Press) {
        // At once: whoever steps through the lyrics steps from here, before the player has answered.
        if let Press::Seek(position) = press {
            let mut place = self.place.lock().unwrap_or_else(PoisonError::into_inner);
            *place = Place { at: Instant::now(), position, ..*place };
        }
        self.music.act(move |playback, desk| do_press(playback, press, desk));
    }
}

fn watch(
    bar: Arc<Mutex<Bar>>,
    place: Arc<Mutex<Place>>,
    wake: Sender<()>,
    hand: Sender<News>,
) -> impl FnMut(&Step) + Send {
    // The queue as the player keeps it, and made out of that: a step seldom changes it.
    let mut kept = Json::Undefined;
    let mut queue = Arc::default();
    let mut settings = Arc::default();
    move |step| {
        let player = step.playback.player();
        let position = player.position(step.now);
        // Over a millisecond: the player answers the same while it is at rest or seeks.
        let pace = (player.position(step.now + 1.0) - position) * 1000.0;
        *place.lock().unwrap_or_else(PoisonError::into_inner) = Place { at: Instant::now(), position, pace };
        for errand in step.errands {
            let _ = hand.try_send(News::Errand(errand.clone()));
        }
        for request in step.requests {
            let news = match request {
                Request::Tell(told) => News::Told(told.clone()),
                Request::Unplayable(why) => News::Unplayable(why.clone()),
                _ => continue,
            };
            let _ = hand.try_send(news);
        }
        let model = step.playback.model();
        let now = model.local_storage().get("queue").unwrap_or(&Json::Null);
        if *now != kept {
            kept = now.clone();
            queue = Arc::new(model.queue());
        }
        Settings::follow(&mut settings, model.local_storage());
        let is_new = Bar::of(step.playback, Arc::clone(&queue), Arc::clone(&settings), step.now);
        let mut shown = bar.lock().unwrap_or_else(PoisonError::into_inner);
        if is_new.differs(&shown) {
            *shown = is_new;
            let _ = wake.try_send(());
        }
    }
}

fn do_press(playback: &mut Playback, press: Press, out: &mut impl Outside) {
    let is_on = |playback: &Playback, mode| playback.model().shuffle_mode() == mode;
    match press {
        Press::PlayPause => playback.toggle(None, out),
        Press::Back => playback.skip_back(out),
        Press::Next => playback.skip_forward(Skip::User, out),
        Press::Shuffle if is_on(playback, ShuffleMode::Random) => {
            playback.update_queue(Update { restore: true, ..Update::default() }, false, out);
        }
        Press::Shuffle => {
            playback.toggle_smart_shuffle(Some(false), out);
            playback.update_queue(Update { shuffle: true, ..Update::default() }, false, out);
        }
        Press::SmartShuffle => playback.toggle_smart_shuffle(None, out),
        Press::Steer(act) => {
            playback.steer(act, out);
            if !is_on(playback, ShuffleMode::Smart) {
                playback.toggle_smart_shuffle(Some(true), out);
            }
        }
        Press::Repeat => playback.toggle_repeat(None, out),
        Press::Mute => {
            let is_muted = playback.model().volume().1;
            playback.mute(Some(!is_muted), out);
        }
        Press::Like => {
            let song = playback.model().song();
            let is_on = |key| song.get(key).is_some_and(Json::is_truthy);
            if is_on("isKnownSource") {
                let is_liked = is_on("isAFavorite");
                playback.like(Some(!is_liked), false, out);
            }
        }
        Press::Volume(percent) => playback.set_volume(percent, out),
        Press::Rate(rate) => playback.set_playback_rate(rate, out),
        Press::Sound(change) => playback.set_sound(change, out),
        Press::SoundUnit(unit) => playback.set_sound_unit(unit, out),
        Press::Seek(seconds) => playback.seek(seconds, out),
        Press::Song { list, song, from } => {
            // A blocked song is not in the list that plays, and cannot be started from it.
            if list.contains(&song) {
                playback.create_queue(list, from.kind, from.id, Some(false), false, out);
                playback.play_song(&song, false, None, out);
            }
        }
        Press::List { list, is_shuffled, from } => {
            playback.create_queue(list, from.kind, from.id, Some(is_shuffled), true, out);
        }
        Press::Play(song) => playback.play_song(&song, false, None, out),
        Press::PlayNext(songs) => playback.play_next(&songs, out),
        Press::AddToQueue(songs) => playback.add_to_queue(&songs, out),
        Press::GoTo(at) => playback.go_to(at, out),
        Press::MixQueue => playback.update_queue(Update { shuffle: true, ..Update::default() }, false, out),
        // The queue may have changed since the window drew it.
        Press::MoveInQueue { song, from, to } => {
            if playback.model().queue().songs.get(from) == Some(&song) {
                playback.move_in_queue(from, to, out);
            }
        }
        Press::RemoveFromQueue(songs) => {
            let queue = playback.model().queue();
            let is_there = |(at, song): &(usize, String)| queue.songs.get(*at) == Some(song);
            let places = songs.into_iter().filter(is_there).map(|(at, _)| at).collect();
            playback.remove_from_queue(&places, out);
        }
        Press::ClearQueue => {
            let update = Update { current: QueuePlace::Nowhere, songs: Some(Vec::new()), ..Update::default() };
            playback.update_queue(update, false, out);
        }
    }
}

/// Whether this folder is the profile of the installed Nemora, which a build under development
/// must never write to (`nemora_shell::profile`).
pub fn is_installed_profile(profile: &Path) -> bool {
    let Some(roaming) = std::env::var_os("APPDATA") else { return false };
    let installed = nemora_shell::profile::profile_dir(Path::new(&roaming), None, false);
    match (profile.canonicalize(), installed.canonicalize()) {
        (Ok(profile), Ok(installed)) => profile.starts_with(installed),
        _ => profile.starts_with(installed),
    }
}
