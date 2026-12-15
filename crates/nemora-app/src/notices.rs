//! The notices over the page: what a message of the core (a code and its data) says and looks like
//! (`other/parseNotificationFromMain.tsx` of 3.0.5), how often one code may speak
//! (`utils/throttle.ts`) and the few that show at once (`app/notifications.ts`).

use std::collections::HashMap;
use std::time::Duration;

use nemora_i18n::{Catalog, Options, Value};
use serde_json::{Map, Value as Json};

/// How long a notice without a time of its own stays, counted from its last change.
pub const DEFAULT_DURATION: Duration = Duration::from_secs(5);
/// The least time between two notices of one message code.
pub const MESSAGE_INTERVAL: Duration = Duration::from_millis(300);
const MOST_AT_ONCE: usize = 4;

/// One notice. The same `id` again changes the notice on screen instead of adding one.
#[derive(Debug, Clone, PartialEq)]
pub struct Notice {
    pub id: String,
    pub text: String,
    /// A Material Symbols name.
    pub icon: Option<&'static str>,
    /// The icon in the danger colour: something was taken away.
    pub danger: bool,
    /// How long it stays; `None` is [`DEFAULT_DURATION`].
    pub duration: Option<Duration>,
    pub progress: Option<Progress>,
    pub button: Option<NoticeButton>,
}

/// Work under way, as a bar; it is over when the two are equal.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Progress {
    pub value: f64,
    pub total: f64,
}

/// What a notice offers to do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NoticeButton {
    ResyncLibrary,
}

impl NoticeButton {
    /// The key of its label.
    pub fn label(self) -> &'static str {
        match self {
            NoticeButton::ResyncLibrary => "settingsPage.resyncLibrary",
        }
    }
}

impl Notice {
    pub fn new(id: impl Into<String>, text: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            text: text.into(),
            icon: None,
            danger: false,
            duration: None,
            progress: None,
            button: None,
        }
    }

    pub fn icon(mut self, icon: &'static str) -> Self {
        self.icon = Some(icon);
        self
    }

    fn lasting(mut self, millis: u64) -> Self {
        self.duration = Some(Duration::from_millis(millis));
        self
    }
}

/// Makes notices of the core's messages. It remembers two things between them, as the view's table
/// does: every added song speaks through the first one's notice, and once a palette run has
/// finished, the notices of later runs stay for the shorter time.
#[derive(Debug, Clone, Default)]
pub struct MessageReader {
    added_song: Option<String>,
    palettes_finished: bool,
}

impl MessageReader {
    pub fn new() -> Self {
        Self::default()
    }

