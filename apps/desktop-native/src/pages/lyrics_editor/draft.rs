//! The lines as the user edits them: their words, their times and the one being timed.

use std::fmt::Write;

use gpui_kit::SharedString;
use nemora_app::lyrics::{LyricsData, LyricsLineText};

/// What a new line says until it is written.
const EMPTY: &str = "•••";
/// A line nobody sings.
const INSTRUMENTAL: &str = "♪";

/// A word with a time of its own. Every time is in seconds.
#[derive(Debug, Clone, PartialEq)]
pub struct Word {
    pub text: SharedString,
    pub start: Option<f64>,
    pub end: Option<f64>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Text {
    Plain(SharedString),
    Words(Vec<Word>),
}

impl Text {
    pub fn joined(&self) -> SharedString {
        match self {
            Self::Plain(text) => text.clone(),
            Self::Words(words) => words.iter().map(|word| word.text.as_ref()).collect::<Vec<_>>().join(" ").into(),
        }
    }

    /// The same kind of text with other words. A word that stayed at its end of the line keeps its
    /// time.
    pub fn written(&self, text: &str) -> Self {
        let Self::Words(old) = self else { return Self::Plain(text.trim().to_owned().into()) };
        let new: Vec<&str> = text.split_whitespace().collect();
        let is_same = |(old, new): &(&Word, &&str)| old.text.as_ref() == **new;
        let before = old.iter().zip(&new).take_while(is_same).count();
        let most = old.len().min(new.len()) - before;
        let after = old.iter().rev().zip(new.iter().rev()).take(most).take_while(is_same).count();
        let word = |(at, text): (usize, &&str)| match at {
            at if at < before => old[at].clone(),
            at if at >= new.len() - after => old[old.len() + at - new.len()].clone(),
            _ => Word { text: SharedString::from((*text).to_owned()), start: None, end: None },
        };
        Self::Words(new.iter().enumerate().map(word).collect())
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Line {
    /// Its own for as long as the lines are edited.
    pub id: u64,
    pub text: Text,
    pub start: Option<f64>,
    pub end: Option<f64>,
}

/// The line being timed, and the word of it in a line whose words have times.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Active {
    pub line: usize,
    pub word: Option<usize>,
}

/// The song the lyrics are written down for.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Head {
    pub title: String,
    pub artists: Vec<String>,
    pub album: Option<String>,
    pub duration_ms: i64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Draft {
    lines: Vec<Line>,
    active: Option<Active>,
    /// The number of the next line.
    next: u64,
}

impl Draft {
    /// The lines of these lyrics, or an empty one to begin with.
    pub fn of(lyrics: Option<&LyricsData>) -> Self {
        let mut draft = Self { lines: Vec::new(), active: None, next: 0 };
        // `[offset:…]` is not written back, so the times have it in them.
        let offset = lyrics.filter(|lyrics| lyrics.is_synced).and_then(|lyrics| lyrics.offset).unwrap_or(0.0);
        // The last line has no end of its own.
        let time = |seconds: Option<f64>| {
            let seconds = seconds.filter(|seconds| seconds.is_finite())?;
            Some((((seconds + offset) * 1000.0).round() / 1000.0).max(0.0))
        };
        for line in lyrics.map(|lyrics| lyrics.parsed_lyrics.as_slice()).unwrap_or_default() {
            let text = match &line.original_text {
                LyricsLineText::Plain(text) => Text::Plain(text.trim().to_owned().into()),
                LyricsLineText::Words(words) => Text::Words(
                    words
                        .iter()
                        .map(|word| Word {
                            text: word.text.clone().into(),
                            start: time(Some(word.start)),
                            end: time(Some(word.end)),
                        })
                        .collect(),
                ),
            };
            let id = draft.number();
            draft.lines.push(Line { id, text, start: time(line.start), end: time(line.end) });
        }
        if draft.lines.is_empty() {
            draft.insert(0, EMPTY);
        }
        draft
    }

