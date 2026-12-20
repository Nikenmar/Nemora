//! The lyrics of the playing song as their page, the mini player and the full screen show them
//! (`LyricsPage.tsx`, `LyricsContainer.tsx`, `useSkipLyricsLines.ts`): asked for while one of them
//! is open, and followed line by line.

use std::path::{Path, PathBuf};
use std::time::Duration;

use gpui_kit::{Context, Entity, SharedString, Task};
use nemora_app::lyrics::{LyricLine, LyricsLineText, SongLyrics, to_lrc};

use crate::deck::Deck;
use crate::navigation::{Navigation, Page};
use crate::parts::Parts;
use crate::player::{LyricsChange, LyricsLook};
use crate::playlists::notice;
use crate::shapes::{Shape, Shapes};
use crate::timing::Ticker;
use crate::words::Words;

/// How often the place in the song is looked at: on the beat of the other things that move while a
/// song plays (`timing.rs`), so a new line is drawn in their frame. The view looks ten times a second.
const TICK: Duration = Duration::from_millis(33);
/// How much earlier than written a line begins, in seconds. The player stops at a whole sample, so
/// after a jump to a line it may be a hair before it.
const EARLY: f64 = 0.01;
/// What stands for the time before the first line.
const BEFORE: &str = "•••";
/// The source of lyrics that came with the song or from the user, which are not credited.
const OWN: &str = "IN_SONG_LYRICS";

#[derive(Debug, Clone, PartialEq)]
pub struct Word {
    pub text: SharedString,
    pub start: f64,
    pub end: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Text {
    Plain(SharedString),
    /// Every word has a time of its own.
    Words(Vec<Word>),
}

impl Text {
    /// `offset` is in seconds (the `[offset:…]` of the lyrics).
    fn of(text: &LyricsLineText, offset: f64) -> Self {
        match text {
            LyricsLineText::Plain(text) => Self::Plain(text.trim().to_owned().into()),
            LyricsLineText::Words(words) => {
                let word = |word: &nemora_app::lyrics::SyncedLyricsLineWord| Word {
                    text: word.text.clone().into(),
                    start: word.start + offset,
                    end: word.end + offset,
                };
                Self::Words(words.iter().map(word).collect())
            }
        }
    }

    fn is_empty(&self) -> bool {
        match self {
            Self::Plain(text) => text.is_empty(),
            Self::Words(words) => words.is_empty(),
        }
    }

    fn joined(&self) -> SharedString {
        match self {
            Self::Plain(text) => text.clone(),
            Self::Words(words) => words.iter().map(|word| word.text.as_ref()).collect::<Vec<_>>().join(" ").into(),
        }
    }
}

/// A line with its time.
#[derive(Debug, Clone, PartialEq)]
pub struct Line {
    /// A translation, or else the line in Latin letters, or else the line as it is sung.
    pub text: Text,
    /// Over a translation: what it translates.
    pub above: Option<Text>,
    /// The line as it is sung, for the clipboard.
    pub sung: SharedString,
    /// In seconds.
    pub start: f64,
    pub end: f64,
}

impl Line {
    fn of(line: &LyricLine, offset: f64) -> Self {
        let read = |text: &LyricsLineText| Text::of(text, offset);
        let sung = read(&line.original_text);
        let romanized = line.romanized_text.as_ref().map(read).filter(|text| !text.is_empty());
        let copy = sung.joined();
        let own = romanized.unwrap_or(sung);
        let translated = line.translated_texts.first().map(|translated| read(&translated.text));
        let (text, above) = match translated {
            Some(translated) => (translated, Some(own)),
            None => (own, None),
        };
        let at = |seconds: Option<f64>| seconds.unwrap_or(0.0) + offset;
        Self { text, above, sung: copy, start: at(line.start), end: at(line.end) }
    }

