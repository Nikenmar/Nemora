//! The state the web view keeps between sessions (its `LocalStorage` type): ten slices, each saved
//! by the core as the slice's `JSON.stringify` text in the device setting `view.<slice>`
//! (`apps/desktop/src-tauri/src/persist.rs`).
//!
//! A slice is read the way the web view reads it at a start: the text is parsed and every key the
//! defaults have and the text lacks is filled in (`addMissingPropsToAnObject`), at every depth.
//! Keys the defaults do not know are kept where they are, so a slice written by a newer or older
//! build loses nothing. Writing a slice back gives the text the web view would write.
//!
//! The web view also runs its migrations (`localStorageMigrations.ts`) on its own copy, keyed by the
//! version stored beside it in the webview. The core's slices were written after those ran and carry
//! no version, so they are not run here.

use std::sync::OnceLock;

use thiserror::Error;

use crate::json::{self, Json, Object, ParseError};

/// The slices of the view's `LocalStorage`, by its own names, in the order of its defaults.
pub const SLICES: [&str; 10] = [
    "preferences",
    "playback",
    "queue",
    "ignoredSeparateArtists",
    "ignoredSongsWithFeatArtists",
    "ignoredDuplicates",
    "sortingStates",
    "equalizerPreset",
    "lyricsEditorSettings",
    "duels",
];

/// `JSON.stringify(LOCAL_STORAGE_DEFAULT_TEMPLATE)` of 3.0.5 (`other/appReducer.tsx`); the oracle
/// checks it against the view's own.
pub const DEFAULTS_TEXT: &str = r#"{"preferences":{"seekbarScrollInterval":5,"isSongIndexingEnabled":false,"disableBackgroundArtworks":true,"doNotShowBlacklistSongConfirm":false,"doNotVerifyWhenOpeningLinks":false,"isReducedMotion":false,"showArtistArtworkNearSongControls":false,"showSongRemainingTime":false,"noUpdateNotificationForNewUpdate":"","defaultPageOnStartUp":"Home","enableArtworkFromSongCovers":false,"shuffleArtworkFromSongCovers":false,"removeAnimationsOnBatteryPower":false,"lyricsAutomaticallySaveState":"NONE","showTrackNumberAsSongIndex":true,"allowToPreventScreenSleeping":true,"enableImageBasedDynamicThemes":false,"doNotShowHelpPageOnLyricsEditorStartUp":false,"autoTranslateLyrics":false,"autoConvertLyrics":false,"tierShuffleIntensity":0.6},"playback":{"currentSong":{"songId":"","stoppedPosition":0},"isRepeating":"false","isShuffling":false,"isTierShuffling":false,"volume":{"isMuted":false,"value":50},"playbackRate":1},"queue":{"currentSongIndex":null,"queue":[],"queueType":"songs"},"ignoredSeparateArtists":[],"ignoredSongsWithFeatArtists":[],"ignoredDuplicates":{"albums":[],"artists":[],"genres":[]},"sortingStates":{"albumsPage":"aToZ","artistsPage":"aToZ","genresPage":"aToZ","playlistsPage":"aToZ","songsPage":"aToZ","musicFoldersPage":"aToZ","tierlistsPage":"dateAddedDescending"},"equalizerPreset":{"thirtyTwoHertzFilter":0,"sixtyFourHertzFilter":0,"hundredTwentyFiveHertzFilter":0,"twoHundredFiftyHertzFilter":0,"fiveHundredHertzFilter":0,"thousandHertzFilter":0,"twoThousandHertzFilter":0,"fourThousandHertzFilter":0,"eightThousandHertzFilter":0,"sixteenThousandHertzFilter":0},"lyricsEditorSettings":{"offset":0,"editNextAndCurrentStartAndEndTagsAutomatically":true},"duels":{"frequency":"normal","lastInviteAt":0,"listensSinceInvite":0,"pendingDuels":0,"pendingDuelTickets":[],"duelAnchorCandidates":[],"pendingDuelPairs":[]}}"#;

