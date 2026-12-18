//! `LyricsPage.tsx`: the lyrics of the song in the player, with what can be made of them.

use std::sync::Arc;

use gpui_kit::*;
use nemora_i18n::Options;

use super::PageView;
use crate::css::{css, tw};
use crate::lyrics::{Act, Found, Lyrics};
use crate::navigation::Page;
use crate::parts::Parts;
use crate::primitives::{Button, Variant, icon, text};
use crate::prompts::moment_card;
use crate::shapes::Shape;
use crate::shell::Size;
use crate::shell::lyrics_view::{HEAD, LyricsView};
use crate::theme::Tokens;
use crate::words::Words;

pub struct LyricsPage {
    parts: Parts,
    lines: Entity<LyricsView>,
}

impl PageView for LyricsPage {}

/// A button of the head: its name, its icon and what it says.
type Told = (&'static str, &'static str, SharedString);

impl LyricsPage {
    pub fn new(parts: &Parts, cx: &mut Context<Self>) -> Self {
        cx.observe(&parts.lyrics, |_, _, cx| cx.notify()).detach();
        cx.observe(&parts.deck, |_, _, cx| cx.notify()).detach();
        cx.observe(&parts.network, |_, _, cx| cx.notify()).detach();
        Self { parts: parts.clone(), lines: cx.new(|cx| LyricsView::new(parts.clone(), Shape::Normal, cx)) }
    }

    /// Does `act`; a ring turns in the button meanwhile.
    fn act(&self, act: Act, (id, icon, tip): Told, cx: &App) -> Button {
        let busy = self.parts.lyrics.read(cx).busy();
        let parts = self.parts.clone();
        let button = Button::new(id).icon(icon).tooltip(tip);
        button
            .disabled(busy.is_some())
            .pending(busy == Some(act))
            .on_click(move |_, _, cx| Lyrics::act(act, &parts, cx))
    }

    fn edit(&self, cx: &App) -> Option<Button> {
        let parts = self.parts.clone();
        let id = parts.deck.read(cx).bar().song.as_ref()?.id.clone();
        let button = Button::new("lyrics-edit").icon("edit").tooltip(cx.global::<Words>().t("lyricsPage.editLyrics"));
        Some(button.on_click(move |_, _, cx| {
            // What is shown, which the library may not keep.
            let lyrics = parts.lyrics.read(cx).song().cloned().map(Arc::new);
            parts.open(Page::LyricsEditor { id: id.clone(), lyrics }, cx);
        }))
    }

    /// The line sung now as a card, or the last one that was.
    fn share(&self) -> Button {
        let parts = self.parts.clone();
        Button::new("lyrics-share").icon("ios_share").on_click(move |_, window, cx| {
            let lyrics = parts.lyrics.read(cx);
            let Some((line, start)) = lyrics.moment(lyrics.position(cx)) else { return };
            moment_card::open(line, start, &parts, window, cx);
        })
    }

    fn buttons(&self, has_times: bool, window: &Window, cx: &App) -> Vec<Button> {
        let words = cx.global::<Words>();
        // `md`: the labels go, the icons stay.
        let is_bare = Size::of(window).is_tight();
        let labelled = |button: Button, label: SharedString| match is_bare {
            true => button.variant(Variant::Secondary).tooltip(label),
            false => button.label(label).label_size(14.0),
        };
        let told = |id, icon, key: &str| (id, icon, words.t(key));
        let lyrics = self.parts.lyrics.read(cx);
        let Some(song) = lyrics.song() else { return Vec::new() };
        let data = &song.lyrics;
        let mut buttons = vec![labelled(self.share(), words.t("moment.share"))];
        buttons.extend(self.edit(cx));
        if has_times {
            let is_following = self.lines.read(cx).is_following();
            let (icon, key) = match is_following {
                true => ("flash_off", "currentQueuePage.disableAutoScrolling"),
                false => ("flash_on", "currentQueuePage.enableAutoScrolling"),
            };
            let lines = self.lines.clone();
            let follow = Button::new("lyrics-follow").icon(icon).tooltip(words.t(key));
            buttons.push(follow.on_click(move |_, _, cx| lines.update(cx, LyricsView::toggle_following)));
        }
        if !data.is_translated {
            let told = told("lyrics-translate", "translate", "lyricsPage.translateLyrics");
            buttons.push(self.act(Act::Translate, told, cx));
        }
        let latin = match data.original_language.as_deref().filter(|_| !data.is_romanized) {
            Some("zh") => Some(("language_chinese_pinyin", "lyricsPage.convertLyricsToPinyin")),
            Some("ja") => Some(("language_japanese_kana", "lyricsPage.romanizeLyrics")),
            Some("ko") => Some(("language_korean_latin", "lyricsPage.convertLyricsToRomaja")),
            _ => None,
        };
        if let Some((icon, key)) = latin {
            buttons.push(self.act(Act::Romanize, told("lyrics-latin", icon, key), cx));
        }
        if data.is_translated || data.is_romanized {
            let told = told("lyrics-reset", "restart_alt", "lyricsPage.resetLyrics");
            buttons.push(self.act(Act::Reset, told, cx));
        }
        if lyrics.is_kept() {
            let is_online = self.parts.network.read(cx).is_online();
            let label = words.t("lyricsPage.showOnlineLyrics");
            let tip = if is_online { label.clone() } else { words.t("common.noInternet") };
            let button = self.act(Act::ShowOnline, ("lyrics-online", "language", tip), cx);
            let button = button.disabled(!is_online || lyrics.busy().is_some());
            buttons.push(if is_bare { button.variant(Variant::Secondary) } else { labelled(button, label) });
        }
        if lyrics.is_found() {
            let told = told("lyrics-refresh", "refresh", "lyricsPage.refreshOnlineLyrics");
            buttons.push(self.act(Act::Refresh, told, cx));
        }
        if !lyrics.is_kept() {
            let saved = words.t("lyricsPage.showSavedLyrics");
            let button = self.act(Act::ShowSaved, ("lyrics-saved", "visibility", saved.clone()), cx);
            buttons.push(labelled(button, saved));
        }
        if lyrics.is_found() {
            let save = words.t("lyricsEditingPage.saveLyrics");
            let button = self.act(Act::Save, ("lyrics-save", "save", save.clone()), cx);
            buttons.push(labelled(button, save));
        }
        buttons
    }

