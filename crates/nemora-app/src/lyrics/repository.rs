//! What saving, translating and romanizing lyrics need from the app
//! (`platform/core/lyrics/repository.ts`, 3.0.5; what nothing called there is left out).

use super::types::LyricsMessage;

/// Preferences, `.lrc` files and notices.
pub trait LyricsRepository {
    /// `UserData.customLrcFilesSaveLocation`, when the user set one.
    fn custom_lrc_save_location(&self) -> Option<String>;

    /// Writes a text file.
    fn write_text_file(&mut self, path: &str, contents: &str) -> Result<(), String>;

    /// Shows a notice. An error makes the operation fail, as an exception did in the web view.
    fn send_message(&mut self, message: LyricsMessage) -> Result<(), String>;
}
