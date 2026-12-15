//! The application model: the part of the web view's state reducer (`other/appReducer.tsx`) that is
//! not its view (docs/gpui/04-logic-to-rust.md, L1). It holds the theme, the user data, the player,
//! the playing song, the saved slices and the battery, and changes only through [`Model::apply`],
//! which does what the reducer does with the same action, quirks included:
//!
//! - `??` takes `null` and a missing value alike, `typeof x === 'object'` takes `null` as an object;
//! - `UPDATE_VOLUME_VALUE` changes the player's volume and not the saved one;
//! - `UP_NEXT_SONG_DATA_CHANGE` replaces the playing song's data, not the next one's;
//! - `CURRENT_SONG_DATA_CHANGE` without data throws, and the state stays as it was.
//!
//! The state is kept as JavaScript values ([`Json`]), so that what it saves is the text the view
//! saves. What the reducer keeps for the view alone (dialogs, menus, notifications, navigation, the
//! page background, selections) is left to the views.

use thiserror::Error;

use crate::json::{self, Json, Object};
use crate::queue::{PlayQueue, ShuffleMode, song_after};
use crate::view_state::{Repeat, SLICES, ViewState};

/// `USER_DATA_TEMPLATE` of 3.0.5, the user data the reducer starts with until the shell's arrive.
pub const USER_DATA_TEMPLATE_TEXT: &str = r#"{"language":"en","theme":{"isDarkMode":false,"useSystemTheme":true},"musicFolders":[],"preferences":{"autoLaunchApp":false,"isMiniPlayerAlwaysOnTop":false,"hideWindowOnClose":false,"openWindowAsHiddenOnSystemStart":false,"openWindowMaximizedOnStart":false,"saveLyricsInLrcFilesForSupportedSongs":false,"enableDiscordRPC":false,"enableObsWidget":false,"saveVerboseLogs":false},"windowPositions":{},"windowDiamensions":{},"windowState":"normal","recentSearches":[]}"#;

/// The reducer's actions that change the model, by the view's names.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActionKind {
    UserDataChange,
    AppThemeChange,
    ToggleReducedMotion,
    ToggleSongIndexing,
    ToggleShowSongRemainingDuration,
    CurrentSongDataChange,
    UpNextSongDataChange,
    CurrentSongPlaybackState,
    UpdatePlayerType,
    UpdateSongPosition,
    UpdateIsRepeatingState,
    ToggleIsFavoriteState,
    ToggleShuffleState,
    ToggleTierShuffleState,
    UpdateVolume,
    UpdateVolumeValue,
    UpdateMutedState,
    UpdateQueue,
    PlayerWaitingStatus,
    UpdateLocalStorage,
    UpdateLocalStoragePreferences,
    UpdateBatteryPowerState,
    /// In the view's action type, with no case in the reducer: they change nothing.
    StartPlayStateChange,
    UpdateQueueCurrentSongIndex,
}

