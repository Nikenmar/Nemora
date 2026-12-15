//! `SmartListPage.tsx`: the mix of the day or a smart list, each song with why it is there.

use gpui_kit::*;
use nemora_app::for_you::{length_text, mix_summary, part_text, reason_text};
use nemora_shell::Host;
use nemora_shell::commands;
use nemora_shell::native::Native;

use super::PageView;
use crate::css::{css, tw};
use crate::parts::Parts;
use crate::picks::Picks;
use crate::player::Source;
use crate::playlists::notice;
use crate::primitives::scrollbar::Scroller;
use crate::primitives::{Button, EmptyState, TitleContainer, Variant, text};
use crate::shelf::{self, Changed};
use crate::song_list::{Plays, SongList};
use crate::songs;
use crate::theme::Tokens;
use crate::words::Words;

/// The name of the mix among the lists.
const MIX: &str = "mix";

pub struct SmartListPage {
    parts: Parts,
    /// The mix, or the name of a list.
    which: String,
    list: Entity<SongList>,
    /// The songs that were picked, each with why.
    picked: Vec<(String, SharedString)>,
    /// The day of the mix.
    day: String,
    /// What the mix is made of, in a few words.
    summary: Option<String>,
    is_stale: bool,
    is_read: bool,
    reading: Task<()>,
    scroll: Scroller,
}

impl SmartListPage {
    pub fn new(which: &str, parts: &Parts, cx: &mut Context<Self>) -> Self {
        cx.subscribe(&parts.shelf, |page, _, Changed(batch), cx| {
            if batch.songs_structural || batch.song_likes || batch.blacklist {
                page.is_stale = true;
                cx.notify();
            }
        })
        .detach();
        cx.observe(&parts.picks, |page, picks, cx| page.take(&picks, cx)).detach();
        parts.picks.update(cx, |picks, cx| if which == MIX { picks.load_mix(cx) } else { picks.load_lists(cx) });
        let mut page = Self {
            which: which.to_owned(),
            list: cx.new(|cx| SongList::new(parts, Plays::List(Source::SONGS), cx)),
            picked: Vec::new(),
            day: String::new(),
            summary: None,
            is_stale: false,
            is_read: false,
            reading: Task::ready(()),
            scroll: Scroller::default(),
            parts: parts.clone(),
        };
        page.take(&parts.picks.clone(), cx);
        page
    }

    /// Takes what is picked now.
    fn take(&mut self, picks: &Entity<Picks>, cx: &mut Context<Self>) {
        let (picks, texts) = (picks.read(cx), cx.global::<Words>().catalog());
        let picked: Vec<(String, SharedString)> = if self.which == MIX {
            let mix = picks.mix();
            self.day = mix.map(|mix| mix.day.clone()).unwrap_or_default();
            self.summary = mix.map(|mix| mix_summary(mix, texts));
            let songs = mix.into_iter().flat_map(|mix| mix.songs.iter().map(move |song| (song, mix)));
            songs.map(|(song, mix)| (song.song_id.clone(), part_text(song.part, mix, texts).into())).collect()
        } else {
            let entries = picks.list(&self.which).into_iter().flat_map(|list| &list.entries);
            entries.map(|entry| (entry.song_id.clone(), reason_text(&entry.reason, texts).into())).collect()
        };
        if !picked.is_empty() && self.picked != picked {
            if !self.picked.is_empty() {
                self.scroll.to_top();
            }
            self.picked = picked;
            self.is_stale = true;
        } else {
            self.is_read |= picks.is_read(&self.which) && self.picked.is_empty();
        }
        cx.notify();
    }

    fn read(&mut self, cx: &mut Context<Self>) {
        self.is_stale = false;
        let (shelf, picked) = (self.parts.shelf.clone(), self.picked.clone());
        self.reading = shelf::ask(
            self,
            &shelf,
            cx,
            move |reader| {
                let ids: Vec<String> = picked.iter().map(|(song, _)| song.clone()).collect();
                let songs = songs::by_ids(reader, &ids)?;
                let why = |id: &str| picked.iter().find(|(song, _)| song == id).map(|(_, why)| why.clone());
                let notes: Vec<SharedString> = songs.iter().map(|song| why(&song.id).unwrap_or_default()).collect();
                Ok((songs, notes))
            },
            |page, found, cx| {
                match found {
                    Ok((songs, notes)) => page.list.update(cx, |list, cx| {
                        list.show(songs, cx);
                        list.show_notes(notes, cx);
                    }),
                    Err(error) => log::warn!("a smart list: {error}"),
                }
                page.is_read = true;
                cx.notify();
            },
        );
    }

