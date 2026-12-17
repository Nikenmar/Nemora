//! Song Guessr (`SongGuessr/SongGuessrPrompt.tsx`): a song of the library from its first notes. Every
//! wrong guess or skip opens more of it.

use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use gpui_kit::*;
use nemora_app::excerpt;
use nemora_app::guessr::{Attempt, MAX_ATTEMPTS, Pool as SavedPool, RoundResult, State, build_share_text};
use nemora_audio::analysis::OffsetCache;
use nemora_shell::Host;
use nemora_shell::guessr::{self as core, Pool, PoolKind};
use nemora_shell::native::Native;

use super::sampler::Sampler;
use super::{Leave, header, window_buttons};
use crate::css::{css, tw};
use crate::deck::Deck;
use crate::guessr::{self, Source, Track};
use crate::layers::Tip;
use crate::parts::Parts;
use crate::player::Press;
use crate::primitives::{Button, Checkbox, busy, glyph, icon, tabular, text};
use crate::shelf;
use crate::theme::Tokens;
use crate::words::Words;

mod field;
mod player;
mod result;
mod source;

pub use field::{GuessField, Guessed};
pub use result::standing;

/// How long the button says that the result is copied.
const COPIED: Duration = Duration::from_millis(1800);

/// `w-[min(34rem,94vw)] h-[min(48rem,calc(100vh-3rem))]`: nothing in the game moves its window.
pub fn measures(window: &Window) -> (Pixels, Pixels) {
    let viewport = window.viewport_size();
    (css(544.0).min(viewport.width * 0.94), css(768.0).min(viewport.height - css(48.0)))
}

/// How far a round is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    /// Its song is being drawn.
    Drawing,
    /// There is no song to guess.
    Empty,
    Guessing,
    Over {
        is_won: bool,
    },
}

/// One of the attempts of a round, with what was guessed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Tried {
    Skipped,
    Wrong(String),
    Right(String),
}

/// What a game goes on with from the one before.
pub struct Begun {
    pub state: State,
    /// The source chosen since the application started; the one saved without it.
    pub source: Option<Source>,
    /// The song of the first round, for the stand.
    pub answer: Option<Track>,
    /// The silence the songs begin with, as far as it is known.
    pub offsets: OffsetCache,
}

pub struct Guessr {
    parts: Parts,
    sampler: Entity<Sampler>,
    /// What is heard, for the disc and the bar.
    heard: (excerpt::Phase, f64),
    /// The player's, and whether it is muted.
    volume: (f64, bool),
    offsets: OffsetCache,
    field: Entity<GuessField>,
    state: State,
    /// The game as it is to be saved: of two saves at once either writes the later one.
    to_save: Arc<Mutex<String>>,
    pools: Vec<Pool>,
    source: Source,
    phase: Phase,
    answer: Option<Track>,
    tried: Vec<Tried>,
    /// The beginning of the song is being looked for.
    is_measuring: bool,
    has_played: bool,
    is_copied: bool,
    /// The field is to have the keyboard once it is drawn.
    wants_keyboard: bool,
    log: ScrollHandle,
    result: ScrollHandle,
    _pools: Task<()>,
    _round: Task<()>,
    _measuring: Task<()>,
    _copied: Task<()>,
}

impl EventEmitter<Leave> for Guessr {}

