//! `SongsControlsContainer/UpNextSongPopup.tsx`: the song that comes next, shown now and then in
//! place of the artists, and at once when Ctrl is pressed twice. The OBS widget shows it at the
//! same moments.

use std::time::{Duration, Instant};

use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use nemora_app::smart_shuffle::{ReasonKind, main_reason};

use crate::css::tw;
use crate::deck::Deck;
use crate::layers::Tip;
use crate::motion::from_below;
use crate::navigation::Page;
use crate::parts::Parts;
use crate::player::NextSong;
use crate::primitives::link::{cut, link, piece};
use crate::primitives::{Button, text};
use crate::prompts::why_song;
use crate::shapes::Shape;
use crate::theme::Tokens;
use crate::words::Words;

/// From a song's start, or a change of what follows it, to the first time it is shown.
const FIRST: Duration = Duration::from_secs(45);
const AGAIN: Duration = Duration::from_secs(40);
const SHOWN: Duration = Duration::from_secs(10);
/// Two presses of Ctrl closer than this are one double press.
const DOUBLE: Duration = Duration::from_millis(400);

pub struct UpNext {
    deck: Entity<Deck>,
    /// The playing song and the one after it, which the times are counted for.
    pair: (Option<String>, Option<String>),
    shown: Option<NextSong>,
    /// Why Smart Shuffle has put it there.
    reason: Option<ReasonKind>,
    showing: Option<Task<()>>,
    hiding: Option<Task<()>>,
    pressed: Option<Instant>,
}

impl UpNext {
    pub fn new(deck: Entity<Deck>, cx: &mut Context<Self>) -> Self {
        cx.observe(&deck, |next, _, cx| next.follow(cx)).detach();
        let pair = (None, None);
        let mut next = Self { deck, pair, shown: None, reason: None, showing: None, hiding: None, pressed: None };
        next.follow(cx);
        next
    }

    pub fn shown(&self) -> Option<&NextSong> {
        self.shown.as_ref()
    }

    fn follow(&mut self, cx: &mut Context<Self>) {
        let bar = self.deck.read(cx).bar();
        let pair = (bar.song.as_ref().map(|song| song.id.clone()), bar.next.clone());
        if pair == self.pair {
            return;
        }
        self.showing = pair.1.is_some().then(|| {
            cx.spawn(async move |next, cx| {
                let mut wait = FIRST;
                loop {
                    cx.background_executor().timer(wait).await;
                    if next.update(cx, Self::show).is_err() {
                        return;
                    }
                    wait = AGAIN;
                }
            })
        });
        self.pair = pair;
        self.hide(cx);
    }

    /// Shows what comes next for a while.
    pub fn show(&mut self, cx: &mut Context<Self>) {
        let Some(song) = &self.pair.1 else { return };
        let Some(song) = self.deck.read(cx).live().and_then(|live| live.next_song(song)) else { return };
        self.ask_reason(song.id.clone(), cx);
        self.change(Some(song), cx);
        self.hiding = Some(cx.spawn(async move |next, cx| {
            cx.background_executor().timer(SHOWN).await;
            let _ = next.update(cx, Self::hide);
        }));
    }

    fn ask_reason(&mut self, song: String, cx: &mut Context<Self>) {
        self.reason = None;
        let deck = self.deck.read(cx);
        if !deck.bar().shows_reasons() {
            return;
        }
        let asked = deck.explain(vec![song.clone()]);
        cx.spawn(async move |next, cx| {
            let Some(explanation) = asked.recv().await.ok().and_then(|mut found| found.remove(&song)) else { return };
            let _ = next.update(cx, |next, cx| {
                if next.shown.as_ref().is_some_and(|shown| shown.id == song) {
                    next.reason = Some(main_reason(&explanation, nemora_core::time::now_ms()).kind);
                    cx.notify();
                }
            });
        })
        .detach();
    }

    pub fn hide(&mut self, cx: &mut Context<Self>) {
        self.hiding = None;
        if self.shown.is_some() {
            self.change(None, cx);
        }
    }

