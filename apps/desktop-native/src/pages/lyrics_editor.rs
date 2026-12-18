//! `LyricsEditingPage.tsx`: the times of a song's lyrics written down while it plays, and their words
//! by hand.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use nemora_app::json::number_to_string;
use nemora_app::lyrics::SongLyrics;
use nemora_i18n::Options;
use nemora_shell::commands::rows_for;

use super::PageView;
use crate::css::{css, tw};
use crate::layers::{Menu, MenuItem, Menus, Prompts, shadow_float};
use crate::parts::Parts;
use crate::player::Press;
use crate::primitives::{Button, icon, text, tracked};
use crate::prompts::{confirm, lyrics_editor as prompts};
use crate::shelf;
use crate::shell::Size;
use crate::theme::Tokens;
use crate::timing::Ticker;
use crate::words::Words;

mod draft;
mod lines;

use draft::{Draft, Head};
use lines::Lines;

/// How often the place in the song is shown.
const TICK: Duration = Duration::from_millis(50);

/// The song the lyrics are for.
#[derive(Clone)]
struct Song {
    head: Head,
    path: Option<PathBuf>,
}

pub struct LyricsEditorPage {
    parts: Parts,
    id: String,
    /// None until it is read.
    song: Option<Song>,
    /// The lyrics it was opened with, which Reset goes back to.
    given: Option<Arc<SongLyrics>>,
    lines: Entity<Lines>,
    focus: FocusHandle,
    /// It was not on screen a moment ago.
    is_away: bool,
    has_helped: bool,
    ticker: Ticker,
    reading: Task<()>,
}

impl PageView for LyricsEditorPage {}

impl LyricsEditorPage {
    pub fn new(id: &str, given: Option<Arc<SongLyrics>>, parts: &Parts, cx: &mut Context<Self>) -> Self {
        let focus = cx.focus_handle();
        let lines = cx.new(|cx| Lines::new(parts, focus.clone(), cx));
        cx.observe(&lines, |_, _, cx| cx.notify()).detach();
        cx.observe(&parts.deck, |page, _, cx| {
            page.follow(cx);
            cx.notify();
        })
        .detach();
        cx.observe(&parts.navigation, |page, navigation, cx| {
            page.is_away |= !page.is_page(navigation.read(cx).page());
            page.follow(cx);
        })
        .detach();
        let mut page = Self {
            parts: parts.clone(),
            id: id.to_owned(),
            song: None,
            given: None,
            lines,
            focus,
            is_away: true,
            has_helped: false,
            ticker: Ticker::default(),
            reading: Task::ready(()),
        };
        let shelf = parts.shelf.clone();
        let asked = page.id.clone();
        page.reading = shelf::ask(
            &mut page,
            &shelf,
            cx,
            move |reader| reader.db(|db| rows_for(db, &[asked])),
            move |page, rows, cx| {
                let row = rows.unwrap_or_else(|error| {
                    log::warn!("a song: {error}");
                    Vec::new()
                });
                let Some(row) = row.into_iter().next() else { return };
                let (path, seconds) = (row.path.map(PathBuf::from), row.duration_ms as f64 / 1000.0);
                let head =
                    Head { title: row.title, artists: row.artists, album: row.album, duration_ms: row.duration_ms };
                page.song = Some(Song { head, path });
                page.lines.update(cx, |lines, cx| lines.set_length(seconds, cx));
                page.begin(given, cx);
                cx.notify();
            },
        );
        page
    }

    fn is_page(&self, page: &crate::navigation::Page) -> bool {
        matches!(page, crate::navigation::Page::LyricsEditor { id, .. } if *id == self.id)
    }