impl Guessr {
    pub fn new(begun: Begun, parts: Parts, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let sampler = cx.new(|cx| Sampler::new(parts.deck.clone(), cx));
        cx.observe(&sampler, |game, sampler, cx| {
            let audition = sampler.read(cx).audition();
            let heard = (audition.phase(), audition.position());
            if std::mem::replace(&mut game.heard, heard) != heard {
                game.has_played |= heard.0 == excerpt::Phase::Playing;
                cx.notify();
            }
        })
        .detach();
        cx.observe(&parts.deck, |game, deck, cx| {
            let volume = volume_of(&deck, cx);
            if std::mem::replace(&mut game.volume, volume) != volume {
                cx.notify();
            }
        })
        .detach();
        let field = cx.new(|cx| GuessField::new(parts.clone(), window, cx));
        cx.subscribe_in(&field, window, |game, _, Guessed(track), window, cx| game.guess(track, window, cx)).detach();
        // The songs found hang over the whole window, which the window of the games draws.
        cx.observe(&field, |_, _, cx| cx.notify()).detach();

        let Begun { state, source, answer, offsets } = begun;
        let mut game = Self {
            sampler,
            heard: (excerpt::Phase::Idle, 0.0),
            volume: volume_of(&parts.deck, cx),
            offsets,
            field,
            to_save: Arc::default(),
            pools: Vec::new(),
            source: source.unwrap_or_else(|| source_of(&state)),
            state,
            phase: Phase::Drawing,
            answer: None,
            tried: Vec::new(),
            is_measuring: false,
            has_played: false,
            is_copied: false,
            wants_keyboard: false,
            log: ScrollHandle::new(),
            result: ScrollHandle::new(),
            parts,
            _pools: Task::ready(()),
            _round: Task::ready(()),
            _measuring: Task::ready(()),
            _copied: Task::ready(()),
        };
        match answer {
            Some(answer) => game.drawn(Ok(Some(answer)), cx),
            None => game.begin(window, cx),
        }
        let shelf = game.parts.shelf.clone();
        game._pools = shelf::ask(&mut game, &shelf, cx, guessr::pools, |game, pools, cx| {
            match pools {
                Ok(pools) => game.pools = pools,
                Err(error) => log::warn!("the pools of Song Guessr: {error}"),
            }
            cx.notify();
        });
        game
    }

    pub fn sampler(&self) -> &Entity<Sampler> {
        &self.sampler
    }

    pub fn field(&self) -> &Entity<GuessField> {
        &self.field
    }

    pub fn phase(&self) -> Phase {
        self.phase
    }

    /// The song to guess.
    pub fn answer(&self) -> Option<&Track> {
        self.answer.as_ref()
    }

    pub fn tried(&self) -> &[Tried] {
        &self.tried
    }

    pub fn state(&self) -> &State {
        &self.state
    }

    /// The button says that the result is copied.
    pub fn is_copied(&self) -> bool {
        self.is_copied
    }

    pub fn source(&self) -> &Source {
        &self.source
    }

    /// Nothing is heard here any longer.
    pub fn hush(&self, cx: &mut Context<Self>) {
        self.sampler.update(cx, |sampler, cx| sampler.stop(cx));
    }

    /// Gives the keyboard to the field, if there is a guess to write. `false` when there is none.
    pub fn take_keyboard(&self, window: &mut Window, cx: &mut App) -> bool {
        let is_guessing = self.phase == Phase::Guessing;
        if is_guessing {
            self.field.update(cx, |field, cx| field.focus(window, cx));
        }
        is_guessing
    }

    /// Does what a key asks for. `false` leaves it to the control that has the keyboard.
    pub fn on_key(&mut self, key: &str, window: &mut Window, cx: &mut Context<Self>) -> bool {
        match key {
            // The songs found go first, the game after them.
            "escape" => self.field.update(cx, |field, cx| field.forget(cx)),
            "space" if self.phase == Phase::Guessing => {
                let is_taken = window.focused(cx).is_some_and(|focus| focus.tab_stop)
                    || self.field.read(cx).is_focused(window, cx);
                if !is_taken {
                    self.play(cx);
                }
                !is_taken
            }
            _ => false,
        }
    }

    /// What hangs over the window of the game.
    pub fn over(&self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        if self.phase != Phase::Guessing {
            return None;
        }
        self.field.update(cx, |field, cx| field.list(window, cx))
    }

    /// Draws the song of a new round.
    fn begin(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        (self.phase, self.answer, self.is_copied) = (Phase::Drawing, None, false);
        self.tried.clear();
        self.sampler.update(cx, |sampler, cx| sampler.dismiss(cx));
        self.field.update(cx, |field, cx| field.clear(window, cx));
        cx.notify();
        let (source, lately) = (self.source.clone(), self.state.recent_song_ids.clone());
        let shelf = self.parts.shelf.clone();
        let work = move |reader: &shelf::Reader| guessr::draw(reader, &source, &lately);
        self._round = shelf::ask(self, &shelf, cx, work, Self::drawn);
    }

