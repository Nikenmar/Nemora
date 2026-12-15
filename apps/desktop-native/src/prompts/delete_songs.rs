//! `SongsPage/DeleteSongsFromSystemConfrimPrompt.tsx`: the files that go, to the recycle bin or for
//! good, before they do.

use std::time::Duration;

use gpui_kit::*;
use nemora_app::notices::Notice;
use nemora_i18n::{Options, Value};

use super::confirm::{body, buttons, red_button, title};
use crate::css::tw;
use crate::layers::{Prompt, Prompts};
use crate::parts::Parts;
use crate::player::SongFile;
use crate::primitives::{Checkbox, text};
use crate::theme::Tokens;
use crate::words::Words;

/// Opens the dialog about the files of these songs.
pub fn ask(songs: Vec<String>, parts: &Parts, window: &mut Window, cx: &mut App) {
    let Some(live) = parts.live(cx) else { return };
    let files = live.files(&songs);
    if files.is_empty() {
        return;
    }
    Prompts::show(prompt(files, parts, cx), window, cx);
}

pub fn prompt(files: Vec<SongFile>, parts: &Parts, cx: &mut App) -> Prompt {
    let parts = parts.clone();
    let view = cx.new(|_| DeleteSongs { files, parts, is_for_good: false, is_under_way: false });
    Prompt::new(move |_, _| view.clone())
}

struct DeleteSongs {
    files: Vec<SongFile>,
    parts: Parts,
    /// Past the recycle bin.
    is_for_good: bool,
    is_under_way: bool,
}

impl DeleteSongs {
    fn delete(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_under_way {
            return;
        }
        let Some(live) = self.parts.live(cx) else { return };
        let deleted = live.delete(self.files.clone(), self.is_for_good);
        self.is_under_way = true;
        cx.notify();
        let (count, is_for_good) = (self.files.len(), self.is_for_good);
        let prompt = cx.weak_entity();
        let window = window.window_handle();
        self.parts.after(deleted, cx, move |deleted, parts, cx| {
            let words = cx.global::<Words>();
            let (id, said, icon) = match &deleted {
                Ok(()) => {
                    let key = if is_for_good { "songPermanentlyDeleted" } else { "songMovedToBin" };
                    let said = words.count(&format!("deleteSongFromSystemConfirmPrompt.{key}"), count);
                    ("songRemoved", said, "done_all")
                }
                Err(why) => ("songRemovalFailed", why.clone().into(), "warning"),
            };
            let mut notice = Notice::new(id, said).icon(icon);
            notice.duration = Some(Duration::from_secs(5));
            parts.tell(notice, cx);
            // The dialog stays when the files did. It may have been closed meanwhile, and another
            // one opened: that one is left alone.
            let is_there = prompt.update(cx, |prompt, cx| {
                prompt.is_under_way = false;
                cx.notify();
            });
            if deleted.is_ok() && is_there.is_ok() {
                let _ = window.update(cx, |_, window, cx| Prompts::dismiss(window, cx));
            }
        });
    }
}

impl Render for DeleteSongs {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (t, words) = (cx.global::<Tokens>(), cx.global::<Words>());
        let options = Options::new()
            .with("count", Value::Number(self.files.len() as f64))
            .text("title", self.files.first().map_or("", |file| &file.title));
        let say = |key: &str| words.with(&format!("deleteSongFromSystemConfirmPrompt.{key}"), &options);
        let files = self.files.iter().map(|file| {
            let path = file.path.to_string_lossy().into_owned();
            text(format!("•  {path}"), 13.5, 20.0, 300.0, t.ink).whitespace_normal()
        });
        div()
            .child(title(say("title"), t))
            // 3.0.5 repeats the title here.
            .child(body(say("message"), t))
            .child(
                div()
                    .mt(tw(4.0))
                    .child(body(say("modificationNotice"), t))
                    .child(div().ml(tw(4.0)).mt(tw(1.0)).children(files)),
            )
            .child(
                div().mt(tw(4.0)).flex().child(
                    Checkbox::new("delete-for-good", self.is_for_good)
                        .label(say("permanentlyDeleteFromSystem"))
                        .disabled(self.is_under_way)
                        .on_change(cx.listener(|prompt, is_for_good, _, cx| {
                            prompt.is_for_good = *is_for_good;
                            cx.notify();
                        })),
                ),
            )
            .child(
                buttons().mt(tw(6.0)).child(
                    red_button("delete-songs", say("deleteSong"))
                        .pending(true)
                        .disabled(self.is_under_way)
                        .on_click(cx.listener(|prompt, _, window, cx| prompt.delete(window, cx))),
                ),
            )
    }
}