    fn head(&self, has_times: bool, window: &Window, cx: &App) -> Div {
        let (t, words) = (cx.global::<Tokens>(), cx.global::<Words>());
        let lyrics = self.parts.lyrics.read(cx);
        let title = lyrics.song().map(|song| song.title.clone()).unwrap_or_default();
        let key = if lyrics.is_found() { "lyricsPage.onlineLyricsForSong" } else { "lyricsPage.offlineLyricsForSong" };
        let title = words.with(key, &Options::new().text("title", title));
        let buttons = self.buttons(has_times, window, cx).into_iter().map(|button| div().mr(tw(4.0)).child(button));
        div()
            .flex_none()
            .w_full()
            .h(css(HEAD))
            .flex()
            .items_center()
            .justify_between()
            .pl(tw(8.0))
            .pr(tw(2.0))
            .child(div().max_w(relative(0.4)).child(text(title, 20.0, 26.0, 500.0, t.ink).truncate()))
            .child(div().flex_none().flex().children(buttons))
    }

    /// `NoLyrics.tsx`.
    fn says(&self, name: &'static str, title: &str, description: &str, buttons: Vec<Button>, cx: &App) -> Div {
        let (t, words) = (cx.global::<Tokens>(), cx.global::<Words>());
        let faint = Rgba { a: 0.75, ..t.ink };
        div()
            .size_full()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .text_center()
            .child(icon(name, 60.0, false, t.echo))
            .child(text(words.t(title), 20.0, 26.0, 600.0, t.ink).mt(tw(4.0)).mb(tw(2.0)))
            .child(text(words.t(description), 14.0, 20.0, 400.0, faint).whitespace_normal())
            .child(div().mt(tw(4.0)).flex().items_center().gap(tw(4.0)).children(buttons))
    }
}

impl Render for LyricsPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let words = cx.global::<Words>().clone();
        let is_online = self.parts.network.read(cx).is_online();
        let has_times = match self.parts.lyrics.read(cx).found() {
            Found::Synced { .. } => true,
            Found::Unsynced { .. } => false,
            Found::Waiting => {
                let (title, description) = ("lyricsPage.lyricsLoading", "lyricsPage.lyricsLoadingDescription");
                return self.says("hourglass_empty", title, description, Vec::new(), cx);
            }
            Found::Nothing => {
                let edit = self.edit(cx).map(|edit| edit.label(words.t("lyricsPage.editLyrics")).label_size(14.0));
                let refresh = is_online.then(|| {
                    let label = words.t("lyricsPage.refreshOnlineLyrics");
                    let button = self.act(Act::Refresh, ("lyrics-refresh", "refresh", label.clone()), cx);
                    button.label(label).label_size(14.0)
                });
                let buttons = refresh.into_iter().chain(edit).collect();
                let (icon, description) = match is_online {
                    true => ("release_alert", "lyricsPage.noLyricsDescription"),
                    false => ("wifi_off", "lyricsPage.noInternetDescription"),
                };
                return self.says(icon, "lyricsPage.noLyrics", description, buttons, cx);
            }
        };
        div()
            .size_full()
            .flex()
            .flex_col()
            .child(self.head(has_times, window, cx))
            .child(div().flex_1().min_h_0().child(self.lines.clone()))
    }
}