impl ActionKind {
    const NAMES: [(&'static str, ActionKind); 24] = [
        ("USER_DATA_CHANGE", ActionKind::UserDataChange),
        ("APP_THEME_CHANGE", ActionKind::AppThemeChange),
        ("TOGGLE_REDUCED_MOTION", ActionKind::ToggleReducedMotion),
        ("TOGGLE_SONG_INDEXING", ActionKind::ToggleSongIndexing),
        ("TOGGLE_SHOW_SONG_REMAINING_DURATION", ActionKind::ToggleShowSongRemainingDuration),
        ("CURRENT_SONG_DATA_CHANGE", ActionKind::CurrentSongDataChange),
        ("UP_NEXT_SONG_DATA_CHANGE", ActionKind::UpNextSongDataChange),
        ("CURRENT_SONG_PLAYBACK_STATE", ActionKind::CurrentSongPlaybackState),
        ("UPDATE_PLAYER_TYPE", ActionKind::UpdatePlayerType),
        ("UPDATE_SONG_POSITION", ActionKind::UpdateSongPosition),
        ("UPDATE_IS_REPEATING_STATE", ActionKind::UpdateIsRepeatingState),
        ("TOGGLE_IS_FAVORITE_STATE", ActionKind::ToggleIsFavoriteState),
        ("TOGGLE_SHUFFLE_STATE", ActionKind::ToggleShuffleState),
        ("TOGGLE_TIER_SHUFFLE_STATE", ActionKind::ToggleTierShuffleState),
        ("UPDATE_VOLUME", ActionKind::UpdateVolume),
        ("UPDATE_VOLUME_VALUE", ActionKind::UpdateVolumeValue),
        ("UPDATE_MUTED_STATE", ActionKind::UpdateMutedState),
        ("UPDATE_QUEUE", ActionKind::UpdateQueue),
        ("PLAYER_WAITING_STATUS", ActionKind::PlayerWaitingStatus),
        ("UPDATE_LOCAL_STORAGE", ActionKind::UpdateLocalStorage),
        ("UPDATE_LOCAL_STORAGE_PREFERENCES", ActionKind::UpdateLocalStoragePreferences),
        ("UPDATE_BATTERY_POWER_STATE", ActionKind::UpdateBatteryPowerState),
        ("START_PLAY_STATE_CHANGE", ActionKind::StartPlayStateChange),
        ("UPDATE_QUEUE_CURRENT_SONG_INDEX", ActionKind::UpdateQueueCurrentSongIndex),
    ];

    /// The kind the view's `type` names; `None` for the view's own actions.
    pub fn from_name(name: &str) -> Option<Self> {
        Self::NAMES.iter().find(|(n, _)| *n == name).map(|(_, kind)| *kind)
    }

    pub fn name(self) -> &'static str {
        Self::NAMES.iter().find(|(_, kind)| *kind == self).map(|(n, _)| *n).expect("every kind is named")
    }
}

/// An action: its kind and its data, `None` where the view leaves `data` out.
#[derive(Debug, Clone, PartialEq)]
pub struct Action {
    pub kind: ActionKind,
    pub data: Option<Json>,
}

impl Action {
    pub fn new(kind: ActionKind, data: impl Into<Option<Json>>) -> Self {
        Self { kind, data: data.into() }
    }

    fn data(&self) -> Json {
        self.data.clone().unwrap_or(Json::Undefined)
    }
}

/// What an action asks of the shell besides the state.
#[derive(Debug, Clone, PartialEq)]
pub enum Effect {
    /// `window.api.windowControls.changePlayerType(type)`: every player type but the full one.
    ChangePlayerType(Json),
}

#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum ModelError {
    /// Where the reducer throws (reading a property of `undefined` or `null`); nothing changed.
    #[error("the view's reducer throws on {0}")]
    Throws(&'static str),
}

/// The model's state.
#[derive(Debug, Clone, PartialEq)]
pub struct Model {
    is_dark_mode: Json,
    player_type: Json,
    player: Json,
    user_data: Json,
    current_song_data: Json,
    local_storage: Json,
    is_on_battery_power: Json,
}

/// `value[key]` as JavaScript reads it; reading from `undefined` or `null` throws.
fn prop(value: &Json, key: &str, what: &'static str) -> Result<Json, ModelError> {
    match value {
        Json::Undefined | Json::Null => Err(ModelError::Throws(what)),
        Json::Object(object) => Ok(object.get(key).cloned().unwrap_or(Json::Undefined)),
        Json::Array(items) if key == "length" => Ok(Json::Number(items.len() as f64)),
        Json::Array(items) => {
            Ok(key.parse::<usize>().ok().and_then(|i| items.get(i)).cloned().unwrap_or(Json::Undefined))
        }
        _ => Ok(Json::Undefined),
    }
}

/// `{ ...value }`.
fn spread(value: &Json) -> Object {
    match value {
        Json::Object(object) => object.clone(),
        Json::Array(items) => items.iter().enumerate().map(|(i, v)| (i.to_string(), v.clone())).collect(),
        Json::String(text) => {
            text.chars().enumerate().map(|(i, c)| (i.to_string(), Json::String(c.to_string()))).collect()
        }
        _ => Object::new(),
    }
}

/// `{ ...value, [key]: new }`.
fn with(value: &Json, key: &str, new: Json) -> Json {
    let mut object = spread(value);
    object.insert(key, new);
    Json::Object(object)
}

/// `a ?? b`.
fn or(a: Json, b: impl FnOnce() -> Json) -> Json {
    if a.is_nullish() { b() } else { a }
}

