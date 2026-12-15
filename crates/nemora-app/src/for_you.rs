//! Home's For you (`other/forYou.ts`, 3.0.5): the mix of the day and the smart lists as the
//! application holds them, and their texts. The songs are chosen by `nemora_core::smartlists`; here is
//! when to ask for them again, and which answer counts when several are on their way.
//!
//! The owner gets a [`Question`] to ask the core and gives it back with the answer.

use nemora_core::shuffle::Options;
use nemora_core::smartlists::{Mix, Part, Reason, SmartList};
use nemora_i18n::{Catalog, Options as Texts};

/// What the songs are chosen by.
#[derive(Debug, Clone, PartialEq)]
struct Key {
    /// The user's day (`YYYY-MM-DD`) of a mix; none for the lists.
    today: String,
    intensity: f64,
    options: Options,
}

/// A question to the core, answered by [`ForYou::mix_read`] or [`ForYou::lists_read`].
#[derive(Debug, Clone, PartialEq)]
pub struct Question {
    key: Key,
    fresh: bool,
    number: u64,
    /// How many new mixes had been asked for.
    epoch: u64,
}

impl Question {
    /// The day of the mix.
    pub fn today(&self) -> &str {
        &self.key.today
    }

    /// Another mix of the same day is wanted.
    pub fn fresh(&self) -> bool {
        self.fresh
    }

    pub fn intensity(&self) -> f64 {
        self.key.intensity
    }

    pub fn options(&self) -> Options {
        self.key.options
    }
}

/// What was read last, and what is being read.
#[derive(Debug, Clone)]
struct Kept<T> {
    value: Option<T>,
    key: Option<Key>,
    asked: u64,
    /// The number of the question `value` is the answer to.
    applied: u64,
    /// The last question before the songs changed: no answer up to it is good for long.
    changed_at: u64,
    reading: Option<(Key, u64)>,
}

impl<T> Default for Kept<T> {
    fn default() -> Self {
        Self { value: None, key: None, asked: 0, applied: 0, changed_at: 0, reading: None }
    }
}

impl<T: PartialEq> Kept<T> {
    fn knows(&self, key: &Key) -> bool {
        self.applied > self.changed_at && self.value.is_some() && self.key.as_ref() == Some(key)
    }

    fn is_reading(&self, key: &Key) -> bool {
        self.reading.as_ref().is_some_and(|(read, _)| read == key)
    }

    /// What is here or on its way is of the songs before: it is still shown, and asked for again.
    fn songs_changed(&mut self) {
        self.changed_at = self.asked;
        self.reading = None;
    }

    fn number(&mut self) -> u64 {
        self.asked += 1;
        self.asked
    }

    fn read(&mut self, number: u64) {
        self.reading.take_if(|(_, reading)| *reading == number);
    }

    /// An answer that counts; whether the value has changed.
    fn keep(&mut self, question: Question, value: T) -> bool {
        self.applied = question.number;
        self.key = Some(question.key);
        let is_new = self.value.as_ref() != Some(&value);
        self.value = Some(value);
        is_new
    }
}

#[derive(Debug, Clone, Default)]
pub struct ForYou {
    mix: Kept<Mix>,
    lists: Kept<Vec<SmartList>>,
    /// How many new mixes were asked for, and how many of them are not here yet.
    epoch: u64,
    making: usize,
}

impl ForYou {
    pub fn mix(&self) -> Option<&Mix> {
        self.mix.value.as_ref()
    }

    pub fn lists(&self) -> Option<&[SmartList]> {
        self.lists.value.as_deref()
    }

    /// The library or the listening has changed: the next load asks the core again.
    pub fn songs_changed(&mut self) {
        self.mix.songs_changed();
        self.lists.songs_changed();
    }

    /// The mix of `today` is to be shown. `None`: it is here, or on its way.
    pub fn load_mix(&mut self, today: &str, (intensity, options): (f64, Options)) -> Option<Question> {
        let key = Key { today: today.to_owned(), intensity, options };
        if self.making == 0 && (self.mix.knows(&key) || self.mix.is_reading(&key)) {
            return None;
        }
        let number = self.mix.number();
        self.mix.reading = Some((key.clone(), number));
        Some(Question { key, fresh: false, number, epoch: self.epoch })
    }