    fn title(&self, cx: &App) -> SharedString {
        let words = cx.global::<Words>();
        if self.which == MIX { words.t("forYou.mixTitle") } else { words.t(&format!("forYou.list.{}", self.which)) }
    }

    /// Makes a playlist of the songs that may be played.
    fn save(&self, cx: &mut Context<Self>) {
        let title = self.title(cx);
        let name =
            if self.which == MIX { format!("{title} {}", self.day).trim().to_owned() } else { title.to_string() };
        let songs = self.list.read(cx).playable();
        let create = {
            let name = name.clone();
            move |host: &Native| {
                let made = commands::playlist_create(host.clone(), host.app(), name, Some(songs), None)?;
                Ok(made["success"].as_bool().unwrap_or(false))
            }
        };
        self.parts.work("save a smart list", cx, create, move |made, parts, cx| {
            let words = cx.global::<Words>();
            let said = if made == Ok(true) {
                let said = words.with("forYou.saved", &nemora_i18n::Options::new().text("name", &*name));
                notice("smartListSaved", said).icon("done")
            } else {
                notice("smartListSaved", words.t("forYou.saveFailed")).icon("error")
            };
            parts.tell(said, cx);
        });
    }

    fn header(&self, cx: &mut Context<Self>) -> TitleContainer {
        let words = cx.global::<Words>();
        let is_empty = self.list.read(cx).playable().is_empty();
        let play = |id: &'static str, is_shuffled: bool| {
            let list = self.list.clone();
            Button::new(id).disabled(is_empty).on_click(move |_, _, cx| list.read(cx).play_all(is_shuffled, cx))
        };
        let all = play("play-all", false).label(words.t("common.playAll")).icon("play_arrow").variant(Variant::Primary);
        let mixed = play("play-shuffled", true).icon("shuffle").tooltip(words.t("common.shuffleAndPlay"));
        let save = Button::new("smart-list-save")
            .label(words.t("forYou.saveAsPlaylist"))
            .icon("playlist_add")
            .disabled(is_empty)
            .on_click(cx.listener(|page, _, _, cx| page.save(cx)));
        let header = TitleContainer::new(self.title(cx)).button(all);
        let header = if self.which == MIX {
            let picks = self.parts.picks.clone();
            let another = Button::new("new-mix")
                .label(words.t("forYou.newMix"))
                .icon("autorenew")
                .disabled(picks.read(cx).is_making())
                .on_click(move |_, _, cx| picks.update(cx, |picks, cx| picks.new_mix(cx)));
            header.button(another)
        } else {
            header
        };
        header.button(save).icon_button(mixed)
    }

    /// What the list is made of, how many songs it has and how long they play.
    fn about(&self, cx: &App) -> Div {
        let (t, words) = (cx.global::<Tokens>(), cx.global::<Words>());
        let songs = self.list.read(cx).songs();
        let seconds = songs.iter().map(|song| song.duration_ms as f64 / 1000.0).sum::<f64>();
        let mut said: Vec<String> = self.summary.iter().cloned().collect();
        said.push(words.count("forYou.songCount", songs.len()).to_string());
        if seconds > 0.0 {
            said.push(length_text(seconds, words.catalog()));
        }
        text(said.join(" · "), 12.0, 16.0, 400.0, t.ink_dim)
    }
}

impl PageView for SmartListPage {
    fn select_all(&mut self, cx: &mut Context<Self>) {
        self.list.update(cx, |list, cx| list.select_all(cx));
    }
}

impl Render for SmartListPage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.is_stale {
            self.read(cx);
        }
        let is_empty = self.list.read(cx).songs().is_empty();
        let page = div().flex().flex_col().pl(css(26.0)).pr(tw(4.0)).pt(tw(5.0)).pb(tw(8.0)).child(self.header(cx));
        if is_empty {
            let empty = EmptyState::new("brightness_empty", cx.global::<Words>().t("forYou.empty"));
            let room = div().flex_1().flex().flex_col().justify_center().children(self.is_read.then_some(empty));
            return div().size_full().child(page.size_full().child(room));
        }
        let content = page.child(self.about(cx).mt(tw(5.0)).mb(tw(4.0))).child(self.list.clone());
        div().size_full().child(self.scroll.show("smart-list-scroll", content, cx))
    }
}
