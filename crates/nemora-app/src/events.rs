//! What changed in the core, as "what to read again" (`other/dataUpdateBatches.ts` of 3.0.5): the
//! one place where the core's change notices (`songs/likes`, `playlists/newSong`…) become a page's
//! decision to refresh.
//!
//! A notice names only its kind. One that also says which playlists it is about narrows the refresh
//! to them, and only when every such notice of the batch does.

use std::collections::BTreeSet;

/// One notice of the core.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DataUpdate {
    /// The kind, by the core's name (`songs/newSong`).
    pub kind: String,
    /// The ids it is about; empty when the notice does not say.
    pub ids: Vec<String>,
}

impl DataUpdate {
    pub fn new(kind: impl Into<String>) -> Self {
        Self { kind: kind.into(), ids: Vec::new() }
    }
}

/// What a batch of notices touched.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Batch {
    kinds: Vec<String>,
    pub songs_structural: bool,
    pub song_likes: bool,
    pub song_listening: bool,
    pub song_lyrics: bool,
    pub blacklist: bool,
    pub artists: bool,
    pub albums: bool,
    pub genres: bool,
    pub playlists_general: bool,
    pub playlists_catalog: bool,
    pub playlist_items: bool,
    pub playlist_history: bool,
    pub playlist_favorites: bool,
    pub playlist_rediscover: bool,
    pub music_folders: bool,
    pub queue: bool,
    /// The playlists the batch is about, when every notice about particular playlists named them;
    /// `None` means any playlist may have changed.
    pub playlist_targets: Option<BTreeSet<String>>,
}

/// What Home has to read again.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct HomeRefresh {
    pub latest: bool,
    pub recent: bool,
    pub loved: bool,
    pub recent_artists_only: bool,
    pub loved_artists_only: bool,
}

impl Batch {
    pub fn new(updates: &[DataUpdate]) -> Self {
        let mut batch = Self::default();
        let mut targets = BTreeSet::new();
        let (mut named, mut unnamed) = (false, false);
        for update in updates.iter().filter(|update| !update.kind.is_empty()) {
            let kind = update.kind.as_str();
            if !batch.has(kind) {
                batch.kinds.push(kind.to_owned());
            }
            batch.mark(kind);
            if matches!(
                kind,
                "playlists/newSong"
                    | "playlists/deletedSong"
                    | "playlists/updatedPlaylist"
                    | "playlists/deletedPlaylist"
            ) {
                let mut ids = update.ids.iter().filter(|id| !id.is_empty()).cloned().peekable();
                if ids.peek().is_some() {
                    named = true
                } else {
                    unnamed = true
                }
                targets.extend(ids);
            }
        }
        batch.playlist_targets = (named && !unnamed).then_some(targets);
        batch
    }

    fn mark(&mut self, kind: &str) {
        match kind {
            "songs" | "songs/newSong" | "songs/updatedSong" | "songs/deletedSong" | "songs/artworks"
            | "songs/palette" => self.songs_structural = true,
            "songs/likes" => {
                self.song_likes = true;
                self.playlist_favorites = true;
            }
            "songs/listeningData"
            | "songs/listeningData/fullSongListens"
            | "songs/listeningData/skips"
            | "songs/listeningData/listens"
            | "songs/listeningData/inNoOfPlaylists" => self.song_listening = true,
            "songs/lyrics" => self.song_lyrics = true,
            "blacklist" | "blacklist/songBlacklist" | "blacklist/folderBlacklist" => self.blacklist = true,
            "artists"
            | "artists/likes"
            | "artists/newArtist"
            | "artists/updatedArtist"
            | "artists/deletedArtist"
            | "artists/artworks" => self.artists = true,
            "albums" | "albums/newAlbum" | "albums/updatedAlbum" | "albums/deletedAlbum" => self.albums = true,
            "genres" | "genres/newGenre" | "genres/updatedGenre" | "genres/deletedGenre" | "genres/backgroundColor" => {
                self.genres = true;
            }
            "playlists" => {
                self.playlists_general = true;
                self.playlists_catalog = true;
            }
            "playlists/newPlaylist" | "playlists/updatedPlaylist" | "playlists/deletedPlaylist" => {
                self.playlists_catalog = true;
            }
            "playlists/newSong" | "playlists/deletedSong" => self.playlist_items = true,
            "playlists/history" | "userData/recentlyPlayedSongs" => self.playlist_history = true,
            "playlists/favorites" => self.playlist_favorites = true,
            "playlists/rediscover" => self.playlist_rediscover = true,
            "userData/musicFolder" => self.music_folders = true,
            "userData/queue" => self.queue = true,
            _ => {}
        }
    }

