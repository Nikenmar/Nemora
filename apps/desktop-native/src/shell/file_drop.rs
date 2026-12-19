//! Files dragged onto the window from Explorer (`App.tsx`, `onSongDrop`). While they are over it,
//! the window says "Drop your song here"; a music file dropped plays as a file opened with Nemora,
//! another file gets `UnsupportedFileMessagePrompt`. 3.0.5 under WebView2 never had the path of a
//! dropped file, so it showed that prompt for every file; here the file plays. A dropped folder
//! opens the prompt that adds music folders with it already chosen, as the plan asks. Nemora's own
//! files on their way out of the window (`drag.rs`) are not its to take: nothing is said over them, and
//! let go there they go nowhere.

use gpui_kit::*;
use nemora_shell::dragout;

use crate::css::css;
use crate::layers::Prompts;
use crate::parts::Parts;
use crate::prompts;
use crate::system::arguments::is_music;
use crate::theme::Tokens;

/// "Drop your song here" over the whole window while files from outside are over it
/// (`after:content-["Drop_your_song_here"]` of the web build's root).
pub fn overlay(t: &Tokens) -> Div {
    div()
        .absolute()
        .inset_0()
        .flex()
        .items_center()
        .justify_center()
        .border(css(4.0))
        .border_dashed()
        .border_color(t.ink_dim)
        .bg(Rgba { a: 0.7, ..t.shade })
        .text_size(css(36.0))
        .line_height(css(40.0))
        .font_weight(FontWeight::MEDIUM)
        .text_color(t.on_media)
        .child("Drop your song here")
        .opacity(0.0)
        .drag_over::<ExternalPaths>(|style, _, _, _| if dragout::is_out() { style } else { style.opacity(1.0) })
}

/// Refuses Nemora's own files, so Windows shows that they cannot be let go here.
pub fn refuse_own(_: &DragMoveEvent<ExternalPaths>, window: &mut Window, _: &mut App) {
    if dragout::is_out() {
        window.prevent_default();
    }
}

/// What the dropped paths ask for.
pub fn dropped(paths: &ExternalPaths, parts: &Parts, window: &mut Window, cx: &mut App) {
    if dragout::is_out() {
        return;
    }
    let folders: Vec<String> =
        paths.paths().iter().filter(|path| path.is_dir()).map(|path| path.display().to_string()).collect();
    if !folders.is_empty() {
        let prompt = prompts::add_folders::prompt(folders, parts, cx);
        return Prompts::show(prompt, window, cx);
    }
    // The web build looks at the first file only.
    let Some(file) = paths.paths().first() else { return };
    if is_music(file) {
        if let Some(live) = parts.deck.read(cx).live() {
            live.open_file(file.display().to_string());
        }
    } else {
        Prompts::show(prompts::unsupported_file::prompt(&file.display().to_string()), window, cx);
    }
}