    /// Opens the lyrics it was given, or looks for those the library keeps.
    fn begin(&mut self, given: Option<Arc<SongLyrics>>, cx: &mut Context<Self>) {
        if given.is_some() {
            return self.show(given, cx);
        }
        let Some(Song { head, path: Some(path) }) = &self.song else { return };
        let saved = self.parts.deck.read(cx).saved_lyrics(&head.title, path, cx);
        // Over a profile that is only read they are there at once, for the first frame.
        if let Ok(saved) = saved.try_recv() {
            return self.show(saved.map(Arc::new), cx);
        }
        self.reading = cx.spawn(async move |page, cx| {
            if let Ok(saved) = saved.recv().await {
                let _ = page.update(cx, |page, cx| page.show(saved.map(Arc::new), cx));
            }
        });
    }

    fn show(&mut self, lyrics: Option<Arc<SongLyrics>>, cx: &mut Context<Self>) {
        self.given = lyrics;
        self.reset(cx);
    }

    fn reset(&mut self, cx: &mut Context<Self>) {
        let draft = Draft::of(self.given.as_ref().map(|given| &given.lyrics));
        self.lines.update(cx, |lines, cx| lines.set_draft(draft, cx));
    }

    /// Whether the song in the player is the one the lyrics are for.
    fn is_right_song(&self, cx: &App) -> bool {
        self.parts.deck.read(cx).bar().song.as_ref().is_some_and(|song| song.id == self.id)
    }

    /// The place in the song a line would be timed at, to a hundredth of a second.
    fn now(&self, cx: &App) -> f64 {
        let deck = self.parts.deck.read(cx);
        ((deck.position() + deck.bar().lyrics_timing.offset).max(0.0) * 100.0).round() / 100.0
    }

    /// Shows the place in the song while it plays and the page is open.
    fn follow(&mut self, cx: &mut Context<Self>) {
        let is_open = self.is_page(self.parts.navigation.read(cx).page());
        let is_moving = is_open && self.is_right_song(cx) && self.parts.deck.read(cx).bar().is_playing;
        self.tick(cx);
        self.ticker.run(is_moving, TICK, Self::tick, cx);
    }

    fn tick(&mut self, cx: &mut Context<Self>) {
        let position = self.parts.deck.read(cx).position();
        self.lines.update(cx, |lines, cx| lines.follow(position, cx));
        cx.notify();
    }

