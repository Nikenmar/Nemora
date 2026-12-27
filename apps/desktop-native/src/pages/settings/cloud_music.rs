//! The music of Nemora Cloud Sync: whether it goes from here, what comes here and where to, and how
//! far it is.

use std::path::PathBuf;

use gpui_kit::*;
use nemora_app::cloud::music::{Load, Moving, Music, Way, Weighed};
use nemora_app::cloud::{Order, Status, Wish};
use nemora_core::{playlists, settings};
use nemora_i18n::Options;

use super::cloud::{Cloud, row, said, small, title, wrong};
use super::cloud_bin::stored;
use super::placed;
use super::storage::size_words;
use crate::css::{css, tw};
use crate::layers::{Menu, MenuItem};
use crate::primitives::link::cut;
use crate::primitives::{Button, Checkbox, Dropdown, Segmented, busy, icon, tabular, text};
use crate::shelf;
use crate::theme::Tokens;
use crate::words::Words;

/// A repository above this is more than GitHub advises.
const ADVISED: u64 = 10 << 30;
/// How many of the songs that did not go are named.
const SHOWN: usize = 5;

/// What the music can be chosen by, and the folders it can be put into.
#[derive(Default)]
pub struct Lists {
    /// The id and the name of each.
    playlists: Vec<(String, SharedString)>,
    folders: Vec<PathBuf>,
}

impl Cloud {
    pub(super) fn read_lists(&mut self, cx: &mut Context<Self>) {
        let read = |reader: &shelf::Reader| {
            reader.db(|db| {
                let playlists = playlists::list(db)?.into_iter().map(|list| (list.id, list.name.into())).collect();
                let folders = settings::music_folders(db)?.into_iter().map(|folder| folder.path).collect();
                Ok(Lists { playlists, folders })
            })
        };
        let shelf = self.parts.shelf.clone();
        self._reading = shelf::ask(self, &shelf, cx, read, |cloud, lists, cx| {
            match lists {
                Ok(lists) => cloud.lists = lists,
                Err(error) => log::warn!("the lists to choose music by: {error}"),
            }
            cx.notify();
        });
    }

    fn turn(
        &self,
        id: impl Into<ElementId>,
        words: SharedString,
        is_on: bool,
        order: impl Fn(bool) -> Order + 'static,
    ) -> Checkbox {
        let cloud = self.parts.cloud.clone();
        Checkbox::new(id, is_on).label(words).on_change(move |is_on, _, cx| {
            let order = order(*is_on);
            cloud.update(cx, |cloud, cx| cloud.order(order, cx));
        })
    }
}

/// `24 songs · 1.2 GB`.
pub(super) fn weight(load: Load, words: &Words) -> String {
    let songs = words.count("common.songWithCount", load.songs);
    match load.bytes {
        0 => songs.to_string(),
        bytes if load.songs == 0 => size_words(bytes as f64, words),
        bytes => format!("{songs} · {}", size_words(bytes as f64, words)),
    }
}

/// A line of `cloudSync.music` that tells how much of something there is.
pub(super) fn told(key: &str, what: String, words: &Words, t: &Tokens) -> Div {
    small(words.with(&format!("cloudSync.music.{key}"), &Options::new().text("what", what)), t)
}

/// How long it still takes, no finer than anybody could trust.
fn time_left(seconds: u64, words: &Words) -> String {
    let (hours, minutes) = (seconds / 3600, seconds % 3600 / 60);
    let part = |unit: &str, count: u64| words.count(&format!("time.{unit}WithCount"), count as usize).to_string();
    match (hours, minutes) {
        (0, 0) => part("second", (seconds / 10 + 1) * 10),
        (0, minutes) => part("minute", minutes + 1),
        (hours, 0..=9) => part("hour", hours),
        (hours, minutes) => format!("{} {}", part("hour", hours), part("minute", minutes / 10 * 10)),
    }
}

