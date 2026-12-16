//! `SongLyricsEditorInput.tsx`: the lyrics of a song with the times of its lines and without them.

use std::sync::Arc;

use gpui_kit::base::input::{InputEvent, Textarea, TextareaState};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use nemora_app::lyrics::{LyricsLineText, LyricsSession, LyricsType, StoredLyrics, parse_lyrics};
use nemora_core::lyrics;

use super::picker::warning;
use crate::css::{css, css_line, tw};
use crate::layers::Tip;
use crate::navigation::Page;
use crate::parts::Parts;
use crate::playlists::notice;
use crate::primitives::text_field::colors;
use crate::primitives::{Button, Rich, Variant, icon};
use crate::prompts::open_link;
use crate::tags::{Tags, lyrics_online, names};
use crate::theme::Tokens;
use crate::words::Words;

/// What is written; `true` for lyrics with times.
pub struct Written {
    pub is_synced: bool,
    pub text: String,
}

/// What the lyrics are of, as the page has it at the moment.
#[derive(Clone, Default, PartialEq)]
pub struct About {
    pub song_id: String,
    pub title: String,
    pub artists: Vec<String>,
    pub album: Option<String>,
    pub seconds: f64,
}

impl About {
    pub fn of(song_id: &str, seconds: f64, tags: &Tags) -> Self {
        Self {
            song_id: song_id.to_owned(),
            title: tags.title.clone(),
            artists: names(&tags.artists),
            album: tags.album.as_ref().map(|album| album.title.to_string()),
            seconds,
        }
    }
}

pub struct LyricsFields {
    parts: Parts,
    about: About,
    /// The lyrics with times are shown.
    is_synced: bool,
    synced: Entity<TextareaState>,
    unsynced: Entity<TextareaState>,
    is_asking: bool,
}

impl EventEmitter<Written> for LyricsFields {}

/// Whether the words of a line have times of their own.
fn is_enhanced(text: &str) -> bool {
    parse_lyrics(text).parsed_lyrics.iter().any(|line| matches!(line.original_text, LyricsLineText::Words(_)))
}

impl LyricsFields {
    pub fn new(parts: &Parts, window: &mut Window, cx: &mut Context<Self>) -> Self {
        // The box is as tall as its text, between the least and the most the view lets it be.
        let mut field = |is_synced: bool| {
            let placeholder = cx.global::<Words>().t("common.lyrics");
            let field = cx.new(|cx| TextareaState::new(window, cx).placeholder(placeholder).auto_grow(7, 12));
            cx.subscribe(&field, move |_: &mut Self, field, event: &InputEvent, cx| {
                if let InputEvent::Change = event {
                    cx.emit(Written { is_synced, text: field.read(cx).value().to_string() });
                }
            })
            .detach();
            field
        };
        let (synced, unsynced) = (field(true), field(false));
        Self { parts: parts.clone(), about: About::default(), is_synced: false, synced, unsynced, is_asking: false }
    }

    /// Shows the lyrics of `tags`; `is_first`: with those that there are in front.
    pub fn show(&mut self, tags: &Tags, is_first: bool, window: &mut Window, cx: &mut Context<Self>) {
        for (field, text) in [(&self.synced, &tags.synced), (&self.unsynced, &tags.unsynced)] {
            if *field.read(cx).value() != **text {
                field.update(cx, |field, cx| field.set_value(text.clone(), window, cx));
            }
        }
        if is_first {
            self.is_synced = !tags.synced.is_empty();
        }
        cx.notify();
    }

    pub fn set_about(&mut self, about: About, cx: &mut Context<Self>) {
        if self.about != about {
            self.about = about;
            cx.notify();
        }
    }

    fn text(&self, cx: &App) -> String {
        let field = if self.is_synced { &self.synced } else { &self.unsynced };
        field.read(cx).value().to_string()
    }

    fn download(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (about, is_synced) = (self.about.clone(), self.is_synced);
        let ask = move |_: &nemora_shell::native::Native| {
            lyrics_online(&about.title, &about.artists, about.album.as_deref(), about.seconds, is_synced)
        };
        let asked = self.parts.live(cx).and_then(|live| live.ask_internet("the lyrics of a song", cx, ask));
        self.is_asking = true;
        cx.notify();
        cx.spawn_in(window, async move |fields, cx| {
            let found = match asked {
                Some(asked) => asked.await.ok().flatten(),
                None => None,
            };
            let _ = fields.update_in(cx, |fields, window, cx| {
                fields.is_asking = false;
                cx.notify();
                let Some(text) = found else {
                    // The view has the words about lyrics without times in English alone.
                    let words = match is_synced {
                        true => cx.global::<Words>().t("songTagsEditingPage.syncedLyricsFetchFailed"),
                        false => "Failed to fetch un-synced lyrics.".into(),
                    };
                    return fields.parts.tell(notice("fetchLyricsFailed", words).icon("warning"), cx);
                };
                let field = if is_synced { &fields.synced } else { &fields.unsynced };
                field.update(cx, |field, cx| field.set_value(text.clone(), window, cx));
                cx.emit(Written { is_synced, text });
            });
        })
        .detach();
    }

    /// Opens what is written in the lyrics editor.
    fn edit(&self, cx: &mut Context<Self>) {
        let text = self.text(cx);
        let stored = StoredLyrics { synced: lyrics::is_synced(&text), text, source: "user".to_owned() };
        let mut session = LyricsSession::default();
        let lyrics = session.found(&self.about.title, LyricsType::Any, Some(stored)).cloned().map(Arc::new);
        self.parts.open(Page::LyricsEditor { id: self.about.song_id.clone(), lyrics }, cx);
    }

