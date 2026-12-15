//! The player behind the window: `nemora_shell::music` over the profile, what the player bar shows
//! of it, and what its controls ask of it.
//!
//! The controls do what the web view's do (`SongControlsAndSeekbarContainer.tsx`,
//! `CurrentlyPlayingSongInfoContainer.tsx`, `SongsPage.tsx`); how the player answers is
//! `nemora_app::playback`.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};

use async_channel::{Receiver, Sender};
use nemora_app::json::{self, Json};
use nemora_app::model::{Action, ActionKind};
use nemora_app::notices::Message;
use nemora_app::playback::{Outside, Playback, Request, Skip, Told};
use nemora_app::queue::{ShuffleMode, Update};
use nemora_app::smart_shuffle::{Mode, Steer};
use nemora_app::sound::{Change, Playing, Sound, SoundBoard, Unit};
use nemora_app::view_state::Repeat;
use nemora_shell::Host;
use nemora_shell::agent::{self, Door};
use nemora_shell::app::App;
use nemora_shell::music::{Errand, Keys, Music, OpenEngine, Shared, Step};
use nemora_shell::native::Native;
use nemora_shell::view::local_path_from_asset_url;

use crate::data::{Library, NowPlaying};
use crate::sound_file::SoundFile;

/// The bar is drawn again when the song has moved on by this much, as the view's slider reads the
/// position (`SeekBarSlider.tsx`), in milliseconds.
const POSITION_STEP: i64 = 500;

/// How what plays sounds now.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct BarSound {
    pub heard: Sound,
    /// How the panel writes the speed.
    pub unit: Unit,
    /// The name of the sound beside the title; none for the original.
    pub tag: Option<String>,
    /// The version that plays, whose sound is heard instead of the panel's own.
    pub playing: Option<Playing>,
}

impl BarSound {
    fn of(board: &SoundBoard) -> Self {
        Self { heard: *board.heard(), unit: board.unit, tag: board.tag(), playing: board.playing().cloned() }
    }

    /// As the player will answer a change of the panel.
    pub fn change(&mut self, change: Change) {
        self.heard = change.over(self.heard);
        self.tag = self.heard.tag();
        if let Some(playing) = &mut self.playing {
            (playing.sound, playing.is_changed) = (self.heard, true);
        }
    }

    /// What a file with this sound is named after; none for the original.
    pub fn file_name(&self) -> Option<String> {
        self.tag.clone().or_else(|| self.playing.as_ref().map(|playing| playing.name.clone()))
    }
}

/// What the player bar shows.
#[derive(Debug, Clone, PartialEq)]
pub struct Bar {
    pub song: Option<NowPlaying>,
    pub is_playing: bool,
    /// Waiting for the song to load: play does nothing meanwhile.
    pub is_stalled: bool,
    pub is_liked: bool,
    /// A song of the library, which can be a favourite; a file opened from outside cannot.
    pub is_known: bool,
    pub repeat: Repeat,
    pub is_shuffling: bool,
    pub is_smart: bool,
    /// What this session leans Smart Shuffle to, and the tierlist it looks through (its id).
    pub mode: Option<Mode>,
    pub lens: Option<String>,
    pub is_muted: bool,
    /// 0 to 100.
    pub volume: f64,
    /// The speed of everything that plays, 1 as it is.
    pub rate: f64,
    pub sound: BarSound,
}

impl Bar {
    /// The bar over a profile that is only read: the saved song and controls, paused.
    pub fn saved(library: &Library) -> Self {
        let playback = &library.playback;
        Self {
            song: library.now_playing.clone(),
            is_playing: false,
            is_stalled: false,
            is_liked: false,
            is_known: true,
            repeat: playback.repeat,
            is_shuffling: playback.shuffling,
            is_smart: playback.tier_shuffling,
            mode: None,
            lens: None,
            is_muted: playback.muted,
            volume: playback.volume,
            rate: playback.rate,
            sound: BarSound::default(),
        }
    }

    fn of(playback: &Playback, now: f64) -> Self {
        let model = playback.model();
        let is_on = |object: &Json, key| object.get(key).is_some_and(Json::is_truthy);
        let mode = model.shuffle_mode();
        let (volume, is_muted) = model.volume();
        Self {
            song: song_of(model.song(), playback.player().position(now)),
            is_playing: is_on(model.player(), "isCurrentSongPlaying"),
            is_stalled: is_on(model.player(), "isPlayerStalled"),
            is_liked: is_on(model.song(), "isAFavorite"),
            is_known: is_on(model.song(), "isKnownSource"),
            repeat: model.repeat(),
            is_shuffling: mode == ShuffleMode::Random,
            is_smart: mode == ShuffleMode::Smart,
            mode: playback.steering().mode,
            lens: playback.steering().lens.clone(),
            is_muted,
            volume,
            rate: model.playback_rate(),
            sound: BarSound::of(playback.sound()),
        }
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
        cover: text(song, "artworkPath").as_deref().and_then(cover_file),
        position_ms: (position * 1000.0) as i64,
        duration_ms: (length * 1000.0) as i64,
    })
}