    fn drawn(&mut self, drawn: Result<Option<Track>, String>, cx: &mut Context<Self>) {
        cx.notify();
        let answer = drawn.unwrap_or_else(|error| {
            log::warn!("a round of Song Guessr: {error}");
            None
        });
        let Some(answer) = answer else {
            self.phase = Phase::Empty;
            return;
        };
        (self.phase, self.has_played, self.wants_keyboard) = (Phase::Guessing, false, true);
        let (song, file) = (answer.song.song_id.clone(), answer.path.clone());
        let round = self.sampler.update(cx, |sampler, cx| sampler.begin(&song, file, cx));
        self.measure(round, &answer, cx);
        self.answer = Some(answer);
    }

    /// Many songs begin with silence or fade in, which would waste the first attempts.
    fn measure(&mut self, round: u64, answer: &Track, cx: &mut Context<Self>) {
        self.is_measuring = true;
        let (song, path, offsets) = (answer.song.song_id.clone(), answer.path.clone(), self.offsets.clone());
        let store = self.parts.shelf.read(cx).store().clone();
        let measured = cx.background_spawn(async move {
            let silence = path.map_or(0.0, |path| offsets.get(&song, &path));
            let moment = store.read(|reader| guessr::moment(reader, &song)).unwrap_or_else(|error| {
                log::warn!("the moments of a song: {error}");
                None
            });
            (silence, moment)
        });
        self._measuring = cx.spawn(async move |game, cx| {
            let (silence, moment) = measured.await;
            let _ = game.update(cx, |game, cx| {
                game.is_measuring = false;
                let moment = moment.filter(|_| game.state.from_moment == Some(true));
                game.sampler.update(cx, |sampler, cx| sampler.measured(round, silence, moment, cx));
                cx.notify();
            });
        });
    }

    fn play(&mut self, cx: &mut Context<Self>) {
        self.sampler.update(cx, |sampler, cx| sampler.play(cx));
    }

    fn guess(&mut self, track: &Track, window: &mut Window, cx: &mut Context<Self>) {
        let Some(answer) = &self.answer else { return };
        let label = track.song.label();
        let is_right = answer.song.is_correct_guess(&track.song);
        self.attempt(if is_right { Tried::Right(label) } else { Tried::Wrong(label) }, window, cx);
    }

    fn attempt(&mut self, tried: Tried, window: &mut Window, cx: &mut Context<Self>) {
        if self.phase != Phase::Guessing {
            return;
        }
        let is_won = matches!(tried, Tried::Right(_));
        self.tried.push(tried);
        self.field.update(cx, |field, cx| field.clear(window, cx));
        if is_won || self.tried.len() == MAX_ATTEMPTS {
            self.finish(is_won, cx);
        } else {
            let count = self.tried.len();
            self.sampler.update(cx, |sampler, cx| sampler.attempted(count, cx));
            self.wants_keyboard = true;
            self.log.scroll_to_bottom();
        }
        cx.notify();
    }

    fn finish(&mut self, is_won: bool, cx: &mut Context<Self>) {
        (self.phase, self.result) = (Phase::Over { is_won }, ScrollHandle::new());
        self.sampler.update(cx, |sampler, cx| sampler.dismiss(cx));
        let Some(song) = self.answer.as_ref().map(|answer| answer.song.clone()) else { return };
        let skips = self.tried.iter().filter(|tried| **tried == Tried::Skipped).count();
        let (id, attempts) = (song.song_id.clone(), self.tried.len());
        self.state.count_round(&RoundResult {
            won: is_won,
            attempt_index: (attempts - 1) as f64,
            at: nemora_core::time::now_ms() as f64,
            skips: Some(skips as f64),
            answer: Some(song),
        });
        self.save(cx);
        // Smart Shuffle brings back a song that was not recognized.
        let (attempts, pool) = (is_won.then_some(attempts as u8), self.source.kind.key());
        let record = move |host: &Native| core::record(host.app(), &id, attempts, Some(pool));
        self.parts.work("a round of Song Guessr", cx, record, |_, _, _| ());
    }

