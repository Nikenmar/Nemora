//! App-layer lyrics subsystem ported from `apps/desktop/src/platform/core/lyrics/**`
//! (K2 stage L4).
//!
//! Parsing, file/tag reading, and LRCLIB record selection live in `nemora_core::lyrics`.
//! This module adds the source-resolution orchestration gated by [`crate::net::NetClient`],
//! the in-memory cached lyrics state, reset, `.lrc` file formatting/saving, Google Translate
//! integration, Korean Romaja, Chinese Pinyin, and Japanese Kuroshiro/IPADIC romanization.

pub mod lrc;
pub mod lrclib;
pub mod path_utils;
pub mod pinyin;
pub mod repository;
pub mod romaja;
pub mod romanize;
pub mod types;

pub use lrc::{
    APP_VERSION, LrcMetadata, convert_lyrics_to_lrc_format, convert_seconds_to_lrc_time, get_album_from_lyrics_string,
    get_artist_from_lyrics_string, get_copyright_info_from_lyrics_string, get_duration_from_lyrics_string,
    get_language_from_lyrics_string, get_lrc_file_save_path, get_lrc_lyric_lines_from_parsed_lyrics,
    get_lrc_lyrics_metadata, get_offset_from_lyrics_string, get_title_from_lyrics_string, save_lyrics_to_lrc_file,
    save_lyrics_to_lrc_file_with_version, to_lrc,
};
pub use lrclib::{
    LrclibError, build_get_request as build_lrclib_get_request, build_search_request as build_lrclib_search_request,
    fetch_lrclib_lyrics, parse_get_response as parse_lrclib_get_response,
    parse_search_response as parse_lrclib_search_response,
};
pub use path_utils::{
    basename, dirname, extname, join as join_win32_path, remove_default_app_protocol_from_file_path,
    remove_default_app_protocol_from_file_path_for_platform,
};
pub use repository::{CoreFileLyricsReader, LyricsRepository, LyricsStore};
pub use types::{
    INSTRUMENTAL_LYRIC_IDENTIFIER, LyricLine, LyricsData, LyricsLineText, LyricsMessage, LyricsRequestTrackInfo,
    LyricsRequestType, LyricsType, SongLyrics, StoredLyrics, SyncedLyricsLineWord, TranslatedLyricLine,
    parse_lyrics_with_language_detector,
};