    fn on_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let Modifiers { control, alt, platform, shift, .. } = event.keystroke.modifiers;
        // A button or a field the keyboard is at has Enter for itself.
        if event.keystroke.key != "enter" || control || alt || platform || !self.focus.is_focused(window) {
            return;
        }
        cx.stop_propagation();
        if self.is_right_song(cx) && !self.lines.read(cx).is_playing() {
            let now = self.now(cx);
            self.lines.update(cx, |lines, cx| lines.step(now, shift, cx));
        }
    }

    /// The page takes the keyboard as it comes on screen, and tells how it is used the first time.
    fn arrive(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !std::mem::take(&mut self.is_away) {
            return;
        }
        cx.defer_in(window, |page, window, cx| {
            if !Prompts::of_app(cx).read(cx).is_open() {
                window.focus(&page.focus, cx);
            }
            let is_told = page.parts.deck.read(cx).bar().preferences.skips_editor_help;
            if !std::mem::replace(&mut page.has_helped, true) && !is_told {
                Prompts::show(prompts::help(true, &page.parts), window, cx);
            }
        });
    }

    /// The menu of what is done rarely.
    fn more(&self, cx: &mut Context<Self>) -> Menu {
        let words = cx.global::<Words>();
        let parts = self.parts.clone();
        let help = MenuItem::new(words.t("common.help"), move |window, cx| {
            Prompts::show(prompts::help(false, &parts), window, cx);
        });
        let page = cx.weak_entity();
        let reset = MenuItem::new(words.t("lyricsEditingPage.resetLyrics"), move |window, cx| {
            let (words, page) = (cx.global::<Words>(), page.clone());
            let label = words.t("lyricsEditingPage.resetLyrics");
            let message = words.unmarked("lyricsEditingPage.resetLyricsConfirmMessage", &Options::new(), &["span"]);
            let question =
                confirm::prompt(words.t("lyricsEditingPage.resetLyricsConfirm"), message, label, move |_, cx| {
                    let _ = page.update(cx, Self::reset);
                });
            Prompts::show(question, window, cx);
        });
        Menu::new().item(help.icon("help")).line().item(reset.icon("restart_alt"))
    }

    /// A dialog over the page; the keyboard goes back to the page after it.
    fn ask(&self, dialog: crate::layers::Prompt, window: &mut Window, cx: &mut App) {
        window.focus(&self.focus, cx);
        Prompts::show(dialog, window, cx);
    }

    fn save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(Song { head, path: Some(path) }) = &self.song else { return };
        let text = self.lines.read(cx).draft().to_lrc(head);
        self.ask(prompts::save(text, path.clone(), &self.parts), window, cx);
    }

    fn buttons(&self, window: &Window, cx: &mut Context<Self>) -> Vec<Button> {
        let words = cx.global::<Words>().clone();
        // `md`: the labels go, the icons stay.
        let is_bare = Size::of(window).is_tight();
        let is_off = !self.is_right_song(cx);
        let button = |id: &'static str, icon: &'static str, key: &str| {
            let (button, label) = (Button::new(id).icon(icon).disabled(is_off), words.t(key));
            if is_bare { button.tooltip(label) } else { button.label(label).label_size(14.0) }
        };
        let page = cx.weak_entity();
        let menu = move |at: Point<Pixels>, window: &mut Window, cx: &mut App| {
            if let Ok(menu) = page.update(cx, |page, cx| {
                window.focus(&page.focus, cx);
                page.more(cx)
            }) {
                Menus::show(menu, at, window, cx);
            }
        };
        let under = menu.clone();
        let more = Button::new("editor-more")
            .icon("more_horiz")
            .tooltip(words.t("common.moreOptions"))
            .disabled(is_off)
            .on_menu(menu)
            .on_open(move |button, window, cx| {
                under(point(button.left(), button.bottom() + css(6.0)), window, cx);
            });
        let (icon, key) = match self.lines.read(cx).is_playing() {
            true => ("edit", "lyricsEditingPage.stopAndEditLyrics"),
            false => ("play_arrow", "lyricsEditingPage.playLyrics"),
        };
        let play = cx.listener(|page, _, window, cx| {
            window.focus(&page.focus, cx);
            page.lines.update(cx, Lines::toggle_playing);
            page.tick(cx);
        });
        let configure = cx.listener(|page, _, window, cx| {
            let dialog = prompts::configure(&page.parts, window, cx);
            page.ask(dialog, window, cx);
        });
        vec![
            more,
            button("editor-save", "save_as", "lyricsEditingPage.saveLyrics")
                .on_click(cx.listener(|page, _, window, cx| page.save(window, cx))),
            button("editor-play", icon, key).on_click(play),
            button("editor-configure", "settings", "lyricsEditingPage.configure").on_click(configure),
        ]
    }

    fn head(&self, window: &Window, cx: &mut Context<Self>) -> Div {
        let buttons = self.buttons(window, cx).into_iter().map(|button| div().mr(tw(4.0)).child(button));
        // The title's letter spacing is inherited as a length: 0.3 px in text of any size.
        let buttons = tracked(div(), -0.3 / 14.0).flex_none().flex().children(buttons);
        let (t, words) = (cx.global::<Tokens>(), cx.global::<Words>());
        let bar = self.parts.deck.read(cx).bar();
        let (rate, offset) = (bar.rate, bar.lyrics_timing.offset);
        let small = |words: String, weight: f32, ink| tracked(text(words, 12.0, 16.0, weight, ink), -0.3 / 12.0);
        let speed = format!("{} : {}x", words.t("lyricsEditingPage.playbackSpeed"), number_to_string(rate));
        let time = format!("{} : {}", words.t("lyricsEditingPage.playbackTime"), number_to_string(self.now(cx)));
        let shift = (offset != 0.0).then(|| {
            let shift = words.with("lyricsEditingPage.offsetWithCount", &Options::new().count(offset));
            let shift = if offset > 0.0 { format!("+ {shift}") } else { shift.to_string() };
            small(shift, 500.0, t.echo).ml(tw(1.0))
        });
        div()
            .flex_none()
            .mb(tw(8.0))
            .pr(tw(4.0))
            .flex()
            .items_center()
            .justify_between()
            .child(
                div()
                    .min_w_0()
                    .child(tracked(text(words.t("lyricsEditingPage.lyricsEditor"), 30.0, 34.0, 600.0, t.ink), -0.01))
                    .child(
                        div()
                            .flex()
                            .child(small(speed, 600.0, t.ink))
                            .child(small("•".into(), 600.0, t.ink).mx(tw(2.0)))
                            .child(small(time, 600.0, t.ink))
                            .children(shift),
                    ),
            )
            .child(buttons)
    }

    /// Another song is in the player: the lines wait for theirs.
    fn wrong_song(&self, cx: &App) -> Div {
        let (t, words) = (cx.global::<Tokens>(), cx.global::<Words>());
        let title = self.song.as_ref().map(|song| song.head.title.clone()).unwrap_or_default();
        let message = words.with("lyricsEditingPage.incorrectSongMessage", &Options::new().text("title", title));
        let (deck, id) = (self.parts.deck.clone(), self.id.clone());
        let play = Button::new("editor-play-song")
            .icon("play_arrow")
            .label(words.t("common.play"))
            .on_click(move |_, _, cx| deck.read(cx).press(Press::Play(id.clone())));
        let heading = text(words.t("lyricsEditingPage.incorrectSongTitle"), 30.0, 34.0, 600.0, t.ink);
        div()
            .absolute()
            .inset_0()
            .occlude()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .text_center()
            .pr(tw(8.0))
            .bg(Rgba { a: 0.25, ..t.canvas })
            .child(icon("error", 48.0, false, t.echo))
            .child(tracked(heading, -0.01).mt(tw(2.0)))
            .child(text(message, 16.0, 24.0, 400.0, t.ink).whitespace_normal())
            .child(div().mt(tw(4.0)).child(play))
    }

    /// `PageFocusPrompt.tsx`: the keys of the page are not heard.
    fn no_focus(&self, cx: &App) -> Div {
        let (t, words) = (cx.global::<Tokens>(), cx.global::<Words>());
        let pill = div()
            .id("editor-no-focus")
            .debug_selector(|| "editor-no-focus".into())
            .flex()
            .items_center()
            .px(tw(4.0))
            .py(tw(2.0))
            .rounded(css(24.0))
            .bg(t.surface_2)
            .shadow(vec![shadow_float(t)])
            .cursor_pointer()
            .child(div().mr(tw(2.0)).child(icon("error", 20.0, false, t.echo)))
            .child(text(words.t("pageFocusPrompt.pageNotFocused"), 16.0, 24.0, 400.0, t.ink));
        div().absolute().bottom(tw(6.0)).left_0().w_full().flex().justify_center().child(pill)
    }
}

impl Render for LyricsEditorPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.arrive(window, cx);
        let is_right = self.is_right_song(cx);
        let is_heard = self.focus.contains_focused(window, cx) || self.lines.read(cx).is_playing();
        // They are drawn anew only when they change, not with every tick of the time above them.
        let lines = AnyView::from(self.lines.clone()).cached(StyleRefinement::default().size_full());
        div()
            .id("lyrics-editor")
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::on_key))
            .relative()
            .size_full()
            .overflow_hidden()
            .flex()
            .flex_col()
            .pl(css(26.0))
            .pr(tw(4.0))
            .pt(tw(5.0))
            .child(self.head(window, cx))
            .child(div().flex_1().min_h_0().when(!is_right, |d| d.opacity(0.1)).child(lines))
            .when(!is_right, |d| d.child(self.wrong_song(cx)))
            .when(is_right && !is_heard, |d| d.child(self.no_focus(cx)))
    }
}
