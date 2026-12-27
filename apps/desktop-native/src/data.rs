//! What the window starts with, read from a Nemora profile: the player bar's song and controls and
//! the saved settings, through the core and the application model (`nemora_app`). The pages read
//! their lists themselves ([`crate::shelf`]).
//!
//! The profile is opened read-only. The stand passes a copy of the reference profile
//! (tools/gpui-parity/README.md), never the user's own.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use nemora_app::json::{self, Json};
use nemora_app::lyrics::{LyricsSession, LyricsType, SongLyrics, StoredLyrics};
use nemora_app::queue::PlayQueue;
use nemora_app::smart_shuffle::{INTENSITY, Steering};
use nemora_app::sound::song_of;
use nemora_app::store;
use nemora_app::view_state::{Playback, ViewState};
use nemora_core::covers::CoverStore;
use nemora_core::db::Db;
use nemora_core::library::{self, SongRow, SongScope, SongSort};
use nemora_core::shuffle::{self, Explanation};
use nemora_core::smartlists::{Mix, SmartList};
use nemora_shell::view::row_view_id;

use crate::geometry::{self, Saved};
use crate::navigation::Page;
use crate::pins::Pinned;
use crate::settings::Settings;
use crate::songs::ROW_THUMB;

/// The thumbnail the player bar uses (`covers.rs`, `THUMB_SIZES`).
const LARGE_THUMB: u32 = 512;

/// Which songs' covers stand for a playlist.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mosaic {
    /// Of its first songs.
    InOrder,
    /// Of any of them, others each time.
    Shuffled,
}

/// What the window asks of the saved settings (`localStorage.preferences`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Preferences {
    /// A song goes into the blacklist without a question.
    pub blocks_at_once: bool,
    /// Links open in the browser without a question.
    pub opens_links_at_once: bool,
    /// The player counts down to the song's end.
    pub shows_remaining_time: bool,
    /// The artists' pictures stand beside the song that plays.
    pub shows_faces: bool,
    /// Playlists are shown by the covers of their songs.
    pub mosaics: Option<Mosaic>,
    /// What a turn of the wheel over the seek bar moves the song by, in seconds.
    pub wheel_seconds: f64,
    /// The places of a song the user keeps coming back to are marked on the seek bar.
    pub marks_moments: bool,
    /// The screen stays on while the full screen is open.
    pub keeps_screen_on: bool,
    /// Lyrics are translated into the language of the window, and written in Latin letters.
    pub translates_lyrics: bool,
    pub romanizes_lyrics: bool,
    /// Bars moving with the music under the full screen's cover.
    pub shows_spectrum: bool,
    /// The bars beside the playing song follow its bands.
    pub has_live_row_bars: bool,
    /// The full screen left alone shows the cover's light instead of its controls.
    pub has_ambient: bool,
    /// The taste map is not offered.
    pub hides_taste_map: bool,
    /// Smart Shuffle keeps to itself why a song comes.
    pub hides_reasons: bool,
    /// The acts that steer Smart Shuffle are not offered.
    pub hides_steering: bool,
    /// The lyrics editor does not begin with how it is used.
    pub skips_editor_help: bool,
    /// What Smart Shuffle takes can be narrowed for the session.
    pub filters_session: bool,
    /// The rows of the songs are numbered: by their place, and by their track on an album.
    pub numbers_songs: bool,
    pub numbers_by_track: bool,
    /// The playing cover's light lies over the pages.
    pub has_cover_light: bool,
    /// An artist's page shows what their page on Spotify tells, read in Edge without a window.
    pub reads_spotify_pages: bool,
    /// Nothing moves that can stand still: always, or while the battery is the only power.
    pub reduces_motion: bool,
    pub reduces_motion_on_battery: bool,
}

impl Default for Preferences {
    fn default() -> Self {
        Self::of(&Json::Object(Default::default()))
    }
}