/// `a ?? b` where reading `b` may throw: it is read only when `a` is nullish.
fn or_try(a: Json, b: impl FnOnce() -> Result<Json, ModelError>) -> Result<Json, ModelError> {
    if a.is_nullish() { b() } else { Ok(a) }
}

/// `typeof value === 'object'`.
fn is_object(value: &Json) -> bool {
    matches!(value, Json::Null | Json::Array(_) | Json::Object(_))
}

impl Model {
    /// `DEFAULT_REDUCER_DATA` over the saved store: the player takes its volume, repeat, shuffle
    /// and rate from it; the tier shuffle starts off and the view's start turns it back on.
    pub fn new(local_storage: Json) -> Self {
        let playback = local_storage.get("playback").cloned().unwrap_or(Json::Undefined);
        let from_playback = |key| prop(&playback, key, "playback").unwrap_or(Json::Undefined);
        let player: Object = [
            ("isCurrentSongPlaying", Json::Bool(false)),
            ("volume", from_playback("volume")),
            ("isRepeating", from_playback("isRepeating")),
            ("isShuffling", from_playback("isShuffling")),
            ("isTierShuffling", Json::Bool(false)),
            ("songPosition", Json::Number(0.0)),
            ("isPlayerStalled", Json::Bool(false)),
            ("playbackRate", from_playback("playbackRate")),
        ]
        .into_iter()
        .map(|(k, v)| (k.to_owned(), v))
        .collect();
        Self {
            is_dark_mode: Json::Bool(false),
            player_type: Json::String("normal".to_owned()),
            player: Json::Object(player),
            user_data: json::parse(USER_DATA_TEMPLATE_TEXT).expect("the template is JSON"),
            current_song_data: Json::Object(Object::new()),
            local_storage,
            is_on_battery_power: Json::Bool(false),
        }
    }

    /// The model over the view's saved slices.
    pub fn from_view_state(state: &ViewState) -> Self {
        let storage: Object =
            SLICES.iter().map(|name| ((*name).to_owned(), state.slice(name).expect("a slice").clone())).collect();
        Self::new(Json::Object(storage))
    }

    /// The model as one object, in the order the oracle writes it.
    pub fn to_json(&self) -> Json {
        let fields: Object = [
            ("isDarkMode", &self.is_dark_mode),
            ("playerType", &self.player_type),
            ("player", &self.player),
            ("userData", &self.user_data),
            ("currentSongData", &self.current_song_data),
            ("localStorage", &self.local_storage),
            ("isOnBatteryPower", &self.is_on_battery_power),
        ]
        .into_iter()
        .map(|(k, v)| (k.to_owned(), v.clone()))
        .collect();
        Json::Object(fields)
    }

    pub fn local_storage(&self) -> &Json {
        &self.local_storage
    }

    pub fn player(&self) -> &Json {
        &self.player
    }

    pub fn user_data(&self) -> &Json {
        &self.user_data
    }

    pub fn is_dark_mode(&self) -> bool {
        self.is_dark_mode.is_truthy()
    }

    /// The data of the song in the player; an empty object when there is none.
    pub fn song(&self) -> &Json {
        &self.current_song_data
    }

    /// The id of the song in the player, empty when there is none.
    pub fn song_id(&self) -> &str {
        self.current_song_data.get("songId").and_then(Json::as_str).unwrap_or("")
    }

    pub fn repeat(&self) -> Repeat {
        match self.player.get("isRepeating").and_then(Json::as_str) {
            Some("repeat") => Repeat::All,
            Some("repeat-1") => Repeat::One,
            _ => Repeat::Off,
        }
    }

    pub fn shuffle_mode(&self) -> ShuffleMode {
        let is_on = |key| self.player.get(key).is_some_and(Json::is_truthy);
        if is_on("isTierShuffling") {
            ShuffleMode::Smart
        } else if is_on("isShuffling") {
            ShuffleMode::Random
        } else {
            ShuffleMode::Off
        }
    }

    /// The volume slider's place, 0 to 100, and whether the sound is off.
    pub fn volume(&self) -> (f64, bool) {
        let volume = self.player.get("volume");
        let value = volume.and_then(|v| v.get("value")).and_then(Json::as_f64).unwrap_or(0.0);
        (value, volume.and_then(|v| v.get("isMuted")).is_some_and(Json::is_truthy))
    }

