//! What other programs need of the window: Windows' media controls, the buttons over the taskbar and
//! the window's title. The player says what each of them shows (`nemora_shell::music::Errand`).

use gpui_kit::{Context, Entity, Window, WindowAppearance};
use nemora_app::outside::taskbar;
use nemora_shell::music::Errand;

use crate::deck::Deck;
use crate::navigation::Page;
use crate::shell::Shell;

/// Does the player's errands on the window's thread for as long as both are there.
pub fn serve(deck: &Entity<Deck>, window: &mut Window, cx: &mut Context<Shell>) {
    let Some(live) = deck.read(cx).live() else { return };
    live.system_dark(is_dark(window));

    let (errands, keys, profile) = (live.errands(), live.keys(), live.profile().to_owned());
    cx.observe_window_appearance(window, |shell, window, cx| {
        if let Some(live) = shell.deck().read(cx).live() {
            live.system_dark(is_dark(window));
        }
    })
    .detach();
    #[cfg(windows)]
    let owner = crate::reveal::hwnd(window);
    cx.spawn_in(window, async move |shell, cx| {
        // The calls to Windows are made between GPUI's own turns: they may let the window's
        // messages through before they return.
        while let Ok(errand) = errands.recv().await {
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
                Errand::Taskbar(taskbar::Request::Title(title)) => {
                    let _ = cx.update(|window, _| window.set_window_title(&title));
                }
                Errand::Open(asked) => {
                    let Some(page) = Page::from_view(asked.title, asked.data.as_ref()) else {
                        log::warn!("an agent opens a page that is not there: {asked:?}");
                        continue;
                    };
                    let _ = shell.update(cx, |shell, cx| {
                        shell.navigation().update(cx, |navigation, cx| navigation.open(page, cx));
                    });
                }
                // The notices come with their surface (docs/gpui/05-ui-port.md, U2).
                Errand::Notice(_) => log::info!("an agent: {errand:?}"),
                #[cfg(not(windows))]
                Errand::Taskbar(_) => {}
            }
        }
    })
    .detach();
}

/// Whether Windows shows applications dark.
pub fn is_dark(window: &Window) -> bool {
    matches!(window.appearance(), WindowAppearance::Dark | WindowAppearance::VibrantDark)
}