pub fn music(cloud: &Cloud, status: &Status, t: &Tokens, cx: &Context<Cloud>) -> Div {
    let (music, words) = (&status.music, cx.global::<Words>());
    let weighed = music.weighed.clone().unwrap_or_default();
    let by_hand = (!status.is_automatic && (music.sends || music.wish != Wish::Nothing))
        .then(|| said("cloudSync.music.byHand", t, cx).mt(tw(3.0)));
    let failed = (!music.failed.is_empty()).then(|| {
        let count = words.count("common.songWithCount", music.failed.len()).to_string();
        let rows = music.failed.iter().take(SHOWN).map(|(name, why)| small(format!("{name}: {why}"), t));
        div().mt(tw(3.0)).child(told("failed", count, words, t)).children(rows)
    });
    div()
        .child(title("cloudSync.music.title", t, cx).mb(tw(1.0)))
        .child(said("cloudSync.music.hint", t, cx))
        .children(state(cloud, music, &weighed, t, cx).map(|state| state.mt(tw(3.0))))
        .children(by_hand)
        .children(failed)
        .children((music.doubted > 0).then(|| doubted(cloud, music, t, cx)))
        .children((weighed.different > 0 || is_told_of_edits(music, &weighed)).then(|| different(cloud, music, t, cx)))
        .child(giving(cloud, music, &weighed, words, t))
        .child(taking(cloud, music, &weighed, words, t))
        .children(stored(cloud, music, t, cx))
}

/// Files that are here have other tags elsewhere, and nothing is taken here by itself.
fn is_told_of_edits(music: &Music, weighed: &Weighed) -> bool {
    weighed.to_change > 0 && music.wish == Wish::Nothing
}

/// What moves, or why nothing does.
fn state(cloud: &Cloud, music: &Music, weighed: &Weighed, t: &Tokens, cx: &App) -> Option<Div> {
    let (words, is_wanted) = (cx.global::<Words>(), music.sends || music.wish != Wish::Nothing);
    let pause = |id, key, is_paused| {
        cloud.ask(id, key, Order::PauseMusic(is_paused), cx).icon(if is_paused { "pause" } else { "play_arrow" })
    };
    let line = |sign, key: &str| {
        row().child(icon(sign, 18.0, false, t.ink_dim)).child(text(words.t(key), 13.5, 18.0, 400.0, t.ink))
    };
    if music.is_paused && is_wanted {
        let resume = pause("cloud-music-resume", "cloudSync.music.resume", false);
        return Some(line("pause_circle", "cloudSync.music.isPaused").child(resume));
    }
    if let Some(moving) = &music.moving {
        let stop = (moving.way != Way::Looking).then(|| pause("cloud-music-pause", "cloudSync.music.pause", true));
        return Some(way(moving, stop, t, cx));
    }
    if let Some(problem) = &music.problem {
        return Some(wrong(problem, t, cx));
    }
    if music.waits {
        return Some(line("wifi_off", "cloudSync.music.waits"));
    }
    let same = (weighed.same > 0).then(|| words.count("common.songWithCount", weighed.same).to_string())?;
    let is_done = is_wanted && weighed.wanted.songs == 0 && (!music.sends || weighed.to_send.songs == 0);
    let sign =
        if is_done { icon("check_circle", 18.0, false, t.echo) } else { icon("library_music", 18.0, false, t.ink_dim) };
    let both = words.with("cloudSync.music.both", &Options::new().text("what", same));
    Some(row().child(sign).child(text(both, 13.5, 18.0, 400.0, t.ink)))
}

/// How far it is: a line of words, a bar and what is behind the words.
fn way(moving: &Moving, stop: Option<Button>, t: &Tokens, cx: &App) -> Div {
    let words = cx.global::<Words>();
    let key = match moving.way {
        Way::Looking => "looking",
        Way::Sending => "sending",
        Way::Taking => "taking",
        Way::Changing => "changing",
    };
    let head = row()
        .child(busy("cloud-music-at-work", 18.0, t.ink_dim))
        .child(text(words.t(&format!("cloudSync.music.{key}")), 13.5, 18.0, 400.0, t.ink).flex_1())
        .children(stop);
    if moving.all.songs == 0 {
        return head;
    }
    let of = |done: String, all: String| {
        words.with("cloudSync.music.progress", &Options::new().text("done", done).text("all", all)).to_string()
    };
    let songs = of(words.number(moving.done.songs as f64).into(), words.number(moving.all.songs as f64).into());
    let mut parts = vec![format!("{} {songs}", words.t("cloudSync.kinds.songs"))];
    let mut part_done = moving.done.songs as f64 / moving.all.songs as f64;
    if moving.all.bytes > 0 {
        let size = |bytes: u64| size_words(bytes as f64, words);
        parts.push(of(size(moving.done.bytes), size(moving.all.bytes)));
        part_done = moving.done.bytes as f64 / moving.all.bytes as f64;
        if moving.speed > 0 {
            parts.push(format!("{}/s", size(moving.speed)));
            let time = time_left((moving.all.bytes - moving.done.bytes) / moving.speed, words);
            parts.push(words.with("cloudSync.music.left", &Options::new().text("time", time)).to_string());
        }
    }
    let bar = div()
        .debug_selector(|| "cloud-music-bar".into())
        .my(tw(2.0))
        .h(css(4.0))
        .rounded_full()
        .overflow_hidden()
        .bg(t.surface_2)
        .child(div().h_full().rounded_full().bg(t.accent).w(relative(part_done.clamp(0.0, 1.0) as f32)));
    div().child(head).child(bar).child(tabular(small(parts.join(" · "), t)))
}