#[derive(Debug, Clone, PartialEq, Error)]
pub enum ViewStateError {
    #[error("not one of the view's slices: {0}")]
    UnknownSlice(String),
    #[error(transparent)]
    Parse(#[from] ParseError),
    /// Where the defaults have an object and the text a `true`, a non-zero number or a non-empty
    /// string: the web view throws there (`key in 5` is a TypeError).
    #[error("{0} where the defaults have an object")]
    NotAnObject(&'static str),
    /// A path to set whose parent is not an object.
    #[error("no object to hold {0}")]
    NoPlace(String),
}

/// The view's defaults, all ten slices.
pub fn defaults() -> &'static Json {
    static DEFAULTS: OnceLock<Json> = OnceLock::new();
    DEFAULTS.get_or_init(|| json::parse(DEFAULTS_TEXT).expect("the defaults are JSON"))
}

/// One slice's defaults.
pub fn slice_defaults(name: &str) -> Result<&'static Json, ViewStateError> {
    defaults().get(name).ok_or_else(|| ViewStateError::UnknownSlice(name.to_owned()))
}

/// `addMissingPropsToAnObject(defaults, value)`: `{ ...value }` with every key of `defaults` it
/// lacks added after its own, and the objects of `defaults` filled the same way inside it. Where
/// `defaults` has an object and `value` a `null`, `false`, `0` or `""`, the defaults' object is
/// taken whole; an array there is spread into index keys and filled, as JavaScript spreads it.
///
/// The defaults' keys are never array indices, `length` or the name of an `Object.prototype`
/// method, so `key in value` is whether `value` has the key as its own.
pub fn fill_missing(defaults: &Object, value: &Json) -> Result<Json, ViewStateError> {
    let mut result: Object = match value {
        Json::Object(object) => object.iter().map(|(k, v)| (k.to_owned(), v.clone())).collect(),
        Json::Array(items) => items.iter().enumerate().map(|(i, v)| (i.to_string(), v.clone())).collect(),
        // `key in value` throws on a primitive.
        Json::Undefined => return Err(ViewStateError::NotAnObject("undefined")),
        Json::Null => return Err(ViewStateError::NotAnObject("null")),
        Json::Bool(_) => return Err(ViewStateError::NotAnObject("a boolean")),
        Json::Number(_) => return Err(ViewStateError::NotAnObject("a number")),
        Json::String(_) => return Err(ViewStateError::NotAnObject("a string")),
    };
    let own = value.as_object();
    for (key, default) in defaults.iter() {
        if !own.is_some_and(|object| object.contains_key(key)) {
            let filled = match default {
                Json::Object(inner) => fill_missing(inner, &Json::Object(Object::new()))?,
                other => other.clone(),
            };
            result.insert(key, filled);
        } else if let Json::Object(inner) = default {
            let own = value.get(key).filter(|v| v.is_truthy()).cloned().unwrap_or(Json::Object(Object::new()));
            result.insert(key, fill_missing(inner, &own)?);
        }
    }
    Ok(Json::Object(result))
}

/// One slice as a start makes it from `value`, the slice's own value in the saved store: an object
/// slice filled from its defaults (a falsy value taken for a missing one), any other kept as it is.
pub fn fill_slice(name: &str, value: &Json) -> Result<Json, ViewStateError> {
    match slice_defaults(name)? {
        Json::Object(inner) => {
            let own = if value.is_truthy() { value.clone() } else { Json::Object(Object::new()) };
            fill_missing(inner, &own)
        }
        _ => Ok(value.clone()),
    }
}

/// How the player repeats: `isRepeating` is `"false"`, `"repeat"` or `"repeat-1"`; the player bar
/// takes anything but the first two for the last.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Repeat {
    Off,
    All,
    One,
}