    /// The speed of playback with the pitch kept; 1 when none is saved.
    pub fn playback_rate(&self) -> f64 {
        let saved = self.local_storage.get("playback").and_then(|playback| playback.get("playbackRate"));
        saved.and_then(Json::as_f64).filter(|rate| *rate != 0.0).unwrap_or(1.0)
    }

    pub fn queue(&self) -> PlayQueue {
        PlayQueue::from_json(self.local_storage.get("queue").unwrap_or(&Json::Null))
    }

    /// The song that follows the one in the player ([`song_after`]); reads the queue where it is.
    pub fn next_song(&self) -> Option<&str> {
        let queue = self.local_storage.get("queue")?;
        let songs = queue.get("queue").and_then(Json::as_array).unwrap_or(&[]);
        let current = queue.get("currentSongIndex").and_then(Json::as_f64).map(|at| at as usize);
        song_after(|at| songs.get(at).and_then(Json::as_str), current, self.song_id(), self.repeat())
    }

    /// `storage.setItem(slice, key, value)` of the view: one field of a saved slice.
    pub fn save(&mut self, slice: &str, key: &str, value: Json) {
        let _ = self.set_saved(slice, key, value);
    }

    /// Adds a text to a saved list, once: to the slice itself, or to the list under a key of it.
    pub fn remember(&mut self, slice: &str, key: Option<&str>, entry: &str) {
        let Ok(saved) = prop(&self.local_storage, slice, "localStorage") else { return };
        let list = match key {
            Some(key) => prop(&saved, key, "localStorage").unwrap_or(Json::Undefined),
            None => saved.clone(),
        };
        let mut items = if let Json::Array(items) = list { items } else { Vec::new() };
        if items.iter().any(|item| item.as_str() == Some(entry)) {
            return;
        }
        items.push(Json::String(entry.to_owned()));
        let list = Json::Array(items);
        let saved = match key {
            Some(key) => with(&saved, key, list),
            None => list,
        };
        self.local_storage = with(&self.local_storage, slice, saved);
    }

    /// The decoder knows the length of a song whose tags did not say it.
    pub fn set_song_duration(&mut self, seconds: f64) {
        self.current_song_data = with(&self.current_song_data, "duration", Json::Number(seconds));
    }

    /// The reducer's step for one action. On an error nothing has changed.
    pub fn apply(&mut self, action: &Action) -> Result<Vec<Effect>, ModelError> {
        let mut next = self.clone();
        let effects = next.step(action)?;
        *self = next;
        Ok(effects)
    }

    /// `localStorage.<slice>.<key> = value`, the slice spread first.
    fn set_saved(&mut self, slice: &str, key: &str, value: Json) -> Result<(), ModelError> {
        let saved = prop(&self.local_storage, slice, "localStorage")?;
        self.local_storage = with(&self.local_storage, slice, with(&saved, key, value));
        Ok(())
    }

    fn set_player(&mut self, key: &str, value: Json) {
        self.player = with(&self.player, key, value);
    }