    fn save(&self, cx: &App) {
        let to_save = self.to_save.clone();
        *to_save.lock().unwrap_or_else(PoisonError::into_inner) = self.state.save();
        let saved = move || to_save.lock().unwrap_or_else(PoisonError::into_inner).clone();
        self.parts.work("the game of Song Guessr", cx, |host| core::keep(host.app(), saved), |_, _, _| ());
    }

    /// A new round with the songs of another source. An artist or an album is not kept for later.
    fn take_source(&mut self, source: Source, window: &mut Window, cx: &mut Context<Self>) {
        let kept = match source.kind {
            PoolKind::Library => Some(SavedPool::Library),
            PoolKind::Playlist => Some(SavedPool::Playlist),
            PoolKind::Genre => Some(SavedPool::Genre),
            PoolKind::Unsure => Some(SavedPool::Unsure),
            PoolKind::Artist | PoolKind::Album => None,
        };
        if let Some(kept) = kept {
            (self.state.pool_type, self.state.pool_id) = (kept, source.id.clone());
            self.save(cx);
        }
        self.source = source;
        self.begin(window, cx);
    }

    fn begin_at_moment(&mut self, is_on: bool, cx: &mut Context<Self>) {
        self.state.from_moment = Some(is_on);
        self.save(cx);
        cx.notify();
    }

    fn copy(&mut self, is_won: bool, cx: &mut Context<Self>) {
        let tried: Vec<Attempt> = self.tried.iter().map(Tried::shared).collect();
        let shared = build_share_text(&tried, is_won, &cx.global::<Words>().t("songGuessr.roundLabel"));
        cx.write_to_clipboard(ClipboardItem::new_string(shared));
        self.is_copied = true;
        cx.notify();
        self._copied = cx.spawn(async move |game, cx| {
            cx.background_executor().timer(COPIED).await;
            let _ = game.update(cx, |game, cx| {
                game.is_copied = false;
                cx.notify();
            });
        });
    }

    fn play_answer(&self, cx: &App) {
        if let Some(answer) = &self.answer {
            self.parts.deck.read(cx).press(Press::Play(answer.song.song_id.clone()));
        }
    }

    fn head(&self, t: &Tokens, words: &Words, cx: &mut Context<Self>) -> Div {
        let leave = |id: &'static str, icon: &'static str, words: SharedString, leave: Leave| {
            Button::new(id).icon(icon).tooltip(words).on_click(cx.listener(move |_, _, _, cx| cx.emit(leave)))
        };
        let buttons = window_buttons([
            leave("game-minimize", "remove", words.t("songGuessr.minimize"), Leave::PutAway),
            leave("game-close", "close", words.t("songGuessr.close"), Leave::Close),
        ]);
        let streak = self.state.stats.current_streak() as usize;
        let chip = (streak > 0).then(|| {
            div()
                .id("guessr-streak")
                .debug_selector(|| "guessr-streak".into())
                .relative()
                .flex()
                .items_center()
                .gap(tw(1.0))
                .rounded_full()
                .bg(t.accent_soft)
                .py(tw(1.0))
                .pl(tw(1.5))
                .pr(tw(2.5))
                .child(icon("local_fire_department", 16.0, true, t.echo))
                .child(tabular(text(streak.to_string(), 12.0, 16.0, 600.0, t.echo)))
                .child(Tip::new("guessr-streak", words.count("songGuessr.streakChip", streak)))
        });
        let middle = div().flex_none().flex().items_center().gap(tw(3.0)).children(chip).child(buttons);
        header("graphic_eq", words.t("songGuessr.promptTitle"), None, middle, t)
    }

    /// The round, as far as it is.
    fn round(&mut self, t: &Tokens, words: &Words, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        match self.phase {
            Phase::Drawing => still()
                .child(div().mb(tw(3.0)).child(busy("guessr-drawing", 30.0, t.echo)))
                .child(text(words.t("songGuessr.loading"), 12.0, 16.0, 400.0, t.ink_dim))
                .into_any_element(),
            Phase::Empty => self.nothing(t, words, cx).into_any_element(),
            Phase::Guessing => self.guessing(t, words, window, cx).into_any_element(),
            Phase::Over { is_won } => self.outcome(is_won, t, words, cx).into_any_element(),
        }
    }

