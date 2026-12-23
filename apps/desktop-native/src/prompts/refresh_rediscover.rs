//! `PlaylistsInfoPage/RefreshRediscoverPrompt.tsx`: how long a loved song must not have been heard
//! for Rediscover to bring it back.

use gpui_kit::*;
use nemora_shell::native::Native;
use nemora_shell::{Host, commands};

use super::confirm::{body, buttons, title};
use crate::css::tw;
use crate::layers::{Prompt, Prompts};
use crate::parts::Parts;
use crate::playlists::notice;
use crate::primitives::{Button, Dropdown};
use crate::theme::Tokens;
use crate::words::Words;

/// The days there are to choose from.
const DAYS: [&str; 3] = ["30", "60", "90"];

pub fn prompt(parts: &Parts, cx: &mut App) -> Prompt {
    let view = cx.new(|_| RefreshRediscover { days: DAYS[0], parts: parts.clone() });
    Prompt::new(move |_, _| view.clone())
}

/// Makes another Rediscover for today; `then` hears how many songs are in it.
fn refresh(days: Option<i64>, parts: &Parts, cx: &App, then: impl FnOnce(usize, &Parts, &mut App) + 'static) {
    let refresh = move |host: &Native| {
        commands::rediscover_refresh(host.clone(), host.app(), days, nemora_shell::clock::local_day())
    };
    parts.work("refresh Rediscover", cx, refresh, |done, parts, cx| {
        if let Ok(done) = done {
            then(done.count, parts, cx);
        }
    });
}

struct RefreshRediscover {
    days: &'static str,
    parts: Parts,
}

impl Render for RefreshRediscover {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (t, words) = (cx.global::<Tokens>(), cx.global::<Words>());
        let named = |days: &str| words.t(&format!("playlistsPage.rediscoverThreshold{days}"));
        let prompt = cx.weak_entity();
        let days = Dropdown::new("rediscover-days", "tune", named(self.days)).choices(
            DAYS.map(|days| (named(days), days)).to_vec(),
            self.days,
            move |days, _, cx| {
                let _ = prompt.update(cx, |prompt, cx| {
                    prompt.days = days;
                    cx.notify();
                });
            },
        );
        let refresh = Button::new("rediscover-refresh")
            .label(words.t("playlistsPage.refreshRediscover"))
            .icon("refresh")
            .tall(40.0)
            .wide(192.0)
            .on_click(cx.listener(|prompt, _, window, cx| {
                Prompts::dismiss(window, cx);
                refresh(prompt.days.parse().ok(), &prompt.parts, cx, |count, parts, cx| {
                    let said = cx.global::<Words>().count("playlistsPage.rediscoverRefreshSuccess", count);
                    parts.tell(notice("rediscoverRefreshed", said).icon("refresh"), cx);
                });
            }));
        div()
            .child(title(words.t("playlistsPage.refreshRediscoverTitle"), t).mb(tw(4.0)))
            .child(body(words.t("playlistsPage.refreshRediscoverHint"), t).mb(tw(2.0)))
            // The chip fills its row up to the widest it may be.
            .child(div().flex().flex_col().pl(tw(2.0)).child(days))
            .child(buttons().mt(tw(8.0)).child(refresh))
    }
}
