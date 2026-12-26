//! What the window is told and asked for from outside it: by the player and the core (notices), by
//! agents (pages, notices) and for Windows (the media controls and the buttons over the taskbar; the
//! player says what each of them shows, `nemora_shell::music::Errand`).

use std::time::Duration;

use gpui_kit::{App, Context, Window, WindowAppearance};
use nemora_app::notices::Notice;
use nemora_app::outside::taskbar;
use nemora_shell::music::Errand;

use crate::layers::{Prompts, notices};
use crate::navigation::Page;
use crate::parts::Parts;
use crate::player::News;
use crate::prompts::unplayable;
use crate::shell::Shell;
use crate::theme::Appearance;
use crate::words::Words;

/// Does what is asked and shows what is told, on the window's thread, for as long as the window and
/// the player are both there.
pub fn serve(parts: &Parts, window: &mut Window, cx: &mut Context<Shell>) {
    let Some(live) = parts.live(cx) else { return };
    live.system_dark(is_dark(window));
    live.go_on_with_jobs(cx);

    let (news, keys, profile) = (live.news(), live.keys(), live.profile().to_owned());
    let (board, shelf, cloud) = (parts.notices.downgrade(), parts.shelf.downgrade(), parts.cloud.downgrade());
    follow_windows(parts, window, cx);
    cx.observe_window_appearance(window, |shell, window, cx| {
        if let Some(live) = shell.deck().read(cx).live() {
            live.system_dark(is_dark(window));
        }
        follow_windows(shell.parts(), window, cx);
    })
    .detach();
    #[cfg(windows)]
    let owner = crate::reveal::hwnd(window);
    cx.spawn_in(window, async move |shell, cx| {
        let mut agents_said = 0_u64;
        // The calls to Windows are made between GPUI's own turns: they may let the window's
        // messages through before they return.
        while let Ok(news) = news.recv().await {
            let errand = match news {
                News::Errand(errand) => errand,
                News::Message(message) => {
                    let _ = board.update(cx, |board, cx| board.message(message, cx));
                    continue;
                }
                News::Told(told) => {
                    let _ = board.update(cx, |board, cx| {
                        let notice = notices::of_player(&told, cx.global::<Words>());
                        board.show(notice, cx);
                    });
                    continue;
                }
                News::Changed(kinds) => {
                    if kinds.iter().any(|kind| kind == "songs/likes") {
                        let _ = shell.update(cx, |shell, cx| {
                            if let Some(live) = shell.deck().read(cx).live() {
                                live.follow_heart();
                            }
                        });
                    }
                    let _ = shelf.update(cx, |shelf, cx| shelf.changed(kinds, cx));
                    continue;
                }
                News::Cloud => {
                    if let Ok(Some(notice)) = cloud.update(cx, |cloud, cx| cloud.follow(cx)) {
                        let _ = board.update(cx, |board, cx| board.show(notice, cx));
                    }
                    continue;
                }
                News::Unplayable(why) => {
                    log::warn!("a song cannot be played: {why:?}");
                    let _ = cx.update(|window, cx| {
                        Prompts::show(unplayable::prompt(why.as_deref()), window, cx);
                        let notice = unplayable::notice(cx.global::<Words>());
                        let _ = board.update(cx, |board, cx| board.show(notice, cx));
                    });
                    continue;
                }
            };
            match errand {
                Errand::Media(now) => nemora_shell::smtc::smtc_update(
                    &keys,
                    #[cfg(windows)]
                    || owner,
                    &profile,
                    now.map(Into::into),
                ),
                #[cfg(windows)]
                Errand::Taskbar(taskbar::Request::Buttons(buttons)) => {
                    let Some(owner) = owner else { continue };
                    let keys = keys.clone();
                    let click = Box::new(move |event: &str| nemora_shell::Events::emit(&keys, event, ()));
                    if let Err(error) = nemora_shell::taskbar::set(owner, click, buttons.into()) {
                        log::warn!("the taskbar's buttons: {error}");
                    }
                }
                // The view writes the song into `document.title`, which Tauri never carries to the
                // window: the web build's window is called Nemora whatever plays, and so is this one.
                Errand::Taskbar(taskbar::Request::Title(_)) => {}
                Errand::Open(asked) => {
                    let Some(page) = Page::from_view(asked.title, asked.data.as_ref()) else {
                        log::warn!("an agent opens a page that is not there: {asked:?}");
                        continue;
                    };
                    let _ = shell.update(cx, |shell, cx| {
                        shell.navigation().update(cx, |navigation, cx| navigation.open(page, cx));
                    });
                }
                Errand::Notice(said) => {
                    agents_said += 1;
                    let mut notice = Notice::new(format!("agent-{agents_said}"), said.text).icon(said.icon);
                    notice.duration = Some(Duration::from_millis(said.duration_ms.into()));
                    let _ = board.update(cx, |board, cx| board.show(notice, cx));
                }
                #[cfg(not(windows))]
                Errand::Taskbar(_) => {}
            }
        }
    })
    .detach();
}

/// A theme that goes with Windows' is as Windows is now.
fn follow_windows(parts: &Parts, window: &Window, cx: &mut App) {
    let look = parts.look.read(cx);
    let appearance = if is_dark(window) { Appearance::Dark } else { Appearance::Light };
    if look.follows_windows() && look.appearance() != appearance {
        parts.choose_theme(appearance, true, cx);
    }
}

/// Whether Windows shows applications dark.
pub fn is_dark(window: &Window) -> bool {
    matches!(window.appearance(), WindowAppearance::Dark | WindowAppearance::VibrantDark)
}