    /// How much of it is sung at `position`, 0 to 1.
    pub fn progress(&self, position: f64) -> f32 {
        ((position - self.start) / (self.end - self.start)).clamp(0.0, 1.0) as f32
    }
}

/// Whose the lyrics are.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Credit {
    pub source: Option<SharedString>,
    pub copyright: Option<SharedString>,
    pub is_translated: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Found {
    /// Nobody has answered yet.
    Waiting,
    Nothing,
    /// Lyrics without times, which only their page shows.
    Unsynced {
        lines: Vec<Line>,
        credit: Credit,
    },
    Synced {
        lines: Vec<Line>,
        credit: Credit,
    },
}

impl Found {
    fn of(lyrics: Option<&SongLyrics>) -> Self {
        let Some(SongLyrics { source, lyrics, .. }) = lyrics else { return Self::Nothing };
        let offset = if lyrics.is_synced { lyrics.offset.unwrap_or(0.0) } else { 0.0 };
        let mut lines: Vec<Line> = lyrics.parsed_lyrics.iter().map(|line| Line::of(line, offset)).collect();
        let Some(first) = lines.first().map(|line| line.start) else { return Self::Nothing };
        let credit = Credit {
            source: (source != OWN).then(|| capitalized(source).into()),
            copyright: lyrics.copyright.clone().filter(|text| !text.is_empty()).map(Into::into),
            is_translated: lyrics.is_translated,
        };
        if !lyrics.is_synced {
            return Self::Unsynced { lines, credit };
        }
        if first > 0.0 {
            let before = SharedString::from(BEFORE);
            let text = Text::Plain(before.clone());
            lines.insert(0, Line { text, above: None, sung: before, start: 0.0, end: first });
        }
        Self::Synced { lines, credit }
    }
}

/// What the user asks of the lyrics on their page.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Act {
    /// Shows what the network has, beside what is kept.
    ShowOnline,
    /// Asks the network again and keeps the answer.
    Refresh,
    /// Shows what is kept.
    ShowSaved,
    /// Keeps what is shown as the user's own.
    Save,
    Translate,
    /// Writes the lines in Latin letters.
    Romanize,
    /// Takes the last two off.
    Reset,
}

/// `toCapitalCase.ts`.
fn capitalized(name: &str) -> String {
    let word = |word: &str| {
        let mut letters = word.chars();
        let first = letters.next().into_iter().flat_map(char::to_uppercase);
        first.chain(letters.flat_map(char::to_lowercase)).collect::<String>()
    };
    name.split_whitespace().map(word).collect::<Vec<_>>().join(" ")
}

/// What is drawn of the place in the song: the line, its word and how far its bar has come.
type Place = (Option<usize>, Option<usize>, u8);

pub struct Lyrics {
    deck: Entity<Deck>,
    shapes: Entity<Shapes>,
    navigation: Entity<Navigation>,
    /// As they were found, and as the user has had them changed.
    song: Option<SongLyrics>,
    /// The library keeps what is shown.
    is_kept: bool,
    /// What the user has asked for and waits for.
    busy: Option<Act>,
    found: Found,
    /// Changes with what is found.
    edition: usize,
    /// The song before had lyrics to show, and nobody has answered for this one yet.
    had_lines: bool,
    /// The file they were asked for.
    asked: Option<PathBuf>,
    /// The user wants them in the mini player and in the full screen.
    in_mini: bool,
    in_full: bool,
    place: Place,
    asking: Option<Task<()>>,
    ticker: Ticker,
}

impl Lyrics {
    pub fn new(
        deck: Entity<Deck>,
        shapes: Entity<Shapes>,
        navigation: Entity<Navigation>,
        cx: &mut Context<Self>,
    ) -> Self {
        cx.observe(&deck, |lyrics, _, cx| lyrics.follow(cx)).detach();
        cx.observe(&shapes, |lyrics, _, cx| lyrics.follow(cx)).detach();
        cx.observe(&navigation, |lyrics, _, cx| lyrics.follow(cx)).detach();
        Self {
            deck,
            shapes,
            navigation,
            song: None,
            is_kept: true,
            busy: None,
            found: Found::Waiting,
            edition: 0,
            had_lines: false,
            asked: None,
            in_mini: false,
            in_full: true,
            place: (None, None, 0),
            asking: None,
            ticker: Ticker::default(),
        }
    }

    pub fn found(&self) -> &Found {
        &self.found
    }

    /// What is shown, in the core's own words.
    pub fn song(&self) -> Option<&SongLyrics> {
        self.song.as_ref()
    }

    pub fn is_kept(&self) -> bool {
        self.is_kept
    }

    /// They come from the network, whether the library keeps them or not.
    pub fn is_found(&self) -> bool {
        self.song.as_ref().is_some_and(|song| song.source != OWN)
    }

