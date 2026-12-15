//! The lyrics of the playing song beyond finding them (`platform/core/lyrics/**`, 3.0.5).
//!
//! Finding, keeping and parsing are the core's (`nemora_core::lyrics`). Here: the lyrics on screen
//! with their translation and romanization ([`LyricsSession`]), the `.lrc` text and file, and the
//! three romanizations the web view took from JavaScript packages ([`romanize`], [`pinyin`],
//! [`romaja`]).

pub mod lrc;
pub mod path_utils;
pub mod pinyin;
pub mod repository;
pub mod romaja;
pub mod romanize;
pub mod session;
pub mod types;

pub use lrc::{save_lyrics_to_lrc_file, to_lrc};
pub use repository::LyricsRepository;
pub use session::{LyricsSession, asks_network};
pub use types::{
    LyricLine, LyricsData, LyricsLineText, LyricsMessage, LyricsRequestType, LyricsType, SongLyrics, StoredLyrics,
    SyncedLyricsLineWord, TranslatedLyricLine, parse_lyrics,
};