    /// The user wants another mix of `today`. One being read does not count any more.
    pub fn new_mix(&mut self, today: &str, (intensity, options): (f64, Options)) -> Question {
        self.epoch += 1;
        self.making += 1;
        let key = Key { today: today.to_owned(), intensity, options };
        Question { key, fresh: true, number: self.mix.number(), epoch: self.epoch }
    }

    /// The core's answer, `None` when it failed; whether another mix is to be shown now.
    pub fn mix_read(&mut self, question: Question, mix: Option<Mix>) -> bool {
        if question.fresh {
            self.making = self.making.saturating_sub(1);
        } else {
            self.mix.read(question.number);
        }
        let Some(mix) = mix else { return false };
        let is_overtaken = question.number < self.mix.applied || (!question.fresh && question.epoch != self.epoch);
        !is_overtaken && self.mix.keep(question, mix)
    }

    /// The smart lists are to be shown. `None`: they are here, or on their way.
    pub fn load_lists(&mut self, (intensity, options): (f64, Options)) -> Option<Question> {
        let key = Key { today: String::new(), intensity, options };
        if self.lists.knows(&key) || self.lists.is_reading(&key) {
            return None;
        }
        let number = self.lists.number();
        self.lists.reading = Some((key.clone(), number));
        Some(Question { key, fresh: false, number, epoch: 0 })
    }

    /// The core's answer, `None` when it failed; whether other lists are to be shown now.
    pub fn lists_read(&mut self, question: Question, lists: Option<Vec<SmartList>>) -> bool {
        self.lists.read(question.number);
        let Some(lists) = lists else { return false };
        question.number >= self.lists.applied && self.lists.keep(question, lists)
    }
}

/// The sentence under a song: why it is in its list.
pub fn reason_text(reason: &Reason, texts: &Catalog) -> String {
    let options = Texts::new()
        .count(reason.count.unwrap_or(0) as f64)
        .with("total", nemora_i18n::Value::Number(reason.total.unwrap_or(0) as f64))
        .text("name", reason.name.as_deref().unwrap_or(""));
    texts.t(&format!("forYou.reason.{}", reason.key), &options)
}

fn part_name(part: Part) -> &'static str {
    match part {
        Part::Favourite => "favourite",
        Part::Forgotten => "forgotten",
        Part::New => "new",
        Part::Island => "island",
    }
}

/// The same for a song of the mix.
pub fn part_text(part: Part, mix: &Mix, texts: &Catalog) -> String {
    let island = mix.island.as_deref().unwrap_or("");
    texts.t(&format!("forYou.part.{}", part_name(part)), &Texts::new().text("island", island))
}

/// What is in the mix, in a few words.
pub fn mix_summary(mix: &Mix, texts: &Catalog) -> String {
    let has = |part| mix.songs.iter().any(|song| song.part == part);
    let say = |key: &str, name: Option<&str>| {
        let options = name.map_or_else(Texts::new, |name| Texts::new().text("name", name));
        texts.t(&format!("forYou.summary.{key}"), &options)
    };
    let named = |name: &Option<String>| name.clone().filter(|name| !name.is_empty());
    let mut bits = Vec::new();
    if has(Part::Forgotten) {
        bits.push(say("forgotten", None));
    }
    if has(Part::New) {
        bits.push(match named(&mix.new_artist) {
            Some(artist) => say("newFrom", Some(&artist)),
            None => say("new", None),
        });
    }
    if let Some(island) = named(&mix.island).filter(|_| has(Part::Island)) {
        bits.push(say("island", Some(&island)));
    }
    if bits.is_empty() { say("favourites", None) } else { bits.join(", ") }
}

/// How long the mix or a list plays.
pub fn length_text(seconds: f64, texts: &Catalog) -> String {
    let minutes = (seconds / 60.0 + 0.5).floor();
    let number = nemora_i18n::Value::Number;
    if minutes >= 60.0 {
        let options =
            Texts::new().with("hours", number((minutes / 60.0).floor())).with("minutes", number(minutes % 60.0));
        texts.t("forYou.lengthHours", &options)
    } else {
        texts.t("forYou.lengthMinutes", &Texts::new().with("minutes", number(minutes)))
    }
}