    /// The line to tell of at `position`, and when it is sung: the last one begun, or the first.
    pub fn moment(&self, position: f64) -> Option<(SharedString, Option<f64>)> {
        let (lines, has_times) = match &self.found {
            Found::Synced { lines, .. } => (lines, true),
            Found::Unsynced { lines, .. } => (lines, false),
            _ => return None,
        };
        let mut lines = lines.iter().filter(|line| !line.sung.is_empty() && line.sung.as_ref() != BEFORE).peekable();
        let first = *lines.peek()?;
        let begun = |line: &&Line| has_times && line.start <= position + EARLY;
        let line = lines.rfind(begun).unwrap_or(first);
        Some((line.sung.clone(), has_times.then_some(line.start)))
    }

    pub fn busy(&self) -> Option<Act> {
        self.busy
    }

    /// Changes with what is found.
    pub fn edition(&self) -> usize {
        self.edition
    }

    /// Whether the user wants them in this shape of the window; in the application they have a page.
    pub fn is_wanted_in(&self, shape: Shape) -> bool {
        match shape {
            Shape::Normal => true,
            Shape::Mini => self.in_mini,
            Shape::Full => self.in_full,
        }
    }

    /// Whether there are lines to show. Between two songs it answers for the one before, so the full
    /// screen does not move there and back.
    pub fn has_lines(&self) -> bool {
        match self.found {
            Found::Waiting => self.had_lines,
            _ => matches!(self.found, Found::Synced { .. }),
        }
    }

    /// The line sung now.
    pub fn line(&self) -> Option<usize> {
        self.place.0
    }

    pub fn position(&self, cx: &gpui_kit::App) -> f64 {
        self.deck.read(cx).position()
    }

    /// Shows the lyrics in the shape the window has, or no longer.
    pub fn toggle(&mut self, cx: &mut Context<Self>) {
        match self.shapes.read(cx).shape() {
            Shape::Normal => return,
            Shape::Mini => self.in_mini = !self.in_mini,
            Shape::Full => self.in_full = !self.in_full,
        }
        self.follow(cx);
        cx.notify();
    }

    /// Goes to the line after the one sung now, or to the one before it.
    pub fn skip(&mut self, is_forward: bool, cx: &mut Context<Self>) {
        if !self.is_shown(cx) {
            return;
        }
        let Found::Synced { lines, .. } = &self.found else { return };
        let to = self.place.0.and_then(|line| if is_forward { line.checked_add(1) } else { line.checked_sub(1) });
        if let Some(line) = to.and_then(|line| lines.get(line)) {
            let start = line.start;
            self.deck.update(cx, |deck, cx| deck.seek(start, cx));
        }
    }

    fn is_shown(&self, cx: &Context<Self>) -> bool {
        match self.shapes.read(cx).shape() {
            Shape::Normal => *self.navigation.read(cx).page() == Page::Lyrics,
            shape => self.is_wanted_in(shape),
        }
    }

    /// Does what the user asks of the lyrics; nothing over a profile that is only read.
    pub fn act(act: Act, parts: &Parts, cx: &mut gpui_kit::App) {
        let this = parts.lyrics.read(cx);
        if this.busy.is_some() {
            return;
        }
        let (Some(live), Some(playing)) = (parts.live(cx), parts.deck.read(cx).bar().song.clone()) else { return };
        let Some(file) = playing.path.clone() else { return };
        let shown = this.song.clone();
        if act == Act::Save {
            let Some(shown) = shown else { return };
            let saved = live.save_lyrics(to_lrc(&shown), &file, cx);
            parts.lyrics.update(cx, |lyrics, cx| lyrics.wait(act, cx));
            return parts.after(saved, cx, move |is_saved, parts, cx| {
                let kept = is_saved.then(|| SongLyrics { source: OWN.to_owned(), ..shown });
                parts.lyrics.update(cx, |lyrics, cx| lyrics.answer(act, &file, kept, cx));
            });
        }
        let find = |look| live.find_lyrics(playing.title.clone(), &file, look, cx);
        let change = |change| shown.clone().map(|shown| live.change_lyrics(shown, change, cx));
        let answer = match act {
            Act::ShowOnline => Some(find(LyricsLook::Online { is_kept: false })),
            Act::Refresh => Some(find(LyricsLook::Online { is_kept: true })),
            Act::ShowSaved => Some(find(LyricsLook::Saved)),
            Act::Translate => change(LyricsChange::Translated(cx.global::<Words>().language().to_owned())),
            Act::Romanize => change(LyricsChange::Latin),
            Act::Reset => change(LyricsChange::AsSung),
            Act::Save => None,
        };
        let Some(answer) = answer else { return };
        parts.lyrics.update(cx, |lyrics, cx| lyrics.wait(act, cx));
        parts.after(answer, cx, move |found, parts, cx| {
            let told = match act {
                Act::ShowOnline => Some(("lyricsUpdateFailed", "lyricsPage.noOnlineLyrics")),
                Act::Refresh => Some(("OnlineLyricsRefreshFailed", "lyricsPage.onlineLyricsRefreshFailed")),
                Act::ShowSaved => Some(("offlineLyricsFetchFailed", "lyricsPage.noOfflineLyrics")),
                // These say themselves how it went.
                _ => None,
            };
            if let Some((id, key)) = told.filter(|_| found.is_none()) {
                let words = cx.global::<Words>().t(key);
                parts.tell(notice(id, words).icon("warning"), cx);
            }
            parts.lyrics.update(cx, |lyrics, cx| lyrics.answer(act, &file, found, cx));
        });
    }

