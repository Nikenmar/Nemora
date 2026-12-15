//! Data and side-effect seams for `nemora_app::lyrics`
//! (ported from `apps/desktop/src/platform/core/lyrics/repository.ts`).
//!
//! Files, embedded audio tags, stored database lyrics, and UI notifications live
//! behind traits so both the desktop/mobile shells and the deterministic oracle
//! tests can drive the exact same source-resolution order and workflows.

use std::path::Path;

use super::types::{LyricsMessage, StoredLyrics};

/// Seam for the local lyrics sources and library persistence.
///
/// The resolution order in [`super::service::resolve_song_lyrics`] checks:
/// 1. [`Self::read_stored`] (kept copy in the library database),
/// 2. [`Self::read_lrc_file`] (`.lrc` file beside the audio file),
/// 3. [`Self::read_embedded_tags`] (embedded tags via `lofty` in `nemora-core`),
/// 4. LRCLIB over [`crate::net::NetClient`] (gated by [`crate::net::PrivacyEntry::Lyrics`]).
///
/// Anything found from steps 2–4 is persisted through [`Self::save_stored`].
pub trait LyricsStore {
    /// Returns the stored lyrics for `song_path` from the library database, if any.
    fn read_stored(&self, song_path: &str) -> Option<StoredLyrics>;

    /// Persists `text` under `source` (`"lrc_file"`, `"tags"`, `"lrclib"`, or `"user"`).
    /// Returns `true` when the stored copy was written or updated.
    fn save_stored(&mut self, song_path: &str, text: &str, source: &str) -> bool;

    /// Reads an `.lrc` file beside `song_path` (`<song>.lrc` then `<stem>.lrc`).
    fn read_lrc_file(&self, song_path: &str) -> Option<String>;

    /// Reads embedded lyrics from the song file's tags (SYLT newest-first, else plain lyrics).
    fn read_embedded_tags(&self, song_path: &str) -> Option<String>;
}

/// Seam for user preferences, `.lrc` file writes, and view notifications
/// (mirrors `LyricsRepository` in `apps/desktop/src/platform/core/lyrics/repository.ts`).
pub trait LyricsRepository {
    /// Returns `UserData.customLrcFilesSaveLocation` when configured.
    fn custom_lrc_save_location(&self) -> Option<String>;

    /// Writes UTF-8 text to `path` on disk (used by `save_lyrics_to_lrc_file`).
    fn write_text_file(&mut self, path: &str, contents: &str) -> Result<(), String>;

    /// Sends a status/error notification code to the view.
    fn send_message(&mut self, message: LyricsMessage) -> Result<(), String>;

    /// Emits a data-update event (such as `"songs/lyrics"`).
    fn emit_data_update(&mut self, data_type: &str, data: Option<&[String]>);
}

/// Helper delegating `.lrc` sidecar and embedded tag reads to `nemora_core::lyrics`.
///
/// Embedded lyrics are never written back to audio tags in 3.0.5+: reading tags uses
/// `lofty` in `nemora_core::lyrics::from_tags` and user edits are persisted in the
/// library database (`nemora_core::lyrics::save`).
pub struct CoreFileLyricsReader;

impl CoreFileLyricsReader {
    /// Reads `<song_path>.lrc`, else `<song_path with .lrc extension>` via `nemora-core`.
    pub fn read_lrc_file(song_path: &str) -> Option<String> {
        nemora_core::lyrics::from_lrc_file(Path::new(song_path))
    }

    /// Reads embedded SYLT or plain lyrics tags via `nemora-core` (`lofty`).
    pub fn read_embedded_tags(song_path: &str) -> Option<String> {
        nemora_core::lyrics::from_tags(Path::new(song_path))
    }

    /// Writes UTF-8 `.lrc` text to disk.
    pub fn write_text_file(path: &str, contents: &str) -> Result<(), String> {
        std::fs::write(path, contents).map_err(|err| err.to_string())
    }
}