    /// The notice of a message; `data` is `None` when the message came without any.
    pub fn read(&mut self, catalog: &Catalog, code: &str, data: Option<&Map<String, Json>>) -> Notice {
        let mut notice = Notice::new(code, message_text(catalog, code, data));
        let has = |key: &str| data.is_some_and(|data| data.contains_key(key));
        let progress = || {
            (has("total") && has("value"))
                .then(|| Progress { value: number(data, "value"), total: number(data, "total") })
        };
        match code {
            "SUCCESS"
            | "RESYNC_SUCCESSFUL"
            | "RESET_SUCCESSFUL"
            | "PENDING_METADATA_UPDATES_SAVED"
            | "SONG_BLACKLISTED"
            | "ARTWORK_SAVED"
            | "FOLDER_PARSED_FOR_DIRECTORIES"
            | "LYRICS_SAVE_QUEUED"
            | "LYRICS_SAVED_IN_LRC_FILE"
            | "PENDING_LYRICS_SAVED"
            | "ADDED_SONGS_TO_PLAYLIST"
            | "APPDATA_EXPORT_SUCCESS"
            | "APPDATA_IMPORT_SUCCESS"
            | "APPDATA_IMPORT_SUCCESS_WITH_PENDING_RESTART"
            | "PLAYLIST_EXPORT_SUCCESS"
            | "PLAYLIST_IMPORT_SUCCESS"
            | "PLAYLIST_RENAME_SUCCESS"
            | "SONG_REPARSE_SUCCESS" => notice.icon("done"),
            "FAILURE"
            | "RESET_FAILED"
            | "OPEN_SONG_IN_EXPLORER_FAILED"
            | "METADATA_UPDATE_FAILED"
            | "LYRICS_FIND_FAILED"
            | "ARTWORK_SAVE_FAILED"
            | "APPDATA_EXPORT_FAILED"
            | "APPDATA_IMPORT_FAILED"
            | "APPDATA_IMPORT_FAILED_DUE_TO_MISSING_FILES"
            | "PLAYLIST_EXPORT_FAILED"
            | "PLAYLIST_IMPORT_FAILED"
            | "PLAYLIST_IMPORT_FAILED_DUE_TO_INVALID_FILE_DATA"
            | "PLAYLIST_IMPORT_FAILED_DUE_TO_INVALID_FILE_EXTENSION"
            | "PLAYLIST_IMPORT_FAILED_DUE_TO_SONGS_OUTSIDE_LIBRARY"
            | "PLAYLIST_IMPORT_TO_EXISTING_PLAYLIST_FAILED"
            | "PLAYLIST_CREATION_FAILED"
            | "SONG_REPARSE_FAILED" => notice.icon("error"),
            "LOADING" => notice.icon("downloading"),
            "LYRICS_TRANSLATION_SUCCESS" | "LYRICS_TRANSLATION_FAILED" => notice.icon("translate"),
            "INFO"
            | "SONG_EXT_NOT_SUPPORTED_FOR_LYRICS_SAVES"
            | "WHITELISTING_FOLDER_FAILED_DUE_TO_BLACKLISTED_PARENT_FOLDER"
            | "WHITELISTING_SONG_FAILED_DUE_TO_BLACKLISTED_DIRECTORY"
            | "NO_MORE_GENRE_PALETTES"
            | "NO_MORE_SONG_PALETTES"
            | "PLAYLIST_IMPORT_TO_EXISTING_PLAYLIST"
            | "PLAYLIST_NOT_FOUND"
            | "LYRICS_TRANSLATION_TO_SAME_SOURCE_LANGUAGE" => notice.icon("info"),
            "DESTINATION_NOT_SELECTED" => notice.icon("wrong_location"),
            "APP_THEME_CHANGE" => notice.icon("brightness_4"),
            "APPDATA_IMPORT_STARTED" => notice.icon("download"),
            "MUSIC_FOLDER_DELETED" | "EMPTY_MUSIC_FOLDER_DELETED" | "SONG_DELETED" => notice.icon("delete"),
            "PARSE_SUCCESSFUL" => {
                if self.added_song.is_none() {
                    self.added_song = data.and_then(|data| data.get("songId")?.as_str()).map(str::to_owned);
                }
                if let Some(id) = self.added_song.as_ref().filter(|id| !id.is_empty()) {
                    notice.id.clone_from(id);
                }
                notice.icon("file_download")
            }
            "RESYNC_PARTIAL" | "PARSE_FAILED" => {
                notice.button = Some(NoticeButton::ResyncLibrary);
                let notice = notice.lasting(15_000);
                if code == "RESYNC_PARTIAL" { notice.icon("warning") } else { notice }
            }
            "PLAYBACK_FROM_UNKNOWN_SOURCE" if has("path") => notice.lasting(15_000).icon("error"),
            "ARTIST_LIKE" | "ARTIST_DISLIKE" => {
                notice.danger = code == "ARTIST_DISLIKE";
                notice.icon("favorite")
            }
            "SONG_LIKE" | "SONG_DISLIKE" if has("artworkPath") => {
                notice.danger = code == "SONG_DISLIKE";
                notice.icon("favorite")
            }
            "SONG_REMOVE_PROCESS_UPDATE"
            | "AUDIO_PARSING_PROCESS_UPDATE"
            | "ARTWORK_GENERATING_PROCESS_UPDATE"
            | "APPDATA_EXPORT_STARTED"
            | "SONG_PALETTE_GENERATING_PROCESS_UPDATE"
            | "GENRE_PALETTE_GENERATING_PROCESS_UPDATE" => {
                let Some(progress) = progress() else { return notice };
                notice.progress = Some(progress);
                let mut millis = 10_000;
                let icon = match code {
                    "SONG_REMOVE_PROCESS_UPDATE" => "delete",
                    "AUDIO_PARSING_PROCESS_UPDATE" => "add",
                    "ARTWORK_GENERATING_PROCESS_UPDATE" => "image",
                    "APPDATA_EXPORT_STARTED" => "publish",
                    _ => {
                        self.palettes_finished |= progress.total != 0.0 && progress.total == progress.value;
                        if self.palettes_finished {
                            millis = 5_000;
                        }
                        "magic_button"
                    }
                };
                notice.lasting(millis).icon(icon)
            }
            _ => notice,
        }
    }
}

/// The message in the user's language, or its code when it has no text.
fn message_text(catalog: &Catalog, code: &str, data: Option<&Map<String, Json>>) -> String {
    let key = format!("backend.{code}");
    if !catalog.exists(&key) {
        return code.to_owned();
    }
    let mut options = Options::new();
    for (name, value) in data.into_iter().flatten() {
        options.set(name, Value::from(value));
    }
    let text = catalog.t(&key, &options);
    if text.is_empty() { code.to_owned() } else { text }
}

fn number(data: Option<&Map<String, Json>>, key: &str) -> f64 {
    data.and_then(|data| data.get(key)?.as_f64()).unwrap_or(0.0)
}

/// Lets a value through at most once per interval: the first at once, and of those that come while
/// it waits only the last, when the interval ends.
///
/// Time is the owner's, counted from any fixed moment. After each call that returns a value the
/// owner calls [`Throttle::wake`] at [`Throttle::wakes_at`].
#[derive(Debug, Clone)]
pub struct Throttle<T> {
    interval: Duration,
    closed_until: Option<Duration>,
    waiting: Option<T>,
}