    fn wait(&mut self, act: Act, cx: &mut Context<Self>) {
        self.busy = Some(act);
        cx.notify();
    }

    /// Takes what came of `act` for the song in `file`. What is shown stays when nothing did.
    fn answer(&mut self, act: Act, file: &Path, found: Option<SongLyrics>, cx: &mut Context<Self>) {
        self.busy = None;
        cx.notify();
        let Some(found) = found.filter(|_| self.asked.as_deref() == Some(file)) else { return };
        self.is_kept = match act {
            Act::ShowOnline => false,
            Act::Refresh | Act::ShowSaved | Act::Save => true,
            Act::Translate | Act::Romanize | Act::Reset => self.is_kept,
        };
        self.take(Found::of(Some(&found)), cx);
        self.song = Some(found);
        self.follow(cx);
    }

    /// Looks for them again: they have been written anew.
    pub fn again(&mut self, cx: &mut Context<Self>) {
        self.asked = None;
        self.follow(cx);
    }

    /// Asks for the lyrics of a new song, and keeps the place in them.
    fn follow(&mut self, cx: &mut Context<Self>) {
        if !self.is_shown(cx) {
            return self.ticker = Ticker::default();
        }
        let deck = self.deck.read(cx);
        let file = deck.bar().song.as_ref().and_then(|song| song.path.clone());
        let is_playing = deck.bar().is_playing;
        if file != self.asked || (file.is_none() && self.found == Found::Waiting) {
            self.asked = file;
            self.ask(cx);
        }
        self.look(cx);
        let is_moving = is_playing && matches!(self.found, Found::Synced { .. });
        self.ticker.run(is_moving, TICK, Self::look, cx);
    }

    fn ask(&mut self, cx: &mut Context<Self>) {
        self.had_lines = self.has_lines();
        self.asking = None;
        self.song = None;
        self.is_kept = true;
        let language = cx.global::<Words>().language().to_owned();
        let Some(answers) = self.deck.read(cx).lyrics(language, cx) else { return self.take(Found::Nothing, cx) };
        self.take(Found::Waiting, cx);
        // Over a profile that only is read they are there at once, for the first frame.
        while let Ok(lyrics) = answers.try_recv() {
            self.take(Found::of(lyrics.as_ref()), cx);
            self.song = lyrics;
        }
        self.asking = Some(cx.spawn(async move |this, cx| {
            while let Ok(lyrics) = answers.recv().await {
                let found = Found::of(lyrics.as_ref());
                let is_there = this.update(cx, |this, cx| {
                    this.take(found, cx);
                    this.song = lyrics;
                    this.follow(cx);
                });
                if is_there.is_err() {
                    return;
                }
            }
        }));
    }

    fn take(&mut self, found: Found, cx: &mut Context<Self>) {
        self.found = found;
        self.edition += 1;
        self.place = (None, None, 0);
        cx.notify();
    }

    /// Draws the lyrics again if the song has moved on by anything that shows.
    fn look(&mut self, cx: &mut Context<Self>) {
        let place = match &self.found {
            Found::Synced { lines, .. } => place_in(lines, self.deck.read(cx).position()),
            _ => (None, None, 0),
        };
        if place != self.place {
            self.place = place;
            cx.notify();
        }
    }
}

/// Whether what lasts from `start` to `end` is sung at `position`. In 3.0.5 its first moment was not
/// of it, so a line pressed during a pause was not lit.
pub fn is_sung(start: f64, end: f64, position: f64) -> bool {
    (start..end).contains(&(position + EARLY))
}

