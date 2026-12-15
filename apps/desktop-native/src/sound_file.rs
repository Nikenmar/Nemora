//! `other/saveSoundFile.ts`: a song saved as a file with the sound it plays with. The user says
//! where; notices tell that it is being written and how it went.

use std::path::{Path, PathBuf};
use std::time::Duration;

use gpui_kit::*;
use nemora_app::notices::Notice;
use nemora_app::sound::{Sound, file_name};
use nemora_app::version_menu::FileFormat;
use nemora_i18n::{Options, Value};

use crate::deck::Deck;
use crate::layers::NoticeBoard;
use crate::words::Words;

pub struct SoundFile {
    /// The song's row.
    pub song: String,
    pub title: String,
    /// The sound's, which goes into the file's name and its title.
    pub name: String,
    /// `None`: the row is a version and has its own.
    pub sound: Option<Sound>,
    pub format: FileFormat,
}

/// Asks where and writes the file; nothing happens when the user does not say.
pub fn save(file: SoundFile, deck: &Entity<Deck>, notices: &Entity<NoticeBoard>, window: &mut Window, cx: &mut App) {
    let proposed = file_name(&file.title, &file.name);
    // No folder of ours: Windows opens the one the user saved to last.
    let asked = cx.prompt_for_new_path(Path::new(""), Some(&proposed));
    let (deck, notices) = (deck.downgrade(), notices.downgrade());
    window
        .spawn(cx, async move |cx| {
            let Ok(Ok(Some(path))) = asked.await else { return };
            let path = with_extension(path, "wav");
            let options = Options::new().text("name", &file.name);
            let id = format!("soundFile-{}", path.display());
            let say = |key: &str, options: &Options, duration: u64, cx: &mut AsyncWindowContext| {
                let _ = notices.update(cx, |board, cx| {
                    let mut notice = Notice::new(id.clone(), cx.global::<Words>().with(key, options));
                    notice.duration = Some(Duration::from_millis(duration));
                    board.show(notice, cx);
                });
            };
            say("versions.saving", &options, 60_000, cx);
            let format = file.format;
            let Ok(Some(written)) =
                deck.read_with(cx, |deck, _| deck.live().map(|live| live.write_sound_file(file, path)))
            else {
                return;
            };
            match written.recv().await {
                Ok(Ok(overs)) if overs > 0 && format == FileFormat::Wav24 => {
                    let options = options.with("count", Value::Number(overs as f64));
                    say("versions.savedClipped", &options, 6_000, cx);
                }
                Ok(Ok(_)) => say("versions.saved", &options, 6_000, cx),
                failed => {
                    let why = failed.map_or_else(|gone| gone.to_string(), |done| done.unwrap_err());
                    log::warn!("the sound's file: {why}");
                    say("versions.saveFailed", &Options::new().text("error", why), 8_000, cx);
                }
            }
        })
        .detach();
}

/// The name as the user wrote it, of this kind whatever else it says: `a.b` is `a.b.wav`.
pub fn with_extension(path: PathBuf, kind: &str) -> PathBuf {
    if path.extension().is_some_and(|extension| extension.eq_ignore_ascii_case(kind)) {
        return path;
    }
    let mut path = path.into_os_string();
    path.push(".");
    path.push(kind);
    path.into()
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::with_extension;

    #[test]
    fn a_file_is_always_a_wav() {
        for (written, saved) in [("a.wav", "a.wav"), ("a.WAV", "a.WAV"), ("a", "a.wav"), ("a v1.5", "a v1.5.wav")] {
            assert_eq!(with_extension(PathBuf::from(written), "wav"), PathBuf::from(saved));
        }
    }
}