    fn number(&mut self) -> u64 {
        self.next += 1;
        self.next - 1
    }

    pub fn lines(&self) -> &[Line] {
        &self.lines
    }

    pub fn active(&self) -> Option<Active> {
        self.active
    }

    pub fn place(&self, id: u64) -> Option<usize> {
        self.lines.iter().position(|line| line.id == id)
    }

    /// The line sung at `position` by the times written so far.
    pub fn sung(&self, position: f64) -> Option<usize> {
        let is_sung = |line: &Line| {
            line.start.is_some_and(|start| crate::lyrics::is_sung(start, line.end.unwrap_or(f64::INFINITY), position))
        };
        self.lines.iter().rposition(is_sung)
    }

    /// What is timed now ends at `now`, and what comes after it begins.
    pub fn step(&mut self, now: f64) {
        let Some(Active { line, word }) = self.active else { return self.begin(0, now) };
        let Some(Line { text, .. }) = self.lines.get_mut(line) else { return };
        if let Text::Words(words) = text {
            if let Some(word) = word.and_then(|word| words.get_mut(word)) {
                word.end = Some(now);
            }
            let next = word.map_or(0, |word| word + 1);
            if let Some(word) = words.get_mut(next) {
                word.start = Some(now);
                self.active = Some(Active { line, word: Some(next) });
                return;
            }
        }
        self.lines[line].end = Some(now);
        self.active = None;
        self.begin(line + 1, now);
    }

    fn begin(&mut self, line: usize, now: f64) {
        if let Some(begun) = self.lines.get_mut(line) {
            begun.start = Some(now);
            self.active = Some(Active { line, word: None });
        }
    }

    /// Back to what came before; no time changes. 3.0.5 could not leave a line whose words have times.
    pub fn step_back(&mut self) {
        self.active = self.active.and_then(|Active { line, word }| match word {
            Some(word) => Some(Active { line, word: word.checked_sub(1) }),
            None => line.checked_sub(1).map(|line| Active { line, word: None }),
        });
    }

    /// Times go on from this line.
    pub fn choose(&mut self, id: u64) {
        self.active = self.place(id).map(|line| Active { line, word: None });
    }

    /// A line of nobody's words beside this one.
    pub fn add(&mut self, beside: u64, is_below: bool) {
        self.add_line(beside, is_below, EMPTY);
    }

    pub fn add_instrumental(&mut self, above: u64) {
        self.add_line(above, true, INSTRUMENTAL);
    }

    fn add_line(&mut self, beside: u64, is_below: bool, text: &'static str) {
        if let Some(line) = self.place(beside) {
            self.insert(line + usize::from(is_below), text);
        }
    }

    fn insert(&mut self, at: usize, text: &'static str) {
        let id = self.number();
        self.lines.insert(at, Line { id, text: Text::Plain(text.into()), start: None, end: None });
        // The active line stays the one it was.
        if let Some(active) = self.active.as_mut().filter(|active| active.line >= at) {
            active.line += 1;
        }
    }

    pub fn remove(&mut self, id: u64) {
        let Some(at) = self.place(id) else { return };
        self.lines.remove(at);
        self.active = match self.active {
            Some(active) if active.line == at => None,
            Some(active) if active.line > at => Some(Active { line: active.line - 1, ..active }),
            active => active,
        };
    }

    /// Writes a line anew. With `moves_neighbours` the line before ends where this one begins, and
    /// the next begins where it ends.
    pub fn write(&mut self, line: Line, moves_neighbours: bool) {
        let Some(at) = self.place(line.id) else { return };
        if moves_neighbours {
            if let Some((before, start)) = at.checked_sub(1).zip(line.start) {
                self.lines[before].end = Some(start);
            }
            if let Some((next, end)) = self.lines.get_mut(at + 1).zip(line.end) {
                next.start = Some(end);
            }
        }
        if let Some(active) = self.active.as_mut().filter(|active| active.line == at) {
            active.word = None;
        }
        self.lines[at] = line;
    }