/// Many songs were deleted on another device: whether they go here too.
fn doubted(cloud: &Cloud, music: &Music, t: &Tokens, cx: &App) -> Div {
    let words = cx.global::<Words>();
    let what = Options::new().text("what", words.count("common.songWithCount", music.doubted).to_string());
    let said_so = text(words.with("cloudSync.music.doubted", &what), 13.5, 18.0, 400.0, t.ink);
    let keep = cloud.ask("cloud-music-stay", "cloudSync.music.stay", Order::DeleteHere(false), cx);
    let delete = cloud.ask("cloud-music-go", "cloudSync.music.go", Order::DeleteHere(true), cx);
    div()
        .mt(tw(4.0))
        .child(row().child(icon("delete", 18.0, false, t.ink_dim)).child(said_so))
        .child(said("cloudSync.music.doubtedHint", t, cx).mt(tw(1.0)))
        .child(row().mt(tw(2.0)).child(keep).child(delete))
}

fn different(cloud: &Cloud, music: &Music, t: &Tokens, cx: &App) -> Div {
    let words = cx.global::<Words>();
    let weighed = music.weighed.clone().unwrap_or_default();
    let count = weighed.different + if is_told_of_edits(music, &weighed) { weighed.to_change } else { 0 };
    let what = Options::new().text("what", words.count("common.songWithCount", count).to_string());
    let said_so = text(words.with("cloudSync.music.different", &what), 13.5, 18.0, 400.0, t.ink);
    let take = cloud.ask("cloud-music-theirs", "cloudSync.music.theirs", Order::Settle { is_mine: false }, cx);
    let keep = cloud.ask("cloud-music-mine", "cloudSync.music.mine", Order::Settle { is_mine: true }, cx);
    // Whoever sends nothing keeps their own by doing nothing.
    let keep = music.sends.then_some(keep);
    div()
        .mt(tw(4.0))
        .child(row().child(icon("edit", 18.0, false, t.ink_dim)).child(said_so))
        .child(said("cloudSync.music.differentHint", t, cx).mt(tw(1.0)))
        .child(row().mt(tw(2.0)).child(take).children(keep))
}

fn giving(cloud: &Cloud, music: &Music, weighed: &Weighed, words: &Words, t: &Tokens) -> Div {
    let turn = cloud.turn("cloud-music-send", words.t("cloudSync.music.send"), music.sends, Order::SendMusic);
    let left = (weighed.to_send.songs > 0).then(|| told("toSend", weight(weighed.to_send, words), words, t));
    let grows = weighed.to_send.bytes > 0 && weighed.to_send.bytes + weighed.away.bytes > ADVISED;
    let is_big = grows.then(|| small(words.t("cloudSync.music.isBig"), t));
    div()
        .mt(tw(1.0))
        .child(placed(turn))
        .child(div().ml(tw(9.0)).mt(tw(1.0)).flex().flex_col().gap(tw(1.0)).children(left).children(is_big))
}