fn place_in(lines: &[Line], position: f64) -> Place {
    let is_sung = |start: f64, end: f64| is_sung(start, end, position);
    let Some(at) = lines.iter().position(|line| is_sung(line.start, line.end)) else { return (None, None, 0) };
    let word = match &lines[at].text {
        Text::Words(words) => words.iter().position(|word| is_sung(word.start, word.end)),
        Text::Plain(_) => None,
    };
    // Half a pixel of the bar, which is no wider than 64.
    (Some(at), word, (lines[at].progress(position) * 128.0) as u8)
}

#[cfg(test)]
mod tests {
    use super::{Found, Line, SongLyrics, Text, place_in};
    use nemora_app::lyrics::{LyricsType, TranslatedLyricLine, parse_lyrics};

    fn lyrics(text: &str, source: &str) -> SongLyrics {
        SongLyrics {
            title: "A song".into(),
            source: source.into(),
            lyrics_type: LyricsType::Synced,
            link: None,
            lyrics: parse_lyrics(text),
            is_offline_lyrics_available: true,
        }
    }

    fn lines(found: Found) -> Vec<Line> {
        match found {
            Found::Synced { lines, .. } => lines,
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn a_line_stands_for_the_time_before_the_first() {
        let found = lines(Found::of(Some(&lyrics("[00:02.00]one\n[00:04.00]two", "LRCLIB"))));
        let shown: Vec<_> = found.iter().map(|line| (line.sung.as_ref(), line.start)).collect();
        assert_eq!(shown, [("•••", 0.0), ("one", 2.0), ("two", 4.0)]);
        assert_eq!(found[0].end, 2.0);
        let from_the_start = lines(Found::of(Some(&lyrics("[00:00.00]one\n[00:04.00]two", "LRCLIB"))));
        assert_eq!(from_the_start.len(), 2);
    }

    #[test]
    fn lyrics_without_times_and_none_are_told_apart() {
        let Found::Unsynced { lines, .. } = Found::of(Some(&lyrics("one\ntwo", "LRCLIB"))) else { panic!() };
        let shown: Vec<_> = lines.iter().map(|line| line.sung.as_ref()).collect();
        assert_eq!(shown, ["one", "two"]);
        assert_eq!(Found::of(None), Found::Nothing);
    }

    #[test]
    fn the_offset_moves_every_time() {
        let text = "[offset:500]\n[00:02.00]one\n[00:04.00]two <00:05.00>words";
        let found = lines(Found::of(Some(&lyrics(text, "LRCLIB"))));
        let times: Vec<_> = found.iter().map(|line| (line.start, line.end)).collect();
        assert_eq!(times, [(0.0, 2.5), (2.5, 4.5), (4.5, f64::INFINITY)]);
        let Text::Words(words) = &found[2].text else { panic!() };
        assert_eq!((words[0].start, words[1].start), (4.5, 5.5));
    }

    #[test]
    fn only_what_was_found_elsewhere_is_credited() {
        let source = |name| match Found::of(Some(&lyrics("[00:00.00]one", name))) {
            Found::Synced { credit, .. } => credit.source,
            other => panic!("{other:?}"),
        };
        assert_eq!(source("LRCLIB").as_deref(), Some("Lrclib"));
        assert_eq!(source("IN_SONG_LYRICS"), None);
    }

    #[test]
    fn a_translation_stands_under_what_it_translates() {
        let mut song = lyrics("[00:00.00]one\n[00:04.00]two", "LRCLIB");
        let text = nemora_app::lyrics::LyricsLineText::Plain("eins".into());
        song.lyrics.parsed_lyrics[0].translated_texts.push(TranslatedLyricLine { lang: "de".into(), text });
        let found = lines(Found::of(Some(&song)));
        assert_eq!(found[0].text, Text::Plain("eins".into()));
        assert_eq!(found[0].above, Some(Text::Plain("one".into())));
        assert_eq!(found[0].sung, "one");
        assert_eq!(found[1].above, None);
    }

    #[test]
    fn the_place_follows_the_song() {
        let found = lines(Found::of(Some(&lyrics("[00:02.00]one\n[00:04.00]two\n[00:08.00]three", "LRCLIB"))));
        assert_eq!(place_in(&found, 1.0), (Some(0), None, 64));
        assert_eq!(place_in(&found, 2.0), (Some(1), None, 0));
        assert_eq!(place_in(&found, 1.999).0, Some(1));
        assert_eq!(place_in(&found, 3.0).0, Some(1));
        assert_eq!(place_in(&found, 7.0), (Some(2), None, 96));
        assert_eq!(place_in(&found, 1000.0).0, Some(3));
    }
}