impl Preferences {
    pub fn of(saved: &Json) -> Self {
        let is_on = |key: &str| saved.get(key).is_some_and(Json::is_truthy);
        Self {
            blocks_at_once: is_on("doNotShowBlacklistSongConfirm"),
            opens_links_at_once: is_on("doNotVerifyWhenOpeningLinks"),
            shows_remaining_time: is_on("showSongRemainingTime"),
            shows_faces: is_on("showArtistArtworkNearSongControls"),
            mosaics: is_on("enableArtworkFromSongCovers")
                .then(|| if is_on("shuffleArtworkFromSongCovers") { Mosaic::Shuffled } else { Mosaic::InOrder }),
            wheel_seconds: saved.get("seekbarScrollInterval").and_then(Json::as_f64).unwrap_or(5.0),
            marks_moments: is_on("isFavouriteMomentsEnabled"),
            keeps_screen_on: is_on("allowToPreventScreenSleeping"),
            translates_lyrics: is_on("autoTranslateLyrics"),
            romanizes_lyrics: is_on("autoConvertLyrics"),
            shows_spectrum: is_on("isFullScreenSpectrum"),
            has_live_row_bars: is_on("isLiveRowEqualizer"),
            has_ambient: is_on("isAmbientFullScreen"),
            hides_taste_map: is_on("isTasteMapHidden"),
            hides_reasons: is_on("isShuffleReasonsHidden"),
            hides_steering: is_on("isShuffleSteeringHidden"),
            skips_editor_help: is_on("doNotShowHelpPageOnLyricsEditorStartUp"),
            filters_session: is_on("isSessionFiltersEnabled"),
            numbers_songs: is_on("isSongIndexingEnabled"),
            numbers_by_track: is_on("showTrackNumberAsSongIndex"),
            has_cover_light: !is_on("isCoverLightDisabled"),
            reads_spotify_pages: !is_on("isSpotifyArtistPageDisabled"),
            reduces_motion: is_on("isReducedMotion"),
            reduces_motion_on_battery: is_on("removeAnimationsOnBatteryPower"),
        }
    }
}

/// How the lyrics editor writes times (`localStorage.lyricsEditorSettings`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LyricsTiming {
    /// Added to the place in the song a line is timed at, in seconds.
    pub offset: f64,
    /// A line timed by hand moves the end of the one before and the start of the next.
    pub moves_neighbours: bool,
}

impl Default for LyricsTiming {
    fn default() -> Self {
        Self { offset: 0.0, moves_neighbours: true }
    }
}

impl LyricsTiming {
    /// The slice they are saved in, and their names there.
    pub const SLICE: &str = "lyricsEditorSettings";
    pub const OFFSET: &str = "offset";
    pub const MOVES_NEIGHBOURS: &str = "editNextAndCurrentStartAndEndTagsAutomatically";

    pub fn of(saved: &Json) -> Self {
        Self {
            offset: saved.get(Self::OFFSET).and_then(Json::as_f64).filter(|offset| offset.is_finite()).unwrap_or(0.0),
            moves_neighbours: saved.get(Self::MOVES_NEIGHBOURS).is_some_and(Json::is_truthy),
        }
    }
}

