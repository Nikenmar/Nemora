//! What only the repository of Nemora Cloud Sync still has: songs that are on no device, and those that
//! were deleted everywhere and can come back for a while.

use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use nemora_app::cloud::Order;
use nemora_app::cloud::music::{Load, Music, Stored};
use nemora_core::sync::music::KEPT_FOR;
use nemora_i18n::Options;

use super::cloud::{Cloud, row, said, small};
use super::cloud_music::{told, weight};
use crate::css::tw;
use crate::layers::Prompts;
use crate::primitives::link::cut;
use crate::primitives::{Button, Size, Variant, text};
use crate::prompts::confirm;
use crate::theme::Tokens;
use crate::words::Words;

/// Of a longer list the rest is only counted.
const LISTED: usize = 50;
const DAY: i64 = 86_400_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum List {
    Alone,
    Bin,
}

impl List {
    fn key(self) -> &'static str {
        match self {
            Self::Alone => "alone",
            Self::Bin => "bin",
        }
    }
}

pub fn stored(cloud: &Cloud, music: &Music, t: &Tokens, cx: &Context<Cloud>) -> Option<Div> {
    if music.stored.songs == 0 && music.bin.is_empty() {
        return None;
    }
    let words = cx.global::<Words>();
    let all = (music.stored.songs > 0).then(|| told("stored", weight(music.stored, words), words, t));
    let list = |list, songs: &[Stored]| (!songs.is_empty()).then(|| group(cloud, list, songs, t, cx));
    let groups = list(List::Alone, &music.alone).into_iter().chain(list(List::Bin, &music.bin));
    Some(div().mt(tw(5.0)).children(all).children(groups))
}

fn load(songs: &[Stored]) -> Load {
    Load { songs: songs.len(), bytes: songs.iter().map(|song| song.size).sum() }
}

fn group(cloud: &Cloud, list: List, songs: &[Stored], t: &Tokens, cx: &Context<Cloud>) -> Div {
    let (words, key) = (cx.global::<Words>(), list.key());
    let is_open = cloud.open_list == Some(list);
    let what = Options::new().text("what", weight(load(songs), words));
    let show = Button::new(SharedString::from(format!("cloud-{key}-show")))
        .label(words.t(if is_open { "cloudSync.music.hide" } else { "cloudSync.music.show" }))
        .size(Size::Small)
        .on_click(cx.listener(move |cloud, _, _, cx| {
            cloud.open_list = (!is_open).then_some(list);
            cx.notify();
        }));
    let all: Vec<String> = songs.iter().map(|song| song.song.clone()).collect();
    let for_all = match list {
        List::Alone => row(),
        List::Bin => row()
            .child(ask(cloud, "cloud-bin-restore-all", "restoreAll", Order::Restore(all.clone()), words))
            .child(for_good("cloud-bin-empty", "empty", cloud, songs, words)),
    };
    let rows = songs.iter().take(LISTED).map(|song| line(cloud, list, song, words, t));
    let more = songs.len().saturating_sub(LISTED);
    let more = (more > 0).then(|| told("andMore", words.count("common.songWithCount", more).to_string(), words, t));
    let head = text(words.with(&format!("cloudSync.music.{key}"), &what), 13.5, 18.0, 400.0, t.ink);
    div()
        .mt(tw(4.0))
        .child(head)
        .child(said(&format!("cloudSync.music.{key}Hint"), t, cx).mt(tw(1.0)))
        .child(row().mt(tw(2.0)).child(show).child(for_all))
        .when(is_open, |group| {
            group.child(div().mt(tw(2.0)).flex().flex_col().gap(tw(1.0)).children(rows).children(more))
        })
}

fn line(cloud: &Cloud, list: List, song: &Stored, words: &Words, t: &Tokens) -> Div {
    let mut about = weight(Load { songs: 0, bytes: song.size }, words);
    let one = vec![song.song.clone()];
    let id = |what: &str| SharedString::from(format!("cloud-{what}-{}", song.song));
    let buttons = match list {
        List::Alone => row().child(ask(cloud, id("delete"), "delete", Order::DeleteEverywhere(one), words)),
        List::Bin => {
            let left = (song.at + KEPT_FOR - nemora_core::time::now_ms()).max(0) / DAY + 1;
            let time = words.count("time.dayWithCount", left.min(KEPT_FOR / DAY) as usize).to_string();
            let left = words.with("cloudSync.music.isLeft", &Options::new().text("time", time));
            about = format!("{about} · {left}");
            row().child(ask(cloud, id("restore"), "restore", Order::Restore(one), words))
        }
    };
    div()
        .flex()
        .items_center()
        .gap(tw(3.0))
        .child(cut(text(song.name.clone(), 13.5, 18.0, 400.0, t.ink)).flex_1())
        .child(small(about, t).flex_none())
        .child(buttons.flex_none())
}

fn ask(cloud: &Cloud, id: impl Into<ElementId>, words_of_it: &str, order: Order, words: &Words) -> Button {
    let service = cloud.parts.cloud.clone();
    Button::new(id)
        .label(words.t(&format!("cloudSync.music.{words_of_it}")))
        .size(Size::Small)
        .on_click(move |_, _, cx| service.update(cx, |cloud, cx| cloud.order(order.clone(), cx)))
}

/// Asks once more: nobody can bring these back.
fn for_good(id: &'static str, label: &str, cloud: &Cloud, songs: &[Stored], words: &Words) -> Button {
    let service = cloud.parts.cloud.clone();
    let (label, title) = (words.t(&format!("cloudSync.music.{label}")), words.t("cloudSync.music.forGood"));
    let what = Options::new().text("what", weight(load(songs), words));
    let hint = words.with("cloudSync.music.forGoodHint", &what);
    let order = Order::EmptyBin(songs.iter().map(|song| song.song.clone()).collect());
    let button = Button::new(id).label(label.clone()).size(Size::Small).variant(Variant::Ghost);
    button.on_click(move |_, window, cx| {
        let (service, order) = (service.clone(), order.clone());
        let prompt = confirm::prompt(title.clone(), hint.clone(), label.clone(), move |_, cx| {
            service.update(cx, |cloud, cx| cloud.order(order.clone(), cx));
        });
        Prompts::show(prompt, window, cx);
    })
}