fn taking(cloud: &Cloud, music: &Music, weighed: &Weighed, words: &Words, t: &Tokens) -> Div {
    let options = ["nothing", "everything", "chosen"].map(|key| words.t(&format!("cloudSync.music.{key}")));
    let at = match &music.wish {
        Wish::Nothing => 0,
        Wish::All => 1,
        Wish::Some { .. } => 2,
    };
    let service = cloud.parts.cloud.clone();
    let pick = Segmented::new("cloud-music-wish", options, at).small().on_pick(move |at, _, cx| {
        let wish = match at {
            0 => Wish::Nothing,
            1 => Wish::All,
            _ => Wish::Some { favorites: true, playlists: Vec::new() },
        };
        service.update(cx, |cloud, cx| cloud.order(Order::TakeMusic(wish), cx));
    });
    let load = |key, load: Load| (load.songs > 0).then(|| told(key, weight(load, words), words, t));
    let left = match music.wish {
        Wish::Nothing => load("away", weighed.away),
        _ => load("willTake", weighed.wanted),
    };
    div()
        .mt(tw(5.0))
        .child(text(words.t("cloudSync.music.take"), 13.5, 18.0, 400.0, t.ink).mb(tw(2.0)))
        .child(div().flex().child(pick))
        .children(chosen(cloud, music, words))
        .children(left.map(|left| left.mt(tw(2.0))))
        .children((music.wish != Wish::Nothing).then(|| folder(cloud, music, words, t)).flatten())
}

/// The favorites and the playlists, each to be ticked.
fn chosen(cloud: &Cloud, music: &Music, words: &Words) -> Option<Div> {
    let Wish::Some { favorites, playlists } = &music.wish else { return None };
    let kept = playlists.clone();
    let hearts = cloud.turn("cloud-music-favorites", words.t("cloudSync.music.favorites"), *favorites, move |is_on| {
        Order::TakeMusic(Wish::Some { favorites: is_on, playlists: kept.clone() })
    });
    let lists = cloud.lists.playlists.iter().map(|(id, name)| {
        let (favorites, kept, own) = (*favorites, playlists.clone(), id.clone());
        let name_of_it = ElementId::from(SharedString::from(format!("cloud-music-list-{id}")));
        cloud.turn(name_of_it, name.clone(), playlists.contains(id), move |is_on| {
            let mut playlists = kept.clone();
            playlists.retain(|id| *id != own);
            if is_on {
                playlists.push(own.clone());
            }
            Order::TakeMusic(Wish::Some { favorites, playlists })
        })
    });
    let all = std::iter::once(hearts).chain(lists);
    Some(div().mt(tw(3.0)).ml(tw(2.0)).flex().flex_wrap().gap_x(tw(6.0)).gap_y(tw(2.5)).children(all))
}

fn folder(cloud: &Cloud, music: &Music, words: &Words, t: &Tokens) -> Option<Div> {
    let shown = |path: &PathBuf| SharedString::from(path.to_string_lossy().into_owned());
    let into = music.folder.as_ref()?;
    let line = row().mt(tw(3.0)).child(small(words.t("cloudSync.music.folder"), t));
    if cloud.lists.folders.len() < 2 {
        return Some(line.child(cut(small(shown(into), t))));
    }
    let (folders, chosen, service) = (cloud.lists.folders.clone(), into.clone(), cloud.parts.cloud.clone());
    let pick = Dropdown::new("cloud-music-folder", "folder", shown(into)).menu(move || {
        Menu::new().items(folders.iter().map(|path| {
            let (order, service) = (Order::MusicInto(path.clone()), service.clone());
            MenuItem::new(shown(path), move |_, cx| service.update(cx, |cloud, cx| cloud.order(order.clone(), cx)))
                .checked(*path == chosen)
        }))
    });
    Some(line.child(pick))
}

#[cfg(test)]
mod tests {
    use super::{Load, Words, time_left, weight};

    #[test]
    fn the_time_left_is_told_roughly() {
        let words = Words::saved(Some("en"));
        for (seconds, said) in [
            (3, "10 seconds"),
            (47, "50 seconds"),
            (61, "2 minutes"),
            (3500, "59 minutes"),
            (3700, "1 hour"),
            (2 * 3600 + 47 * 60, "2 hours 40 minutes"),
        ] {
            assert_eq!(time_left(seconds, &words), said);
        }
        assert_eq!(weight(Load { songs: 1, bytes: 0 }, &words), "1 song");
        assert_eq!(weight(Load { songs: 24, bytes: 3 << 29 }, &words), "24 songs · 1.5 GB");
    }
}
