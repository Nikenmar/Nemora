//! The lyrics of a song: where they are looked for, what is made of them and how they are kept.

use std::path::Path;

use async_channel::{Receiver, Sender};
use gpui_kit::{App, AppContext};
use nemora_app::lyrics::{
    LyricsMessage, LyricsRepository, LyricsSession, LyricsType, SongLyrics, StoredLyrics, to_lrc,
};
use nemora_app::net::{NetClient, OnlineCheck, SystemOnlineCheck, translate_text};
use nemora_app::notices::Message;
use nemora_shell::Host;
use nemora_shell::commands::{lyrics_get, lyrics_online, lyrics_save};
use nemora_shell::native::Native;

use super::{Live, News};
use crate::data::Preferences;

/// Where lyrics are looked for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Look {
    /// In the library, then beside the song and in it, then on the network.
    Any,
    /// As above without the network.
    Saved,
    /// On the network alone; `is_kept` has the library keep them in place of those found before.
    Online { is_kept: bool },
}

/// What is made of lyrics that are shown.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Change {
    /// A translation into this language under every line.
    Translated(String),
    /// In Latin letters, from Japanese, Chinese or Korean.
    Latin,
    /// Neither of the two.
    AsSung,
}

impl Live {
    /// The lyrics of a song as soon as they are found, then the same ones translated into `language`
    /// and in Latin letters, if the user prefers so. What comes of that is told by messages.
    pub fn lyrics(
        &self,
        title: String,
        path: &Path,
        preferences: Preferences,
        language: String,
        cx: &App,
    ) -> Receiver<Option<SongLyrics>> {
        let (answer, asked) = async_channel::unbounded();
        let mut notices = LyricsNotices(self.hand.clone());
        let search = self.search(title, path, Look::Any);
        let host = self.host.clone();
        let work = async move {
            let found = search.run(&host).await;
            let _ = answer.try_send(found.clone());
            let Some(found) = found.filter(|found| !found.lyrics.is_reset) else { return };
            let mut session = LyricsSession::default();
            let is_wanted = [
                (preferences.translates_lyrics && !found.lyrics.is_translated).then_some(Change::Translated(language)),
                (preferences.romanizes_lyrics && !found.lyrics.is_romanized).then_some(Change::Latin),
            ];
            session.keep(found);
            for change in is_wanted.into_iter().flatten() {
                if let Some(changed) = make(&mut session, change, &mut notices) {
                    let _ = answer.try_send(Some(changed));
                }
            }
        };
        cx.background_spawn(work).detach();
        asked
    }

    /// What is found where the user looks for it.
    pub fn find_lyrics(&self, title: String, path: &Path, look: Look, cx: &App) -> Receiver<Option<SongLyrics>> {
        let (answer, asked) = async_channel::bounded(1);
        let search = self.search(title, path, look);
        let host = self.host.clone();
        let work = async move {
            let _ = answer.try_send(search.run(&host).await);
        };
        cx.background_spawn(work).detach();
        asked
    }

    /// `lyrics` after a change; none if it could not be made, which the user is told.
    pub fn change_lyrics(&self, lyrics: SongLyrics, change: Change, cx: &App) -> Receiver<Option<SongLyrics>> {
        let (answer, asked) = async_channel::bounded(1);
        let mut notices = LyricsNotices(self.hand.clone());
        let work = async move {
            let mut session = LyricsSession::default();
            session.keep(lyrics);
            let _ = answer.try_send(make(&mut session, change, &mut notices));
        };
        cx.background_spawn(work).detach();
        asked
    }

    /// Keeps `lyrics` as the user's own; answers whether they are kept.
    pub fn save_lyrics(&self, lyrics: &SongLyrics, path: &Path, cx: &App) -> Receiver<bool> {
        let (answer, asked) = async_channel::bounded(1);
        let (text, path) = (to_lrc(lyrics), path.to_string_lossy().into_owned());
        let host = self.host.clone();
        let work = async move {
            let saved = lyrics_save(host.clone(), host.app(), path, text);
            let saved = saved.inspect_err(|error| log::warn!("save the lyrics: {error}"));
            let _ = answer.try_send(saved.unwrap_or(false));
        };
        cx.background_spawn(work).detach();
        asked
    }

    fn search(&self, title: String, path: &Path, look: Look) -> Search {
        Search { title, path: path.to_string_lossy().into_owned(), look, is_offline: self.is_offline }
    }
}

/// A search for the lyrics of one song.
struct Search {
    title: String,
    path: String,
    look: Look,
    /// Nothing may be asked of the network.
    is_offline: bool,
}

impl Search {
    async fn run(self, host: &Native) -> Option<SongLyrics> {
        let has_network = !self.is_offline && self.look != Look::Saved && SystemOnlineCheck.is_online();
        let found = match self.look {
            Look::Any | Look::Saved => lyrics_get(host.app(), self.path, has_network).await,
            Look::Online { .. } if !has_network => Ok(None),
            Look::Online { is_kept } => lyrics_online(host.clone(), host.app(), self.path, is_kept),
        };
        let found = found.unwrap_or_else(|error| {
            log::warn!("the lyrics: {error}");
            None
        });
        let stored = found.map(|found| StoredLyrics { text: found.text, source: found.source, synced: found.synced });
        LyricsSession::default().found(&self.title, LyricsType::Any, stored).cloned()
    }
}

fn make(session: &mut LyricsSession, change: Change, notices: &mut LyricsNotices) -> Option<SongLyrics> {
    let made = match change {
        Change::Translated(into) => {
            let client = NetClient::new();
            session.translate(notices, &into, |text, into| translate_text(&client, text, into))
        }
        Change::AsSung => session.reset(notices),
        Change::Latin => {
            let language = session.lyrics().and_then(|song| song.lyrics.original_language.clone());
            match language.as_deref() {
                Some("zh") => session.to_pinyin(notices),
                Some("ja") => session.romanize(notices),
                Some("ko") => session.to_romaja(notices),
                _ => None,
            }
        }
    };
    made.cloned()
}

/// What translating and romanizing lyrics tell the user.
struct LyricsNotices(Sender<News>);

impl LyricsRepository for LyricsNotices {
    fn custom_lrc_save_location(&self) -> Option<String> {
        None
    }

    fn write_text_file(&mut self, path: &str, _: &str) -> Result<(), String> {
        Err(format!("the player writes no lyrics files: {path}"))
    }

    fn send_message(&mut self, message: LyricsMessage) -> Result<(), String> {
        let data = message.data.as_ref().and_then(|data| data.as_object()).cloned();
        let _ = self.0.try_send(News::Message(Message { code: message.message_code, data }));
        Ok(())
    }
}