    /// The text to keep (`LyricsEditorSavePrompt.tsx`). Lyrics in which nothing was timed stay
    /// without times.
    pub fn to_lrc(&self, song: &Head) -> String {
        let Head { title, artists, album, duration_ms } = song;
        let mut text = format!("[ti:{title}]\n[length:{}]\n", crate::data::clock(*duration_ms));
        if !artists.is_empty() {
            let _ = writeln!(text, "[ar:{}]", artists.join(", "));
        }
        if let Some(album) = album {
            let _ = writeln!(text, "[al:{album}]");
        }
        let has_times = self.lines.iter().any(|line| line.start.is_some());
        // A line without a time begins where the one before it ended.
        let mut at = 0.0;
        for line in &self.lines {
            text.push('\n');
            if !has_times {
                text.push_str(&line.text.joined());
                continue;
            }
            let first = match &line.text {
                Text::Words(words) => words.first().and_then(|word| word.start),
                Text::Plain(_) => None,
            };
            let start = first.or(line.start).unwrap_or(at);
            let _ = write!(text, "[{}] ", stamp(start));
            match &line.text {
                Text::Plain(words) if words.trim().is_empty() => text.push_str(INSTRUMENTAL),
                Text::Plain(words) => text.push_str(words),
                Text::Words(words) => {
                    let mut now = start;
                    for (number, word) in words.iter().enumerate() {
                        now = word.start.unwrap_or(now);
                        if number > 0 {
                            let _ = write!(text, " <{}> ", stamp(now));
                        }
                        text.push_str(&word.text);
                    }
                }
            }
            at = line.end.unwrap_or(start);
        }
        text
    }
}

/// `mm:ss.cc`. 3.0.5 wrote 5.1 seconds as `00:05.01`.
fn stamp(seconds: f64) -> String {
    let hundredths = (seconds.max(0.0) * 100.0).round() as u64;
    format!("{:02}:{:02}.{:02}", hundredths / 6000, hundredths / 100 % 60, hundredths % 100)
}

#[cfg(test)]
mod tests {
    use super::{Active, Draft, Head, Line, Text};
    use nemora_app::lyrics::parse_lyrics;

    fn draft(text: &str) -> Draft {
        Draft::of(Some(&parse_lyrics(text)))
    }

    fn times(draft: &Draft) -> Vec<(Option<f64>, Option<f64>)> {
        draft.lines().iter().map(|line| (line.start, line.end)).collect()
    }

    fn head() -> Head {
        Head {
            title: "A song".into(),
            artists: vec!["Ash".into(), "Birch".into()],
            album: Some("Dawn".into()),
            duration_ms: 65_000,
        }
    }

    const HEAD: &str = "[ti:A song]\n[length:01:05]\n[ar:Ash, Birch]\n[al:Dawn]\n\n";

    #[test]
    fn every_step_ends_a_line_and_begins_the_next() {
        let mut draft = draft("one\ntwo");
        assert_eq!(times(&draft), [(None, None), (None, None)]);
        draft.step(1.5);
        draft.step(4.0);
        assert_eq!(times(&draft), [(Some(1.5), Some(4.0)), (Some(4.0), None)]);
        draft.step_back();
        assert_eq!(draft.active(), Some(Active { line: 0, word: None }));
        draft.step(5.1);
        draft.step(9.25);
        assert_eq!(draft.active(), None);
        assert_eq!(draft.to_lrc(&head()), format!("{HEAD}[00:01.50] one\n[00:05.10] two"));
    }

    #[test]
    fn the_words_of_a_line_are_timed_one_by_one() {
        let mut draft = draft("[00:01.00]one <00:02.00>two\n[00:04.00]three <00:05.00>four");
        draft.step(10.0);
        draft.step(10.5);
        draft.step(11.0);
        assert_eq!(draft.active(), Some(Active { line: 0, word: Some(1) }));
        draft.step_back();
        draft.step(12.0);
        draft.step(13.0);
        assert_eq!(draft.active(), Some(Active { line: 1, word: None }));
        let text = draft.to_lrc(&head());
        assert_eq!(text, format!("{HEAD}[00:10.50] one <00:12.00> two\n[00:04.00] three <00:05.00> four"));
        // And from the second line back to the first.
        draft.step_back();
        assert_eq!(draft.active(), Some(Active { line: 0, word: None }));
    }

