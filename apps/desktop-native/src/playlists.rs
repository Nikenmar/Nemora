//! What the user does to playlists from their cards, their pages and the dialogs: the files are asked
//! for here, the core does the work, and the notices say what came of it.

use std::path::{Path, PathBuf};
use std::time::Duration;

use gpui_kit::{App, PathPromptOptions, Task};
use nemora_app::notices::{Message, Notice};
use nemora_app::sound::without_refused;
use nemora_shell::native::Native;
use nemora_shell::{Host, commands};

use crate::parts::Parts;
use crate::words::Words;

/// What a picture may be, as `getImgFileLocation` offers them.
const PICTURES: (&str, &str) = ("Images", "*.jpg;*.jpeg;*.webp;*.png");
const LISTS: [(&str, &str); 2] = [("M3U8 Files", "*.m3u8;*.m3u"), ("All Files", "*.*")];

/// A notice that stays for five seconds, as those about playlists do.
pub fn notice(id: &str, words: impl Into<String>) -> Notice {
    let mut notice = Notice::new(id, words);
    notice.duration = Some(Duration::from_secs(5));
    notice
}

/// The file the user chooses, if any.
pub fn ask_file(kinds: &[(&'static str, &'static str)], cx: &App) -> impl Future<Output = Option<PathBuf>> + use<> {
    let asked = cx.prompt_for_paths(PathPromptOptions {
        files: true,
        directories: false,
        multiple: false,
        prompt: None,
        filters: kinds.iter().map(|(name, pattern)| ((*name).into(), (*pattern).into())).collect(),
    });
    async move { asked.await.ok()?.ok()??.into_iter().next() }
}

/// The picture the user chooses, if any.
pub fn ask_picture(cx: &App) -> impl Future<Output = Option<PathBuf>> + use<> {
    ask_file(&[PICTURES], cx)
}

/// The view's word that nothing was chosen.
fn told_nothing_chosen(parts: &Parts, cx: &mut App) {
    let message = Message { code: "DESTINATION_NOT_SELECTED".to_owned(), data: None };
    parts.notices.update(cx, |board, cx| board.message(message, cx));
}

/// Asks for a picture and gives it to the playlist.
pub fn change_artwork(playlist: String, parts: &Parts, cx: &mut App) {
    let (asked, parts) = (ask_picture(cx), parts.clone());
    cx.spawn(async move |cx| {
        let Some(picture) = asked.await else { return };
        let path = picture.to_string_lossy().into_owned();
        cx.update(|cx| {
            let change = move |host: &Native| commands::playlist_set_artwork(host.clone(), host.app(), playlist, path);
            parts.work("a playlist's picture", cx, change, |done, parts, cx| {
                let said = match done {
                    Ok(_) => notice(
                        "PlaylistArtworkUpdateSuccessful",
                        cx.global::<Words>().t("playlist.playlistArtworkUpdateSuccess"),
                    )
                    .icon("done"),
                    Err(error) => notice("PlaylistArtworkUpdateFailed", error).icon("error"),
                };
                parts.tell(said, cx);
            });
        });
    })
    .detach();
}

/// Asks for an M3U file and makes a playlist of it; the core says how that went.
pub fn import(parts: &Parts, cx: &mut App) -> Task<()> {
    let (asked, parts) = (ask_file(&LISTS, cx), parts.clone());
    cx.spawn(async move |cx| {
        let Some(file) = asked.await else { return cx.update(|cx| told_nothing_chosen(&parts, cx)) };
        let path = file.to_string_lossy().into_owned();
        let work = cx.update(|cx| {
            let import = move |host: &Native| commands::playlist_import(host.clone(), host.app(), path);
            parts.live(cx).map(|live| live.work("import a playlist", cx, import))
        });
        if let Some(work) = work {
            let _ = work.await;
        }
    })
}

/// Writes the playlist to an M3U8 file where the user says; the core says how that went.
pub fn export(playlist: String, name: &str, parts: &Parts, cx: &mut App) {
    let proposed = format!("{}.m3u8", without_refused(name));
    let asked = cx.prompt_for_new_path(Path::new(""), Some(&proposed));
    let parts = parts.clone();
    cx.spawn(async move |cx| {
        let Ok(Ok(Some(file))) = asked.await else { return cx.update(|cx| told_nothing_chosen(&parts, cx)) };
        let path = crate::sound_file::with_extension(file, "m3u8").to_string_lossy().into_owned();
        cx.update(|cx| {
            let export = move |host: &Native| commands::playlist_export(host.clone(), host.app(), playlist, path);
            parts.work("export a playlist", cx, export, |_, _, _| {});
        });
    })
    .detach();
}