    fn nothing(&self, t: &Tokens, words: &Words, cx: &mut Context<Self>) -> Div {
        let sign = div().mb(tw(4.0)).flex().items_center().justify_center().size(tw(16.0));
        let sign = sign.rounded_full().bg(t.surface_2).text_color(t.ink_faint);
        let hint = match self.source.kind {
            PoolKind::Artist => "songGuessr.noArtistRoundHint",
            PoolKind::Album => "songGuessr.noAlbumRoundHint",
            _ => "songGuessr.noRoundHint",
        };
        let hint = text(words.t(hint), 13.5, 18.0, 400.0, t.ink_dim).whitespace_normal().text_center();
        let again = Button::new("guessr-again")
            .label(words.t("songGuessr.tryAgain"))
            .icon("refresh")
            .on_click(cx.listener(|game, _, window, cx| game.begin(window, cx)));
        still()
            .child(sign.child(glyph("library_music", 30.0, false)))
            .child(text(words.t("songGuessr.noRound"), 15.0, 20.0, 600.0, t.ink))
            .child(hint.mt(tw(2.0)).max_w(css(384.0)))
            .child(div().mt(tw(5.0)).child(again))
    }
}

impl Tried {
    fn shared(&self) -> Attempt {
        match self {
            Self::Skipped => Attempt::Skip,
            Self::Wrong(_) => Attempt::Wrong,
            Self::Right(_) => Attempt::Correct,
        }
    }

    /// The colour of its mark.
    fn color(&self, t: &Tokens) -> Rgba {
        match self {
            Self::Skipped => t.ink_faint,
            Self::Wrong(_) => t.danger,
            Self::Right(_) => t.echo,
        }
    }

    /// What was guessed.
    fn label(&self, words: &Words) -> SharedString {
        match self {
            Self::Skipped => words.t("songGuessr.skipped"),
            Self::Wrong(label) | Self::Right(label) => label.clone().into(),
        }
    }
}

/// The middle of the window, for a round that has no song yet.
fn still() -> Div {
    div().flex_1().min_h_0().flex().flex_col().items_center().justify_center().px(tw(4.0))
}

fn volume_of(deck: &Entity<Deck>, cx: &App) -> (f64, bool) {
    let bar = deck.read(cx).bar();
    (bar.volume, bar.is_muted)
}

/// The source of the rounds in the saved game.
fn source_of(state: &State) -> Source {
    let kind = match state.pool_type {
        SavedPool::Library => PoolKind::Library,
        SavedPool::Playlist => PoolKind::Playlist,
        SavedPool::Genre => PoolKind::Genre,
        SavedPool::Unsure => PoolKind::Unsure,
    };
    Source { kind, id: state.pool_id.clone() }
}

impl Render for Guessr {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (t, words) = (cx.global::<Tokens>().clone(), cx.global::<Words>().clone());
        if std::mem::take(&mut self.wants_keyboard) {
            cx.defer_in(window, |game, window, cx| {
                game.take_keyboard(window, cx);
            });
        }
        let game = cx.weak_entity();
        let from_moment = Checkbox::new("guessr-from-moment", self.state.from_moment == Some(true))
            .label(words.t("songGuessr.fromMoment"))
            .on_change(move |is_on, _, cx| {
                let _ = game.update(cx, |game, cx| game.begin_at_moment(*is_on, cx));
            });
        div().size_full().flex().flex_col().text_color(t.ink).child(self.head(&t, &words, cx)).child(
            div()
                .flex_1()
                .min_h_0()
                .flex()
                .flex_col()
                .px(tw(6.0))
                .py(tw(5.0))
                .child(self.sources(&t, &words, cx))
                .child(div().flex_none().flex().pt(tw(4.0)).px(tw(2.0)).mb(tw(4.0)).child(from_moment))
                .child(self.round(&t, &words, window, cx)),
        )
    }
}