impl<T> Throttle<T> {
    pub fn new(interval: Duration) -> Self {
        Self { interval, closed_until: None, waiting: None }
    }

    /// A value came: returned when it may pass now.
    pub fn offer(&mut self, now: Duration, value: T) -> Option<T> {
        if self.closed_until.is_some() {
            self.waiting = Some(value);
            return None;
        }
        self.closed_until = Some(now + self.interval);
        Some(value)
    }

    /// When the owner has to call [`Throttle::wake`]; `None` when nothing is under way.
    pub fn wakes_at(&self) -> Option<Duration> {
        self.closed_until
    }

    /// The interval may have ended: returns the value that waited for it.
    pub fn wake(&mut self, now: Duration) -> Option<T> {
        if self.closed_until.is_none_or(|at| now < at) {
            return None;
        }
        let value = self.waiting.take();
        self.closed_until = value.is_some().then(|| now + self.interval);
        value
    }
}

/// A message of the core as it came.
#[derive(Debug, Clone, PartialEq)]
pub struct Message {
    pub code: String,
    pub data: Option<Map<String, Json>>,
}

/// The core's messages on their way to the screen, each code throttled on its own: the progress of
/// two jobs comes interleaved, and one throttle would keep losing one of them.
#[derive(Debug, Clone, Default)]
pub struct MessageGate {
    throttles: HashMap<String, Throttle<Message>>,
}

impl MessageGate {
    pub fn new() -> Self {
        Self::default()
    }

    /// A message came: returned when it may show now.
    pub fn offer(&mut self, now: Duration, message: Message) -> Option<Message> {
        self.throttles
            .entry(message.code.clone())
            .or_insert_with(|| Throttle::new(MESSAGE_INTERVAL))
            .offer(now, message)
    }

    /// The nearest moment [`MessageGate::wake`] has something to do.
    pub fn wakes_at(&self) -> Option<Duration> {
        self.throttles.values().filter_map(Throttle::wakes_at).min()
    }

    /// The messages whose wait is over.
    pub fn wake(&mut self, now: Duration) -> Vec<Message> {
        let mut due: Vec<_> = self
            .throttles
            .values_mut()
            .filter_map(|throttle| throttle.wakes_at().filter(|at| *at <= now).map(|at| (at, throttle)))
            .collect();
        due.sort_by_key(|(at, _)| *at);
        due.into_iter().filter_map(|(_, throttle)| throttle.wake(now)).collect()
    }
}

/// The notices on screen, the newest first.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Notices {
    shown: Vec<Notice>,
}

impl Notices {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn shown(&self) -> &[Notice] {
        &self.shown
    }

    /// Shows a notice: in the place of the one with its id, or else first. The oldest of more than
    /// four goes.
    pub fn show(&mut self, notice: Notice) {
        match self.shown.iter_mut().find(|shown| shown.id == notice.id) {
            Some(shown) => *shown = notice,
            None => {
                self.shown.insert(0, notice);
                self.shown.truncate(MOST_AT_ONCE);
            }
        }
    }

    /// Takes a notice away: its time is over, or the user closed it.
    pub fn remove(&mut self, id: &str) {
        self.shown.retain(|shown| shown.id != id);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_known_notice_changes_in_its_place_and_the_oldest_of_five_goes() {
        let mut notices = Notices::new();
        for id in ["a", "b", "c", "d"] {
            notices.show(Notice::new(id, id));
        }
        notices.show(Notice::new("b", "again"));
        let ids = |notices: &Notices| notices.shown().iter().map(|n| n.id.clone()).collect::<Vec<_>>();
        assert_eq!(ids(&notices), ["d", "c", "b", "a"]);
        assert_eq!(notices.shown()[2].text, "again");
        notices.show(Notice::new("e", "e"));
        assert_eq!(ids(&notices), ["e", "d", "c", "b"]);
        notices.remove("d");
        assert_eq!(ids(&notices), ["e", "c", "b"]);
    }

    #[test]
    fn two_codes_do_not_hold_each_other_back() {
        let message = |code: &str, n: u64| Message {
            code: code.to_owned(),
            data: Some(Map::from_iter([("value".to_owned(), Json::from(n))])),
        };
        let at = Duration::from_millis;
        let mut gate = MessageGate::new();
        assert!(gate.offer(at(0), message("a", 1)).is_some());
        assert!(gate.offer(at(10), message("b", 1)).is_some());
        for n in 2..5 {
            assert!(gate.offer(at(20 * n), message("a", n)).is_none());
            assert!(gate.offer(at(20 * n), message("b", n)).is_none());
        }
        assert_eq!(gate.wakes_at(), Some(at(300)));
        assert_eq!(gate.wake(at(300)), [message("a", 4)]);
        assert_eq!(gate.wake(at(310)), [message("b", 4)]);
        assert_eq!(gate.wake(at(700)), []);
        assert_eq!(gate.wakes_at(), None);
    }
}
