//! What other programs need of the window: Windows' media controls, the buttons over the taskbar and
//! the window's title. The player says what each of them shows (`nemora_shell::music::Errand`).

use gpui_kit::{Context, Window, WindowAppearance};
use nemora_app::outside::taskbar;
use nemora_shell::music::Errand;

use crate::player::Live;
use crate::shell::Shell;

/// Does the player's errands on the window's thread for as long as both are there.
pub fn serve(live: &Live, window: &mut Window, cx: &mut Context<Shell>) {
    cx.observe_window_appearance(window, |shell, window, _| shell.follow_system(window)).detach();
    live.system_dark(is_dark(window));

    let (errands, keys, profile) = (live.errands(), live.keys(), live.profile().to_owned());
    #[cfg(windows)]
    let owner = crate::reveal::hwnd(window);
    cx.spawn_in(window, async move |_, cx| {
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
                // The pages and the notices come with their surfaces (docs/gpui/05-ui-port.md, U2).
                Errand::Open(_) | Errand::Notice(_) => log::info!("an agent: {errand:?}"),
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