    /// The kinds in the batch, each once, in the order they came.
    pub fn kinds(&self) -> &[String] {
        &self.kinds
    }

    /// Whether a notice of exactly this kind is in the batch.
    pub fn has(&self, kind: &str) -> bool {
        self.kinds.iter().any(|k| k == kind)
    }

    /// The Songs page, sorted by `sort` (the view's name): plays matter only to a sort by plays.
    pub fn refreshes_songs(&self, sort: &str) -> bool {
        self.songs_structural || self.blacklist || self.song_likes || (self.song_listening && is_listening_sort(sort))
    }

    /// A playlist's page; `History`, `Favorites` and `Rediscover` are the special ones.
    pub fn refreshes_playlist(&self, id: &str) -> bool {
        let library = self.playlists_general || self.songs_structural || self.blacklist;
        match id {
            "History" => self.playlist_history || library || self.song_likes,
            "Favorites" => self.playlist_favorites || library,
            "Rediscover" => self.playlist_rediscover || library,
            _ if library || self.song_likes => true,
            _ => {
                let changed = self.playlist_items
                    || self.has("playlists/updatedPlaylist")
                    || self.has("playlists/deletedPlaylist");
                changed && self.playlist_targets.as_ref().is_none_or(|targets| targets.contains(id))
            }
        }
    }

    pub fn refreshes_playlists(&self) -> bool {
        self.playlists_catalog
            || self.playlist_items
            || self.playlist_history
            || self.playlist_favorites
            || self.playlist_rediscover
            || self.songs_structural
            || self.blacklist
    }

    pub fn refreshes_home(&self) -> HomeRefresh {
        let library = self.songs_structural || self.blacklist;
        let latest = library || self.song_likes;
        let recent = self.playlist_history || latest;
        let loved = self.playlist_favorites || library || self.song_listening;
        HomeRefresh {
            latest,
            recent,
            loved,
            recent_artists_only: self.artists && !recent,
            loved_artists_only: self.artists && !loved,
        }
    }

    pub fn refreshes_queue(&self) -> bool {
        self.songs_structural || self.song_likes || self.blacklist || self.queue
    }
}

/// Whether the order of a song list under this sort (the view's name) depends on plays.
pub fn is_listening_sort(sort: &str) -> bool {
    matches!(sort, "allTimeMostListened" | "allTimeLeastListened" | "monthlyMostListened" | "monthlyLeastListened")
}

/// One run of a [`Loader`]'s work.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Run {
    id: u64,
    token: u64,
}

/// Keeps one reading of a page's data in flight: changes that come while it runs ask for one more
/// run after it, not for one each, and the answer of a run overtaken by a change is not shown.
///
/// The loader starts nothing itself. A call that returns a [`Run`] asks the owner to start the work;
/// the owner calls [`Loader::finished`] when it ends, well or not, and shows its answer only if
/// [`Loader::is_current`] says so.
#[derive(Debug, Clone, Default)]
pub struct Loader {
    active: u64,
    token: u64,
    in_flight: bool,
    pending: bool,
    disposed: bool,
}

impl Loader {
    pub fn new() -> Self {
        Self::default()
    }

    fn launch(&mut self) -> Option<Run> {
        self.active += 1;
        self.token += 1;
        self.in_flight = true;
        self.pending = false;
        Some(Run { id: self.active, token: self.token })
    }

    /// The data changed: reads it now, or once more after the run in flight.
    pub fn trigger(&mut self) -> Option<Run> {
        if self.disposed {
            return None;
        }
        if self.in_flight {
            self.token += 1;
            self.pending = true;
            return None;
        }
        self.launch()
    }

    /// Reads at once whatever is in flight: the question itself changed (a sort, a filter).
    pub fn restart(&mut self) -> Option<Run> {
        if self.disposed { None } else { self.launch() }
    }

    /// Drops the run in flight and the one waiting; the loader stays usable.
    pub fn invalidate(&mut self) {
        if !self.disposed {
            self.in_flight = false;
            self.drop_runs();
        }
    }

    /// The page is gone: nothing runs or shows any more.
    pub fn dispose(&mut self) {
        self.disposed = true;
        self.drop_runs();
    }

    fn drop_runs(&mut self) {
        self.pending = false;
        self.token += 1;
        self.active += 1;
    }

    /// Whether this run's answer is still the one to show.
    pub fn is_current(&self, run: Run) -> bool {
        !self.disposed && run.token == self.token
    }

    /// The run ended, well or not. Returns the next run if changes came meanwhile.
    pub fn finished(&mut self, run: Run) -> Option<Run> {
        if self.disposed || run.id != self.active {
            return None;
        }
        self.in_flight = false;
        if self.pending { self.launch() } else { None }
    }
}