    #[test]
    fn a_line_written_anew_moves_its_neighbours() {
        let lines = "[00:01.00]one\n[00:02.00]two\n[00:03.00]three";
        let anew = |draft: &Draft| Line { start: Some(1.5), end: Some(2.75), ..draft.lines()[1].clone() };
        let mut moved = draft(lines);
        moved.write(anew(&moved), true);
        assert_eq!(times(&moved), [(Some(1.0), Some(1.5)), (Some(1.5), Some(2.75)), (Some(2.75), None)]);
        let mut alone = draft(lines);
        alone.write(anew(&alone), false);
        assert_eq!(times(&alone), [(Some(1.0), Some(2.0)), (Some(1.5), Some(2.75)), (Some(3.0), None)]);
    }

    #[test]
    fn lines_come_and_go_around_the_active_one() {
        let mut draft = draft("one\ntwo");
        let [one, two] = [0, 1].map(|at| draft.lines()[at].id);
        draft.choose(two);
        draft.add(one, false);
        draft.add_instrumental(one);
        let shown: Vec<_> = draft.lines().iter().map(|line| line.text.joined().to_string()).collect();
        assert_eq!(shown, ["•••", "one", "♪", "two"]);
        assert_eq!(draft.active(), Some(Active { line: 3, word: None }));
        draft.remove(one);
        assert_eq!(draft.active(), Some(Active { line: 2, word: None }));
        draft.remove(two);
        assert_eq!(draft.active(), None);
    }

    #[test]
    fn lyrics_without_times_stay_so_until_a_line_is_timed() {
        let mut draft = draft("one\ntwo\nthree");
        assert_eq!(draft.to_lrc(&head()), format!("{HEAD}one\ntwo\nthree"));
        draft.step(2.0);
        draft.step(3.0);
        assert_eq!(draft.to_lrc(&head()), format!("{HEAD}[00:02.00] one\n[00:03.00] two\n[00:03.00] three"));
    }

    #[test]
    fn words_that_stay_keep_their_times() {
        let draft = draft("[00:01.00]one <00:02.00>two <00:03.00>three");
        let starts = |text: &str| match draft.lines()[0].text.written(text) {
            Text::Words(words) => words.iter().map(|word| word.start).collect::<Vec<_>>(),
            other => panic!("{other:?}"),
        };
        assert_eq!(starts("one 2 three"), [Some(1.0), None, Some(3.0)]);
        assert_eq!(starts("one two"), [Some(1.0), Some(2.0)]);
        assert_eq!(starts("one one two three"), [Some(1.0), None, Some(2.0), Some(3.0)]);
        assert_eq!(starts(""), []);
    }

    #[test]
    fn the_offset_of_the_lyrics_is_in_the_times() {
        let moved = draft("[offset:-500]\n[00:00.20]one\n[00:02.00]two <00:03.10>words");
        assert_eq!(times(&moved), [(Some(0.0), Some(1.5)), (Some(1.5), None)]);
        assert_eq!(moved.to_lrc(&head()), format!("{HEAD}[00:00.00] one\n[00:01.50] two <00:02.60> words"));
    }

    #[test]
    fn what_is_written_is_read_back() {
        let mut first = draft("[00:01.00]one <00:02.29>two\n[00:04.10]three");
        first.step(1.0);
        let second = draft(&first.to_lrc(&head()));
        assert_eq!(second.lines().len(), 2);
        assert_eq!(second.lines()[0].text.joined(), "one two");
        assert_eq!(times(&second), [(Some(1.0), Some(4.1)), (Some(4.1), None)]);
    }
}