/// The song in the player bar and how far into it the player is.
#[derive(Debug, Clone, PartialEq)]
pub struct NowPlaying {
    /// The row's id, as the lists and the player name it.
    pub id: String,
    pub title: String,
    /// Who plays it; a name is the artist's id too.
    pub artists: Vec<String>,
    /// Its album: the name is the album's id too.
    pub album: Option<String>,
    /// The file it plays from.
    pub path: Option<PathBuf>,
    /// The user asked never to play it.
    pub is_blocked: bool,
    pub cover: Option<PathBuf>,
    pub position_ms: i64,
    pub duration_ms: i64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Library {
    /// The profile it was read from.
    pub profile: PathBuf,
    pub now_playing: Option<NowPlaying>,
    /// The player bar's controls: shuffles, repeat, mute and volume.
    pub playback: Playback,
    pub queue: Arc<PlayQueue>,
    /// What Smart Shuffle is steered by: nothing, unless the stand asks.
    pub steering: Steering,
    pub preferences: Preferences,
    pub lyrics_timing: LyricsTiming,
    /// The order of each list, both by the view's names (`sortingStates`).
    pub sorts: HashMap<String, String>,
    /// The page the window opens on (Settings, Default page).
    pub start_page: Page,
    pub settings: Arc<Settings>,
    /// The theme goes with Windows'.
    pub follows_windows: bool,
    /// Where its windows were left, and whether the mini player stays over the others.
    pub places: Saved,
    pub is_mini_on_top: bool,
}

impl Library {
    /// No profile: no songs, and the controls at the view's defaults.
    pub fn empty() -> Self {
        Self {
            profile: PathBuf::new(),
            now_playing: None,
            playback: ViewState::default().playback(),
            queue: Arc::default(),
            steering: Steering::default(),
            preferences: Preferences::default(),
            lyrics_timing: LyricsTiming::default(),
            sorts: HashMap::new(),
            start_page: Page::Home,
            settings: Arc::default(),
            follows_windows: false,
            places: Saved::default(),
            is_mini_on_top: false,
        }
    }
}

/// Where the view's state comes from.
#[derive(Debug, Default, Clone, PartialEq)]
pub struct ViewSource {
    /// Start from the defaults instead of the profile's saved state, as the web view does when its
    /// own storage is new (a stand run): it keeps its fresh defaults over the core's copy.
    pub fresh: bool,
    /// Values set over it, by dotted path (`playback.volume.isMuted` = `true`).
    pub sets: Vec<(String, Json)>,
    /// The artists Smart Shuffle is to play less of: a session's own, so no view state has them.
    pub less_of: Vec<String>,
}

impl ViewSource {
    /// `--set <path>=<JSON>`.
    pub fn parse_set(arg: &str) -> Result<(String, Json), String> {
        let (path, value) = arg.split_once('=').ok_or(format!("--set takes <path>=<JSON>, got {arg}"))?;
        let value = json::parse(value).map_err(|e| format!("--set {path}: {e}"))?;
        Ok((path.to_owned(), value))
    }
}

/// `mm:ss` as the view writes durations (`calculateTime`): minutes padded to two digits.
pub fn clock(ms: i64) -> String {
    let seconds = ms.max(0) / 1000;
    format!("{:02}:{:02}", seconds / 60, seconds % 60)
}

fn cover(row: &SongRow, covers: &CoverStore, size: u32) -> Option<PathBuf> {
    let hash = row.cover_hash.as_deref()?;
    let path = covers.thumbnail_path(hash, size);
    path.is_file().then_some(path)
}

/// Whether the window starts dark: the profile's stored theme, as the web view starts with it.
pub fn is_dark(profile: &Path) -> Result<bool, String> {
    let db = Db::open_read_only(&profile.join("nemora.db")).map_err(|e| format!("open the profile: {e}"))?;
    nemora_app::user_data::is_dark(&db).map_err(|e| format!("read the theme: {e}"))
}

fn now_playing(row: &SongRow, covers: &CoverStore, position_ms: i64) -> NowPlaying {
    NowPlaying {
        id: row_view_id(row),
        title: row.title.clone(),
        artists: row.artists.clone(),
        album: row.album.clone(),
        path: row.path.as_ref().map(PathBuf::from),
        is_blocked: row.is_blacklisted,
        cover: cover(row, covers, LARGE_THUMB),
        position_ms,
        duration_ms: row.duration_ms,
    }
}

/// Reads the view's state and the player bar's song: the one titled `playing` at `progress` (0..1) of its length, as the stand sets it
/// (`shots.mjs`: 40% in), or else the one the state saved, where it stopped.
pub fn load(profile: &Path, source: &ViewSource, playing: Option<&str>, progress: f64) -> Result<Library, String> {
    let db = Db::open_read_only(&profile.join("nemora.db")).map_err(|e| format!("open the profile: {e}"))?;
    let mut view = if source.fresh {
        ViewState::default()
    } else {
        let stored = store::read(&db).map_err(|e| format!("read the view's state: {e}"))?;
        for (slice, error) in &stored.unreadable {
            eprintln!("the saved {slice} could not be read ({error}); it starts from the defaults");
        }
        stored.state
    };
    for (path, value) in &source.sets {
        view.set(path, value.clone()).map_err(|e| format!("--set {path}: {e}"))?;
    }
    let covers = CoverStore::new(profile.join("covers"));
    let sorts = match view.slice("sortingStates") {
        Ok(Json::Object(sorts)) => {
            sorts.iter().filter_map(|(list, order)| Some((list.to_owned(), order.as_str()?.to_owned()))).collect()
        }
        _ => HashMap::new(),
    };
    let playback = view.playback();
    let now_playing = match playing {
        Some(title) => {
            let songs = library::songs(&db, &SongScope::All, &SongSort::TitleAsc, 0, i64::MAX)
                .map_err(|e| format!("read the songs: {e}"))?;
            songs.rows.iter().find(|row| row.title == title).map(|row| {
                now_playing(row, &covers, ((row.duration_ms as f64 / 1000.0 * progress).round() * 1000.0) as i64)
            })
        }
        None => {
            let saved: Vec<String> = playback.song_id.iter().cloned().collect();
            let rows = nemora_shell::commands::rows_for(&db, &saved).map_err(|e| format!("read the song: {e}"))?;
            rows.first().map(|row| now_playing(row, &covers, (playback.stopped_position * 1000.0) as i64))
        }
    };
    let user_data = nemora_app::user_data::get(&db).map_err(|e| format!("read the settings: {e}"))?;
    // `appReducer.tsx`: `preferences.defaultPageOnStartUp || 'Home'`.
    let preferences = view.slice("preferences").ok();
    let start_page = preferences
        .and_then(|preferences| preferences.get("defaultPageOnStartUp"))
        .and_then(Json::as_str)
        .and_then(|title| Page::from_view(title, None))
        .unwrap_or(Page::Home);
    Ok(Library {
        profile: profile.to_owned(),
        now_playing,
        playback,
        queue: Arc::new(view.slice("queue").map(PlayQueue::from_json).unwrap_or_default()),
        steering: Steering { less_artists: source.less_of.clone(), ..Steering::default() },
        preferences: preferences.map(Preferences::of).unwrap_or_default(),
        lyrics_timing: view.slice(LyricsTiming::SLICE).map(LyricsTiming::of).unwrap_or_default(),
        sorts,
        start_page,
        settings: Arc::new(Settings::of_view(&view)),
        follows_windows: user_data["theme"]["useSystemTheme"].as_bool().unwrap_or(false),
        places: geometry::saved(profile),
        is_mini_on_top: user_data["preferences"]["isMiniPlayerAlwaysOnTop"].as_bool().unwrap_or(false),
    })
}

/// The playlists pinned to the sidebar, in the order they were pinned, without the gone ones; and
/// the ids of those pinned to the top of their page.
pub fn pinned(db: &Db, covers: &CoverStore) -> Result<(Vec<Pinned>, Vec<String>), String> {
    let read = || -> nemora_core::Result<_> {
        let ids = nemora_app::user_data::pinned_playlists(db)?;
        let mut playlists = if ids.is_empty() { Vec::new() } else { nemora_core::playlists::list(db)? };
        let pinned = ids
            .into_iter()
            .filter_map(|id| {
                if matches!(id.as_str(), "Favorites" | "History" | "Rediscover") {
                    return Some(Pinned { name: id.clone(), id, cover: None });
                }
                let playlist = playlists.swap_remove(playlists.iter().position(|playlist| playlist.id == id)?);
                let hash = playlist.custom_cover.or_else(|| playlist.covers.into_iter().next());
                let cover = hash.map(|hash| covers.thumbnail_path(&hash, ROW_THUMB)).filter(|path| path.is_file());
                Some(Pinned { id, name: playlist.name, cover })
            })
            .collect();
        Ok((pinned, nemora_core::playlists::pinned(db)?))
    };
    read().map_err(|e| format!("read the pinned playlists: {e}"))
}

/// [`pinned`] of a profile that is only read.
pub fn pinned_of(profile: &Path) -> Result<(Vec<Pinned>, Vec<String>), String> {
    let db = Db::open_read_only(&profile.join("nemora.db")).map_err(|e| format!("open the profile: {e}"))?;
    pinned(&db, &CoverStore::new(profile.join("covers")))
}

/// Why Smart Shuffle plays a song where it does, with its settings as they ship.
pub fn explain(profile: &Path, songs: &[String]) -> Result<Vec<Explanation>, String> {
    let songs: Vec<String> = songs.iter().map(|song| song_of(song).to_owned()).collect();
    let explained = || {
        let db = Db::open_read_only(&profile.join("nemora.db"))?;
        shuffle::explain(&db, &songs, INTENSITY, &shuffle::Options::default())
    };
    explained().map_err(|e| format!("explain the shuffle: {e}"))
}

/// The mix kept in a profile that is only read.
pub fn kept_mix(profile: &Path) -> Option<Mix> {
    let db = Db::open_read_only(&profile.join("nemora.db")).ok()?;
    nemora_shell::foryou::kept_mix(&db)
}

/// The smart lists of a profile that is only read.
pub fn smart_lists(profile: &Path) -> Option<Vec<SmartList>> {
    let db = Db::open_read_only(&profile.join("nemora.db")).ok()?;
    nemora_shell::foryou::lists_of(&db).inspect_err(|error| log::warn!("the smart lists: {error}")).ok()
}

/// The lyrics of the song at `path` that need no network, without keeping them.
pub fn lyrics(profile: &Path, title: &str, path: &Path) -> Result<Option<SongLyrics>, String> {
    let read = || -> nemora_core::Result<Option<(String, String)>> {
        let db = Db::open_read_only(&profile.join("nemora.db"))?;
        match library::song_at(&db, &path.to_string_lossy())? {
            Some(song) => nemora_core::lyrics::find_offline(&db, &song),
            None => Ok(None),
        }
    };
    let found = read().map_err(|e| format!("read the lyrics: {e}"))?;
    let stored =
        found.map(|(text, source)| StoredLyrics { source, synced: nemora_core::lyrics::is_synced(&text), text });
    Ok(LyricsSession::default().found(title, LyricsType::Any, stored).cloned())
}

#[cfg(test)]
mod tests {
    use super::clock;

    #[test]
    fn durations_read_as_the_view_writes_them() {
        assert_eq!(clock(182_400), "03:02");
        assert_eq!(clock(59_999), "00:59");
        assert_eq!(clock(3_725_000), "62:05");
    }
}