/// The `playback` slice: what the player bar shows at a start.
#[derive(Debug, Clone, PartialEq)]
pub struct Playback {
    /// The song in the player; `None` when the slice names none.
    pub song_id: Option<String>,
    /// Where it stopped, in seconds.
    pub stopped_position: f64,
    pub repeat: Repeat,
    pub shuffling: bool,
    pub tier_shuffling: bool,
    pub muted: bool,
    /// 0 to 100; NaN when the slice holds no number, which the view compares as false.
    pub volume: f64,
    /// The speed of everything that plays, 1 as it is.
    pub rate: f64,
}

/// The ten slices as the native build holds them.
#[derive(Debug, Clone, PartialEq)]
pub struct ViewState {
    /// In the order of [`SLICES`].
    slices: Vec<Json>,
}

impl Default for ViewState {
    fn default() -> Self {
        Self { slices: SLICES.iter().map(|name| slice_defaults(name).expect("a slice").clone()).collect() }
    }
}

impl ViewState {
    /// The slices from their saved texts (`view.<slice>`); a slice with no text is the defaults'.
    /// A text that cannot be read leaves that slice at the defaults and is returned with its slice,
    /// for the caller to report; whether it may then be written over is the caller's choice.
    pub fn load(mut text_of: impl FnMut(&str) -> Option<String>) -> (Self, Vec<(&'static str, ViewStateError)>) {
        let mut state = Self::default();
        let mut errors = Vec::new();
        for (i, name) in SLICES.iter().enumerate() {
            let Some(text) = text_of(name) else { continue };
            match json::parse(&text).map_err(ViewStateError::from).and_then(|value| fill_slice(name, &value)) {
                Ok(value) => state.slices[i] = value,
                Err(error) => errors.push((*name, error)),
            }
        }
        (state, errors)
    }

    fn position(name: &str) -> Result<usize, ViewStateError> {
        SLICES.iter().position(|slice| *slice == name).ok_or_else(|| ViewStateError::UnknownSlice(name.to_owned()))
    }

    pub fn slice(&self, name: &str) -> Result<&Json, ViewStateError> {
        Ok(&self.slices[Self::position(name)?])
    }

    pub fn slice_mut(&mut self, name: &str) -> Result<&mut Json, ViewStateError> {
        let at = Self::position(name)?;
        Ok(&mut self.slices[at])
    }

    /// Sets the value at a dotted path, `<slice>.<key>...`: the slice itself, or a key of an object
    /// in it (added at the end if the object lacks it).
    pub fn set(&mut self, path: &str, value: Json) -> Result<(), ViewStateError> {
        let mut keys = path.split('.');
        let slice = keys.next().unwrap_or_default();
        let keys: Vec<&str> = keys.collect();
        let mut target = self.slice_mut(slice)?;
        let Some((last, parents)) = keys.split_last() else {
            *target = value;
            return Ok(());
        };
        for key in parents {
            target = target
                .as_object_mut()
                .and_then(|object| object.get_mut(key))
                .ok_or_else(|| ViewStateError::NoPlace(path.to_owned()))?;
        }
        target.as_object_mut().ok_or_else(|| ViewStateError::NoPlace(path.to_owned()))?.insert(*last, value);
        Ok(())
    }

    /// The player's saved state, read as the player bar reads it.
    pub fn playback(&self) -> Playback {
        let playback = self.slice("playback").expect("a slice");
        let at = |path: &[&str]| path.iter().try_fold(playback, |value, key| value.get(key));
        let truthy = |path: &[&str]| at(path).is_some_and(Json::is_truthy);
        Playback {
            song_id: at(&["currentSong", "songId"])
                .and_then(Json::as_str)
                .filter(|id| !id.is_empty())
                .map(str::to_owned),
            stopped_position: at(&["currentSong", "stoppedPosition"]).and_then(Json::as_f64).unwrap_or(0.0),
            repeat: match at(&["isRepeating"]).and_then(Json::as_str) {
                Some("false") => Repeat::Off,
                Some("repeat") => Repeat::All,
                _ => Repeat::One,
            },
            shuffling: truthy(&["isShuffling"]),
            tier_shuffling: truthy(&["isTierShuffling"]),
            muted: truthy(&["volume", "isMuted"]),
            volume: at(&["volume", "value"]).and_then(Json::as_f64).unwrap_or(f64::NAN),
            rate: at(&["playbackRate"]).and_then(Json::as_f64).filter(|rate| *rate != 0.0).unwrap_or(1.0),
        }
    }

    /// The sort the Songs page asks for (`sortingStates.songsPage`), by the view's name.
    pub fn songs_sort(&self) -> Option<&str> {
        self.slice("sortingStates").expect("a slice").get("songsPage").and_then(Json::as_str)
    }

    /// The text the web view writes for the slice: `JSON.stringify(storage[slice])`.
    pub fn text(&self, name: &str) -> Result<String, ViewStateError> {
        Ok(self.slice(name)?.stringify())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_defaults_write_back_as_they_were_read() {
        assert_eq!(defaults().stringify(), DEFAULTS_TEXT);
    }

    #[test]
    fn a_missing_key_is_filled_after_the_own_ones_and_unknown_keys_stay() {
        let value = json::parse(r#"{"zeta":1,"volume":{"value":40},"isRepeating":"repeat-1"}"#).unwrap();
        let filled = fill_slice("playback", &value).unwrap();
        assert_eq!(
            filled.stringify(),
            r#"{"zeta":1,"volume":{"value":40,"isMuted":false},"isRepeating":"repeat-1","currentSong":{"songId":"","stoppedPosition":0},"isShuffling":false,"isTierShuffling":false,"playbackRate":1}"#
        );
    }

    #[test]
    fn a_path_sets_a_key_in_place_or_adds_it() {
        let mut state = ViewState::default();
        state.set("playback.volume.isMuted", Json::Bool(true)).unwrap();
        state.set("sortingStates.songsPage", Json::String("zToA".to_owned())).unwrap();
        state.set("playback.newKey", Json::Null).unwrap();
        assert!(state.playback().muted);
        assert_eq!(state.songs_sort(), Some("zToA"));
        assert!(state.text("playback").unwrap().ends_with(r#""playbackRate":1,"newKey":null}"#));
        assert!(state.set("playback.volume.value.deeper", Json::Null).is_err());
        assert!(state.set("nope.x", Json::Null).is_err());
    }

    #[test]
    fn playback_reads_as_the_player_bar_reads_it() {
        let defaults = ViewState::default().playback();
        assert_eq!(defaults.song_id, None);
        assert_eq!(defaults.repeat, Repeat::Off);
        assert_eq!(defaults.volume, 50.0);
        let mut state = ViewState::default();
        state.set("playback.isRepeating", Json::String("repeat-1".to_owned())).unwrap();
        state.set("playback.currentSong.songId", Json::String("gcay".to_owned())).unwrap();
        state.set("playback.currentSong.stoppedPosition", Json::Number(25.0)).unwrap();
        let playback = state.playback();
        assert_eq!(
            (playback.repeat, playback.song_id.as_deref(), playback.stopped_position),
            (Repeat::One, Some("gcay"), 25.0)
        );
    }

    #[test]
    fn an_unreadable_slice_stays_at_the_defaults_and_is_reported() {
        let (state, errors) = ViewState::load(|name| match name {
            "playback" => Some("{".to_owned()),
            "sortingStates" => Some(r#"{"songsPage":"dateAddedAscending"}"#.to_owned()),
            _ => None,
        });
        assert_eq!(errors.len(), 1);
        assert_eq!(errors[0].0, "playback");
        assert_eq!(state.slice("playback").unwrap(), slice_defaults("playback").unwrap());
        assert_eq!(
            state.slice("sortingStates").unwrap().get("songsPage").unwrap().as_str(),
            Some("dateAddedAscending")
        );
    }
}