    fn tabs(&self, cx: &mut Context<Self>) -> Div {
        let words = cx.global::<Words>().clone();
        let tab = |id: &'static str, icon: &'static str, key: &str, is_synced: bool, cx: &mut Context<Self>| {
            let look = if self.is_synced == is_synced { Variant::Primary } else { Variant::Secondary };
            Button::new(id).icon(icon).label(words.t(key)).variant(look).on_click(cx.listener(
                move |fields, _, _, cx| {
                    fields.is_synced = is_synced;
                    cx.notify();
                },
            ))
        };
        div().flex().gap(tw(3.0)).child(tab("lyrics-synced", "timer", "common.syncedLyrics", true, cx)).child(tab(
            "lyrics-unsynced",
            "timer_off",
            "common.unsyncedLyrics",
            false,
            cx,
        ))
    }

    fn area(&self, window: &Window, cx: &mut Context<Self>) -> Stateful<Div> {
        let t = cx.global::<Tokens>().clone();
        let field = if self.is_synced { &self.synced } else { &self.unsynced };
        field.update(cx, |field, _| field.set_editor_style(colors(&t)));
        let is_focused = field.read(cx).focus_handle(cx).is_focused(window);
        div()
            .id("lyrics-text")
            .debug_selector(|| "lyrics-text".into())
            .mt(tw(4.0))
            .min_h(css(192.0))
            .max_h(css(320.0))
            .overflow_hidden()
            .p(tw(4.0))
            .rounded(css(16.0))
            .border(px(2.0))
            .border_color(if is_focused { t.echo } else { t.surface_2 })
            .bg(t.surface_2)
            .cursor(CursorStyle::IBeam)
            .text_size(css(16.0))
            .line_height(css_line(24.0))
            .text_color(t.ink)
            .child(Textarea::new(field))
    }

    /// What is said of lyrics with times, and whether those written have them for every word.
    fn enhanced(&self, cx: &App) -> Div {
        let (t, words) = (cx.global::<Tokens>(), cx.global::<Words>());
        let text = self.synced.read(cx).value().to_string();
        let is_enhanced = is_enhanced(&text);
        // The view says the same of both; only those that are so are told of here.
        let tip = is_enhanced.then(|| Tip::new("lyrics-enhanced", words.t("songTagsEditingPage.lyricsEnhancedSynced")));
        let more = words.t("songTagsEditingPage.readMoreAboutLrc");
        let (parts, title) = (self.parts.clone(), more.clone());
        let says = format!("{} ", words.t("songTagsEditingPage.enhancedLyricsSupported"));
        let says = Rich::new("lyrics-lrc", 14.0, 20.0).plain(&says).link(&more, move |window, cx| {
            open_link::open("https://wikipedia.org/wiki/LRC_(file_format)", title.clone(), &parts, window, cx);
        });
        let ink = if is_enhanced { t.echo } else { t.ink };
        div()
            .ml(tw(2.0))
            .mt(tw(1.0))
            .flex()
            .items_center()
            .child(div().relative().mr(tw(2.0)).child(icon("verified", 18.0, false, ink)).children(tip))
            .child(div().min_w_0().font_weight(FontWeight(200.0)).child(says))
    }

    fn buttons(&self, cx: &mut Context<Self>) -> Div {
        let words = cx.global::<Words>().clone();
        let is_online = self.parts.network.read(cx).is_online();
        let key = if self.is_synced { "downloadSyncedLyrics" } else { "downloadLyrics" };
        let download = Button::new("lyrics-download")
            .icon("download")
            .label(words.t(&format!("songTagsEditingPage.{key}")))
            .gap(16.0)
            .disabled(!is_online || self.is_asking || self.about.title.trim().is_empty())
            .pending(self.is_asking)
            .when(!is_online, |button| button.tooltip(words.t("common.noInternet")))
            .on_click(cx.listener(|fields, _, window, cx| fields.download(window, cx)));
        let is_empty = self.text(cx).trim().is_empty();
        let edit = Button::new("lyrics-edit")
            .icon("edit")
            .label(words.t("lyricsPage.editLyrics"))
            .gap(16.0)
            .disabled(is_empty)
            .when(is_empty, |button| button.tooltip(words.t("lyricsPage.noLyrics")))
            .on_click(cx.listener(|fields, _, _, cx| fields.edit(cx)));
        div()
            .flex_1()
            .min_w_0()
            .mt(tw(12.0))
            .pr(tw(4.0))
            .flex()
            .flex_col()
            .items_end()
            .gap(tw(4.0))
            .child(download)
            .child(edit)
    }
}

impl Render for LyricsFields {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (t, words) = (cx.global::<Tokens>().clone(), cx.global::<Words>().clone());
        let [synced, unsynced] = [&self.synced, &self.unsynced].map(|field| field.read(cx).value().to_string());
        let is_bare = !synced.trim().is_empty() && !lyrics::is_synced(&synced);
        let is_timed = lyrics::is_synced(&unsynced);
        let warn = |key: &str| warning(words.t(&format!("songTagsEditingPage.{key}")), &t).ml(tw(2.0)).mt(tw(2.0));
        let fields = div()
            .flex_none()
            .w(relative(0.65))
            .mb(tw(6.0))
            .child(self.tabs(cx))
            .child(self.area(window, cx))
            .when(self.is_synced, |d| d.child(self.enhanced(cx)))
            .when(is_bare, |d| d.child(warn("avoidUnsyncedOnSyncedLyricsTab")))
            .when(is_timed, |d| d.child(warn("avoidSyncedOnUnsyncedLyricsTab")));
        div().w(relative(0.95)).flex().gap(tw(8.0)).child(fields).child(self.buttons(cx))
    }
}