    fn change(&mut self, song: Option<NextSong>, cx: &mut Context<Self>) {
        if let Some(live) = self.deck.read(cx).live() {
            live.show_up_next(song.as_ref());
        }
        self.shown = song;
        cx.notify();
    }

    /// A key went down, or Ctrl was let go with nothing pressed meanwhile. 3.0.5 forgot the first
    /// press when it ended, so only holding Ctrl did this there.
    pub fn on_key(&mut self, key: &Keystroke, cx: &mut Context<Self>) {
        let now = cx.background_executor().now();
        if key.key != "control" {
            self.pressed = None;
        } else if self.pressed.take().is_some_and(|before| now.duration_since(before) < DOUBLE) {
            self.show(cx);
        } else {
            self.pressed = Some(now);
        }
    }
}

/// The line about the next song, while there is one to show; `ink` is the artists' colour, `faint`
/// the reason's.
pub fn line(parts: &Parts, ink: Rgba, faint: Rgba, window: &mut Window, cx: &mut App) -> Option<Div> {
    let next = parts.up_next.read(cx);
    let (song, reason) = (next.shown()?.clone(), next.reason.clone());
    let (t, words) = (cx.global::<Tokens>().clone(), cx.global::<Words>().clone());
    let say = |words: SharedString, weight: f32, ink: Rgba| cut(text(words, 11.5, 14.0, weight, ink));
    let open = |page: Page| {
        let parts = parts.clone();
        move |window: &mut Window, cx: &mut App| {
            parts.shapes.update(cx, |shapes, cx| shapes.change(Shape::Normal, window, cx));
            parts.open(page.clone(), cx);
        }
    };
    // A space at the end of a box is kept by GPUI only as one that does not break.
    let space = |words: SharedString| SharedString::from(format!("{}\u{a0}", words.trim_end()));
    let why = reason.map(|reason| {
        let (id, title, parts) = (song.id.clone(), song.title.clone(), parts.clone());
        let open = move |window: &mut Window, cx: &mut App| {
            why_song::open(id.clone(), title.clone(), &parts, window, cx);
        };
        link("next-reason", say(why_song::said(&reason, &words), 400.0, faint), open, window, cx)
            .child(Tip::new("next-reason-tip", words.t("smartShuffle.whyThisSong")))
    });
    let title = link("next-title", say(song.title.into(), 400.0, t.ink), open(Page::Song { id: song.id }), window, cx);
    let mut line = div()
        .group("next-song")
        .debug_selector(|| "next-song".into())
        .flex()
        .items_center()
        .min_w_0()
        .child(piece(say(space(words.t("player.upNext")), 500.0, t.cover_echo), 0))
        .child(piece(title, 1));
    if let Some((first, others)) = song.artists.split_first() {
        let by = format!("\u{a0}{}\u{a0}", words.t("player.by"));
        let artist =
            link("next-artist", say(first.into(), 400.0, ink), open(Page::Artist { id: first.clone() }), window, cx);
        line = line
            .child(piece(say(by.into(), 500.0, t.cover_echo), 2))
            .child(piece(artist, 3))
            .when(!others.is_empty(), |line| {
                line.child(piece(say(format!("\u{a0}+{}", others.len()).into(), 400.0, ink).opacity(0.8), 4))
            });
    }
    let line = line.when_some(why, |line, why| {
        line.child(piece(say("\u{a0}·\u{a0}".into(), 400.0, ink).opacity(0.6), 5)).child(piece(why, 6))
    });
    let close = Button::new("next-close").icon("close").square(20.0).tooltip(words.t("player.closeUpNext")).on_click({
        let next = parts.up_next.clone();
        move |_, _, cx| next.update(cx, UpNext::hide)
    });
    // It keeps its place while it is hidden, so the heart does not move under the mouse.
    let close =
        div().flex_none().ml(tw(1.0)).my(tw(-0.75)).invisible().group_hover("next-song", |s| s.visible()).child(close);
    Some(div().flex().min_w_0().child(from_below("next-in", line.child(close))))
}