/// The cover's file behind the address the view reads it by.
fn cover_file(address: &str) -> Option<PathBuf> {
    let address = address.split(['?', '#']).next().unwrap_or(address);
    local_path_from_asset_url(address).map(PathBuf::from)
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
    },
    /// The whole list from its first song, or mixed.
    List {
        list: Vec<String>,
        is_shuffled: bool,
    },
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
}

/// The player of an open profile. It stops, with everything kept, when this is dropped.
pub struct Live {
    /// Shut before the player it asks.
    _door: Option<Door>,
    music: Music<Native>,
    host: Native,
    profile: PathBuf,
    bar: Arc<Mutex<Bar>>,
    changed: Receiver<()>,
    news: Receiver<News>,
}

impl Live {
    /// Opens the profile for writing and goes on from where it stopped.
    pub fn open(profile: &Path, engine: OpenEngine) -> Result<Self, String> {
        // Windows opens the cover of its media controls only by a whole path with its own slashes.
        let profile = std::path::absolute(profile).map_err(|e| format!("the profile's path: {e}"))?;
        let app = App::open(&profile).map_err(|e| format!("open the profile: {e}"))?;
        let (hand, news) = async_channel::unbounded();
        // The lists of the window do not follow the library yet, so nobody hears of its changes.
        let messages = hand.clone();
        let host = Native::new(app, move |name, payload| {
            if name == "nemora://message"
                && let Some(code) = payload["code"].as_str()
            {
                let data = payload["data"].as_object().cloned();
                let _ = messages.try_send(News::Message(Message { code: code.to_owned(), data }));
            }
        });
        let bar = Arc::new(Mutex::new(Bar::saved(&Library::empty())));
        // One wake-up waiting is enough: whoever takes it reads the bar as it is then.
        let (wake, changed) = async_channel::bounded(1);
        let watch = watch(Arc::clone(&bar), wake, hand);
        let music = Music::start(host.clone(), Shared::default(), engine, None, Box::new(watch))?;
        // The pipe's usual name is the installed Nemora's, and agents sent here by it would change
        // a copy of the profile. So this build answers them only under a name given to it.
        let door = match std::env::var_os(agent::PIPE_ENV) {
            Some(_) => Door::open(host.clone(), music.agents())?,
            None => None,
        };
        Ok(Self { _door: door, music, host, profile, bar, changed, news })
    }

    pub fn bar(&self) -> Bar {
        self.bar.lock().unwrap_or_else(PoisonError::into_inner).clone()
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

    /// Keeps the theme the user chose, for the next window and the buttons over the taskbar.
    pub fn choose_theme(&self, is_dark: bool) {
        let theme = serde_json::json!({ "isDarkMode": is_dark, "useSystemTheme": false });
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

    /// The ids and names of the tierlists, the oldest first.
    pub fn tierlists(&self) -> Vec<(String, String)> {
        let lists = nemora_core::playlists::tierlists(&self.host.app().read()).unwrap_or_else(|error| {
            log::warn!("the tierlists: {error}");
            Vec::new()
        });
        lists.into_iter().map(|(id, doc)| (id, doc["name"].as_str().unwrap_or_default().to_owned())).collect()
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

    /// Answers whether the sound went past full scale since the last ask.
    pub fn clipped(&self) -> Receiver<bool> {
        let (answer, asked) = async_channel::bounded(1);
        self.music.act(move |_, desk| {
            let _ = answer.try_send(desk.take_clipped());
        });
        asked
    }

    /// Writes a song with a sound into a file; answers how many samples went past full scale.
    pub fn write_sound_file(&self, file: SoundFile, path: PathBuf) -> Receiver<Result<u64, String>> {
        let (answer, written) = async_channel::bounded(1);
        self.host.run("nemora-sound-file", move |host| async move {
            let SoundFile { song, name, sound, format, .. } = file;
            let sound = sound.map(|sound| nemora_shell::music::version(name, &sound));
            let path = path.to_string_lossy().into_owned();
            let saved =
                nemora_shell::versions::version_render(host.app(), song, sound, format.name().to_owned(), path).await;
            let _ = answer.try_send(saved.map(|saved| saved.overs).map_err(|error| error.to_string()));
        });
        written
    }

    pub fn press(&self, press: Press) {
        self.music.act(move |playback, desk| do_press(playback, press, desk));
    }
}

fn watch(bar: Arc<Mutex<Bar>>, wake: Sender<()>, hand: Sender<News>) -> impl FnMut(&Step) + Send {
    move |step| {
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
        let is_new = Bar::of(step.playback, step.now);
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
        Press::Song { list, song } => {
            // A blocked song is not in the list that plays, and cannot be started from it.
            if list.contains(&song) {
                playback.create_queue(list, "songs", None, Some(false), false, out);
                playback.play_song(&song, false, None, out);
            }
        }
        Press::List { list, is_shuffled } => {
            playback.create_queue(list, "songs", None, Some(is_shuffled), true, out);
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
