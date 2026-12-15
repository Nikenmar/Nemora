//! The lyrics of the playing song as the mini player and the full screen show them
//! (`LyricsContainer.tsx`, `useSkipLyricsLines.ts`): asked for while one of them shows lyrics, and
//! followed line by line.

use std::path::PathBuf;
use std::time::Duration;

use gpui_kit::{Context, Entity, SharedString, Task};
use nemora_app::lyrics::{LyricLine, LyricsLineText, SongLyrics};

use crate::deck::Deck;
use crate::shapes::{Shape, Shapes};
use crate::words::Words;

/// How often the place in the song is looked at. The view looks ten times a second.
const TICK: Duration = Duration::from_millis(50);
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
    fn of(text: &LyricsLineText) -> Self {
        match text {
            LyricsLineText::Plain(text) => Self::Plain(text.trim().to_owned().into()),
            LyricsLineText::Words(words) => {
                let word = |word: &nemora_app::lyrics::SyncedLyricsLineWord| Word {
                    text: word.text.clone().into(),
                    start: word.start,
                    end: word.end,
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
    fn of(line: &LyricLine) -> Self {
        let sung = Text::of(&line.original_text);
        let romanized = line.romanized_text.as_ref().map(Text::of).filter(|text| !text.is_empty());
        let copy = sung.joined();
        let own = romanized.unwrap_or(sung);
        let translated = line.translated_texts.first().map(|translated| Text::of(&translated.text));
        let (text, above) = match translated {
            Some(translated) => (translated, Some(own)),
            None => (own, None),
        };
        Self { text, above, sung: copy, start: line.start.unwrap_or(0.0), end: line.end.unwrap_or(0.0) }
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
    /// Lyrics without times, which the players do not show.
    Unsynced,
    Synced {
        lines: Vec<Line>,
        credit: Credit,
    },
}

impl Found {
    fn of(lyrics: Option<&SongLyrics>) -> Self {
        let Some(SongLyrics { source, lyrics, .. }) = lyrics else { return Self::Nothing };
        if !lyrics.is_synced || lyrics.parsed_lyrics.is_empty() {
            return Self::Unsynced;
        }
        let mut lines: Vec<Line> = lyrics.parsed_lyrics.iter().map(Line::of).collect();
        let first = lines[0].start;
        if first != 0.0 {
            let before = SharedString::from(BEFORE);
            let end = first + lyrics.offset.unwrap_or(0.0);
            let text = Text::Plain(before.clone());
            lines.insert(0, Line { text, above: None, sung: before, start: 0.0, end });
        }
        let credit = Credit {
            source: (source != OWN).then(|| capitalized(source).into()),
            copyright: lyrics.copyright.clone().filter(|text| !text.is_empty()).map(Into::into),
            is_translated: lyrics.is_translated,
        };
        Self::Synced { lines, credit }
    }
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
    ticking: Option<Task<()>>,
}

impl Lyrics {
    pub fn new(deck: Entity<Deck>, shapes: Entity<Shapes>, cx: &mut Context<Self>) -> Self {
        cx.observe(&deck, |lyrics, _, cx| lyrics.follow(cx)).detach();
        cx.observe(&shapes, |lyrics, _, cx| lyrics.follow(cx)).detach();
        Self {
            deck,
            shapes,
            found: Found::Waiting,
            edition: 0,
            had_lines: false,
            asked: None,
            in_mini: false,
            in_full: true,
            place: (None, None, 0),
            asking: None,
            ticking: None,
        }
    }

    pub fn found(&self) -> &Found {
        &self.found
    }

    /// Changes with what is found.
    pub fn edition(&self) -> usize {
        self.edition
    }

    pub fn is_wanted_in(&self, shape: Shape) -> bool {
        match shape {
            Shape::Normal => false,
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
        self.is_wanted_in(self.shapes.read(cx).shape())
    }

    /// Asks for the lyrics of a new song, and keeps the place in them.
    fn follow(&mut self, cx: &mut Context<Self>) {
        if !self.is_shown(cx) {
            self.ticking = None;
            return;
        }
        let deck = self.deck.read(cx);
        let file = deck.bar().song.as_ref().and_then(|song| song.path.clone());
        let is_playing = deck.bar().is_playing;
        if file != self.asked || (file.is_none() && self.found == Found::Waiting) {
            self.asked = file;
            self.ask(cx);
        }
        self.look(cx);
        if !is_playing || !matches!(self.found, Found::Synced { .. }) {
            self.ticking = None;
        } else if self.ticking.is_none() {
            self.ticking = Some(cx.spawn(async move |lyrics, cx| {
                loop {
                    cx.background_executor().timer(TICK).await;
                    if lyrics.update(cx, Self::look).is_err() {
                        return;
                    }
                }
            }));
        }
    }

    fn ask(&mut self, cx: &mut Context<Self>) {
        self.had_lines = self.has_lines();
        self.asking = None;
        let language = cx.global::<Words>().language().to_owned();
        let Some(answers) = self.deck.read(cx).lyrics(language) else { return self.take(Found::Nothing, cx) };
        self.take(Found::Waiting, cx);
        // Over a profile that only is read they are there at once, for the first frame.
        while let Ok(lyrics) = answers.try_recv() {
            self.take(Found::of(lyrics.as_ref()), cx);
        }
        self.asking = Some(cx.spawn(async move |this, cx| {
            while let Ok(lyrics) = answers.recv().await {
                let found = Found::of(lyrics.as_ref());
                let is_there = this.update(cx, |this, cx| {
                    this.take(found, cx);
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
        assert_eq!(Found::of(Some(&lyrics("one\ntwo", "LRCLIB"))), Found::Unsynced);
        assert_eq!(Found::of(None), Found::Nothing);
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
