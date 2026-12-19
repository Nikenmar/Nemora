//! `MusicFoldersPage/AddMusicFoldersPrompt.tsx`: the user chooses folders, looks them over and adds
//! them. The library takes a folder whole, so there is no choosing among those below it, as there was
//! in 1.x.

use gpui_kit::*;

use super::confirm::buttons;
use crate::covers::Stock;
use crate::css::{css, tw};
use crate::folders;
use crate::layers::{Prompt, Prompts};
use crate::motion::{Curve, Timing, glide, ms};
use crate::parts::Parts;
use crate::primitives::link::cut;
use crate::primitives::{Button, Checkbox, Variant, icon, text};
use crate::theme::Tokens;
use crate::words::Words;

const FADE: Timing = Timing::new(ms(150), Curve::Colour);

pub fn show(parts: &Parts, window: &mut Window, cx: &mut App) {
    let prompt = prompt(Vec::new(), parts, cx);
    Prompts::show(prompt, window, cx);
}

/// The dialog with these folders chosen already.
pub fn prompt(paths: Vec<String>, parts: &Parts, cx: &mut App) -> Prompt {
    let folders = paths.into_iter().map(|path| (path, true)).collect();
    let view = cx.new(|_| AddFolders { folders, choosing: None, parts: parts.clone() });
    Prompt::new(move |_, _| view.clone())
}

struct AddFolders {
    /// The folders and whether each is to be added.
    folders: Vec<(String, bool)>,
    /// The system's dialog is open.
    choosing: Option<Task<()>>,
    parts: Parts,
}

impl AddFolders {
    fn choose(&mut self, cx: &mut Context<Self>) {
        let asked = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: true,
            prompt: None,
            filters: Vec::new(),
        });
        self.choosing = Some(cx.spawn(async move |prompt, cx| {
            let chosen = asked.await.ok().and_then(Result::ok).flatten().unwrap_or_default();
            let _ = prompt.update(cx, |prompt, cx| {
                for path in chosen {
                    let path = path.to_string_lossy().into_owned();
                    if !prompt.folders.iter().any(|(known, _)| *known == path) {
                        prompt.folders.push((path, true));
                    }
                }
                prompt.choosing = None;
                cx.notify();
            });
        }));
        cx.notify();
    }

    fn add(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let chosen = self.folders.iter().filter(|(_, is_chosen)| *is_chosen).map(|(path, _)| path.clone()).collect();
        folders::add(chosen, &self.parts, cx).detach();
        Prompts::dismiss(window, cx);
    }

    fn row(
        &self,
        at: usize,
        path: &str,
        is_chosen: bool,
        t: &Tokens,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let turn = cx.listener(move |prompt: &mut Self, _: &bool, _, cx| {
            if let Some((_, is_chosen)) = prompt.folders.get_mut(at) {
                *is_chosen = !*is_chosen;
                cx.notify();
            }
        });
        let picture = self.parts.covers.picture(None, Stock::Folder, px(0.0));
        // `transition-opacity`: an unchosen folder fades over 150 ms.
        let shown = if is_chosen { 1.0 } else { 0.3 };
        let shown = glide(SharedString::from(format!("add-folder-row-{at}")), shown, FADE, window, cx);
        // `SelectableFolder.tsx`, whose second line counts the folders and songs below it; with the
        // 2.0 library both are always 0 there, so the folder's path stands in its place.
        div()
            .flex()
            .items_center()
            .p(tw(4.0))
            .rounded(css(6.0))
            .bg(t.surface_2)
            .opacity(shown)
            .child(Checkbox::new(("add-folder-check", at), is_chosen).on_change(turn))
            .child(div().flex_none().ml(tw(4.0)).size(tw(8.0)).child(picture))
            .child(
                div()
                    .ml(tw(4.0))
                    .flex_1()
                    .min_w_0()
                    .child(cut(text(folders::split(path).1.to_owned(), 13.5, 18.0, 400.0, t.ink)))
                    .child(cut(text(path.to_owned(), 12.0, 16.0, 400.0, t.ink.opacity(0.5)))),
            )
            .into_any_element()
    }
}

impl Render for AddFolders {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (t, words) = (cx.global::<Tokens>().clone(), cx.global::<Words>().clone());
        let say = |key: &str| words.t(&format!("addMusicFoldersPrompt.{key}"));
        let title = div()
            .flex()
            .items_center()
            .gap(tw(2.0))
            .pr(tw(4.0))
            .child(icon("create_new_folder", 36.0, false, t.ink))
            .child(text(say("title"), 20.0, 26.0, 600.0, t.ink));
        let content = div().child(title);
        let choose = Button::new("choose-folders")
            .label(say("chooseFolders"))
            .icon("folder")
            .pending(true)
            .disabled(self.choosing.is_some())
            .on_click(cx.listener(|prompt, _, _, cx| prompt.choose(cx)));
        if self.folders.is_empty() {
            let line = |key: &str| text(say(key), 13.5, 18.0, 400.0, t.ink_dim).whitespace_normal().text_center();
            return content.child(
                div()
                    .mt(tw(8.0))
                    .py(tw(8.0))
                    .flex()
                    .flex_col()
                    .items_center()
                    .child(icon("folder_open", 48.0, false, t.ink_dim))
                    .child(line("emptyMessage1").mt(tw(4.0)))
                    .child(line("emptyMessage2"))
                    .child(div().mt(tw(4.0)).child(choose)),
            );
        }
        let chosen = self.folders.iter().filter(|(_, is_chosen)| *is_chosen).count();
        let folders = self.folders.clone();
        let rows: Vec<_> = folders
            .iter()
            .enumerate()
            .map(|(at, (path, is_chosen))| self.row(at, path, *is_chosen, &t, window, cx))
            .collect();
        let cancel = Button::new("add-folders-cancel")
            .label(words.t("common.cancel"))
            .icon("close")
            .on_click(|_, window, cx| Prompts::dismiss(window, cx));
        let add = Button::new("add-folders")
            .label(say("addSelectedFolders"))
            .icon("done")
            .variant(Variant::Primary)
            .disabled(chosen == 0)
            .on_click(cx.listener(|prompt, _, window, cx| prompt.add(window, cx)));
        let add = if chosen == 0 { add.tooltip(say("noFoldersSelected")) } else { add };
        // 3.0.5 counts the chosen folders below them too, which the 2.0 library never lists.
        let count = div()
            .flex()
            .mr(tw(4.0))
            .child(text(words.count("folder.selectedParentFolderCount", chosen), 14.0, 20.0, 400.0, t.echo))
            .child(text("\u{2022}", 14.0, 20.0, 400.0, t.echo).mx(tw(2.0)))
            .child(text(words.count("folder.selectedDirectoryCount", 0), 14.0, 20.0, 400.0, t.echo));
        content
            .child(div().mt(tw(8.0)).flex().flex_col().gap(tw(2.0)).children(rows))
            .child(buttons().mt(tw(10.0)).child(count).child(cancel).child(add))
    }
}