    fn step(&mut self, action: &Action) -> Result<Vec<Effect>, ModelError> {
        use ActionKind::*;
        let data = action.data();
        let mut effects = Vec::new();
        match action.kind {
            AppThemeChange => {
                let template =
                    || json::parse(USER_DATA_TEMPLATE_TEXT).expect("JSON").get("theme").cloned().expect("a theme");
                let theme = or(data, template);
                self.is_dark_mode = prop(&theme, "isDarkMode", "theme")?;
                self.user_data = with(&self.user_data, "theme", theme);
            }
            UserDataChange => self.user_data = or(data, || self.user_data.clone()),
            ToggleReducedMotion | ToggleSongIndexing | ToggleShowSongRemainingDuration => {
                let key = match action.kind {
                    ToggleReducedMotion => "isReducedMotion",
                    ToggleSongIndexing => "isSongIndexingEnabled",
                    _ => "showSongRemainingTime",
                };
                let preferences = prop(&self.local_storage, "preferences", "localStorage")?;
                let value = or_try(data, || prop(&preferences, key, "preferences"))?;
                self.set_saved("preferences", key, value)?;
            }
            CurrentSongDataChange => {
                let playback = prop(&self.local_storage, "playback", "localStorage")?;
                let current_song = prop(&playback, "currentSong", "playback")?;
                let song_id = or_try(prop(&data, "songId", "the song data")?, || {
                    prop(&self.current_song_data, "songId", "the current song")
                })?;
                let mut song = spread(&current_song);
                song.insert("songId", song_id);
                song.insert("stoppedPosition", Json::Number(0.0));
                if is_object(&data) {
                    self.current_song_data = data;
                }
                self.set_saved("playback", "currentSong", Json::Object(song))?;
            }
            UpNextSongDataChange => self.current_song_data = or(data, || self.current_song_data.clone()),
            CurrentSongPlaybackState => {
                let playing = prop(&self.player, "isCurrentSongPlaying", "player")?;
                self.set_player("isCurrentSongPlaying", or(data, || Json::Bool(!playing.is_truthy())));
            }
            UpdatePlayerType => {
                let kind = or(data, || self.player_type.clone());
                if kind != Json::String("full".to_owned()) {
                    effects.push(Effect::ChangePlayerType(kind.clone()));
                }
                self.player_type = kind;
            }
            UpdateSongPosition => {
                let position = prop(&self.player, "songPosition", "player")?;
                self.set_player("songPosition", or(data, || position));
            }
            UpdateIsRepeatingState | ToggleShuffleState | ToggleTierShuffleState | UpdateVolume => {
                let key = match action.kind {
                    UpdateIsRepeatingState => "isRepeating",
                    ToggleShuffleState => "isShuffling",
                    ToggleTierShuffleState => "isTierShuffling",
                    _ => "volume",
                };
                let current = prop(&self.player, key, "player")?;
                let value = match action.kind {
                    ToggleShuffleState | ToggleTierShuffleState => or(data, || Json::Bool(!current.is_truthy())),
                    _ => or(data, || current),
                };
                self.set_player(key, value.clone());
                self.set_saved("playback", key, value)?;
            }
            ToggleIsFavoriteState => {
                let value = or_try(data, || {
                    Ok(Json::Bool(!prop(&self.current_song_data, "isAFavorite", "the current song")?.is_truthy()))
                })?;
                self.current_song_data = with(&self.current_song_data, "isAFavorite", value);
            }
            UpdateVolumeValue => {
                let value = or_try(data, || prop(&prop(&self.player, "volume", "player")?, "value", "the volume"))?;
                let muted = matches!(value, Json::Number(n) if n == 0.0);
                let volume: Object =
                    [("value".to_owned(), value), ("isMuted".to_owned(), Json::Bool(muted))].into_iter().collect();
                self.set_player("volume", Json::Object(volume));
            }
            UpdateMutedState => {
                let volume = prop(&self.player, "volume", "player")?;
                let muted = or_try(data, || prop(&volume, "isMuted", "the volume"))?;
                let playback = prop(&self.local_storage, "playback", "localStorage")?;
                let saved = prop(&playback, "volume", "playback")?;
                self.set_player("volume", with(&volume, "isMuted", muted.clone()));
                self.set_saved("playback", "volume", with(&saved, "isMuted", muted))?;
            }
            UpdateQueue => {
                let queue = or_try(data, || prop(&self.local_storage, "queue", "localStorage"))?;
                self.local_storage = with(&self.local_storage, "queue", queue);
            }
            PlayerWaitingStatus => {
                let stalled = prop(&self.player, "isPlayerStalled", "player")?;
                self.set_player("isPlayerStalled", or(data, || stalled));
            }
            UpdateLocalStorage => {
                if is_object(&data) {
                    self.local_storage = data;
                }
            }
            UpdateLocalStoragePreferences => {
                let preferences =
                    if is_object(&data) { data } else { prop(&self.local_storage, "preferences", "localStorage")? };
                self.local_storage = with(&self.local_storage, "preferences", preferences);
            }
            UpdateBatteryPowerState => self.is_on_battery_power = or(data, || self.is_on_battery_power.clone()),
            StartPlayStateChange | UpdateQueueCurrentSongIndex => {}
        }
        Ok(effects)
    }
}
