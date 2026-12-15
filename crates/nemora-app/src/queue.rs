//! The play queue and what is done to it (`app/useQueueOperations.ts`, `other/updateQueueOnSongPlay.tsx`,
//! `other/shuffleQueueRandomly.ts` and `reorderRemaining` of `other/smartShuffle.ts`, 3.0.5).
//!
//! Every operation works on the queue alone and says what the shuffle mode is after it; saving the
//! queue, the mode and playing are the caller's.

use std::collections::{HashMap, HashSet, VecDeque};

use nemora_core::mega_order::{MegaData, mega_order};

use crate::json::{Json, Object};
use crate::view_state::Repeat;

/// Which shuffle is on. Smart Shuffle and the plain one exclude each other.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum ShuffleMode {
    #[default]
    Off,
    Random,
    Smart,
}

/// How a shuffled order is made: plainly, or by Smart Shuffle's weights. `random` gives numbers
/// in 0..1.
pub struct Shuffler<'a> {
    pub mode: ShuffleMode,
    pub smart: &'a MegaData,
    pub random: &'a mut dyn FnMut() -> f64,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PlayQueue {
    pub songs: Vec<String>,
    /// The song playing, by its place.
    pub current: Option<usize>,
    /// While shuffled: where each song of the order before went. Empty when there is nothing to
    /// restore.
    pub before_shuffle: Vec<usize>,
    /// What the queue was made from (`songs`, `playlist`, `album`…) and which one.
    pub kind: Option<String>,
    pub id: Option<String>,
}

/// Which place is current after [`PlayQueue::update`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Place {
    #[default]
    Same,
    Nowhere,
    At(usize),
}

/// A change of the queue in place.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Update {
    pub current: Place,
    /// The new songs; `None` keeps them.
    pub songs: Option<Vec<String>>,
    pub shuffle: bool,
    /// Puts back the order from before the shuffle first.
    pub restore: bool,
}

fn place_of(songs: &[String], song: &str) -> Option<usize> {
    songs.iter().position(|s| s == song)
}

/// Mixes the songs; the one at `current` comes first. Answers also where each song went.
fn mixed_randomly(
    songs: &[String],
    current: Option<usize>,
    random: &mut dyn FnMut() -> f64,
) -> (Vec<String>, Vec<usize>) {
    let mut mixed = songs.to_vec();
    let first = current.filter(|at| *at < mixed.len()).map(|at| mixed.remove(at)).filter(|song| !song.is_empty());
    for i in (1..mixed.len()).rev() {
        let other = (random() * (i + 1) as f64) as usize;
        mixed.swap(i, other.min(i));
    }
    if let Some(first) = first {
        mixed.insert(0, first);
    }
    let mut places: HashMap<&str, usize> = HashMap::new();
    for (at, song) in mixed.iter().enumerate() {
        places.entry(song).or_insert(at);
    }
    let positions = songs.iter().filter_map(|song| places.get(song.as_str()).copied()).collect();
    (mixed, positions)
}

fn mixed_smartly(
    songs: &[String],
    current: Option<usize>,
    data: &MegaData,
    random: &mut dyn FnMut() -> f64,
) -> (Vec<String>, Vec<usize>) {
    let stays = usize::from(current.is_some_and(|at| at < songs.len()));
    let draws: Vec<f64> = (stays..songs.len()).map(|_| random()).collect();
    let order = mega_order(songs, data, current.map(|at| at as i64), &draws);
    let positions = order.positions.into_iter().filter_map(|at| usize::try_from(at).ok()).collect();
    (order.shuffled_queue, positions)
}

/// The song that follows when the current one ends by itself, for the engine to continue with.
/// `None` at the end of the queue, and where the same song follows itself: it is not loaded again
/// then. `song_at` is the queue.
pub fn song_after<'a>(
    song_at: impl Fn(usize) -> Option<&'a str>,
    current: Option<usize>,
    playing: &'a str,
    repeat: Repeat,
) -> Option<&'a str> {
    if repeat == Repeat::One {
        return Some(playing).filter(|song| !song.is_empty());
    }
    let next = match song_at(current? + 1) {
        Some(next) => next,
        None if repeat == Repeat::All => song_at(0)?,
        None => return None,
    };
    Some(next).filter(|next| *next != playing)
}

impl Shuffler<'_> {
    fn mix(&mut self, songs: &[String], current: Option<usize>) -> (Vec<String>, Vec<usize>) {
        match self.mode {
            ShuffleMode::Smart => mixed_smartly(songs, current, self.smart, self.random),
            _ => mixed_randomly(songs, current, self.random),
        }
    }

    /// The mode after a shuffle: Smart Shuffle stays, anything else becomes the plain one.
    fn mode_after(&self) -> ShuffleMode {
        if self.mode == ShuffleMode::Smart { ShuffleMode::Smart } else { ShuffleMode::Random }
    }
}

impl PlayQueue {
    /// A queue of these songs, from the first; shuffled when asked. Answers the shuffle mode after.
    pub fn create(
        songs: Vec<String>,
        kind: &str,
        id: Option<String>,
        shuffle: bool,
        shuffler: &mut Shuffler<'_>,
    ) -> (Self, ShuffleMode) {
        let mut queue = Self { songs, current: Some(0), before_shuffle: Vec::new(), kind: Some(kind.to_owned()), id };
        if !shuffle {
            return (queue, ShuffleMode::Off);
        }
        (queue.songs, queue.before_shuffle) = shuffler.mix(&queue.songs, None);
        (queue, shuffler.mode_after())
    }

    /// Changes the queue in place. Answers the shuffle mode after: a change that does not shuffle
    /// turns either one off.
    pub fn update(&mut self, update: Update, shuffler: &mut Shuffler<'_>) -> ShuffleMode {
        let was_at = self.current;
        match update.current {
            Place::Same => {}
            Place::Nowhere => self.current = None,
            Place::At(at) => self.current = Some(at),
        }
        if let Some(songs) = update.songs {
            self.songs = songs;
        }
        if update.restore {
            self.restore(was_at);
        }
        if !update.shuffle || self.songs.len() < 2 {
            return ShuffleMode::Off;
        }
        let (mixed, positions) = shuffler.mix(&self.songs, self.current.or(was_at));
        self.songs = mixed;
        if !positions.is_empty() {
            self.before_shuffle = positions;
        }
        self.current = Some(0);
        shuffler.mode_after()
    }

    /// Puts back the order from before the shuffle, if there is one; the song at `playing` (the
    /// first when nothing is) stays the current one. The songs stay those the queue has now: what
    /// was added since the shuffle comes last.
    fn restore(&mut self, playing: Option<usize>) {
        if self.before_shuffle.is_empty() {
            return;
        }
        let playing = self.songs.get(playing.unwrap_or(0)).cloned();
        let positions = std::mem::take(&mut self.before_shuffle);
        let mut left: HashMap<&str, usize> = HashMap::new();
        for song in &self.songs {
            *left.entry(song).or_default() += 1;
        }
        let mut take =
            |song: &&String| left.get_mut(song.as_str()).filter(|count| **count > 0).map(|count| *count -= 1).is_some();
        let mut restored: Vec<&String> =
            positions.iter().filter_map(|at| self.songs.get(*at)).filter(&mut take).collect();
        restored.extend(self.songs.iter().filter(&mut take));
        self.songs = restored.into_iter().cloned().collect();
        if let Some(playing) = playing {
            self.current = place_of(&self.songs, &playing);
        }
    }

    /// Smart Shuffle goes off: the order from before it comes back.
    pub fn smart_shuffle_off(&mut self) {
        self.restore(self.current);
    }

    /// Smart Shuffle goes on: the same songs, the current one first, the rest by their weights.
    pub fn smart_shuffle_on(&mut self, data: &MegaData, random: &mut dyn FnMut() -> f64) {
        (self.songs, self.before_shuffle) = mixed_smartly(&self.songs, self.current, data, random);
        self.current = Some(0);
    }

    /// Orders the part that has not played yet by the weights again; `not_now` goes to its end.
    /// Turning Smart Shuffle off still restores the first order. `false`: all of it has played.
    pub fn reorder_rest(
        &mut self,
        data: &MegaData,
        not_now: &HashSet<String>,
        random: &mut dyn FnMut() -> f64,
    ) -> bool {
        let from = self.current.map_or(0, |at| at + 1);
        if from >= self.songs.len() {
            return false;
        }
        let (mixed, _) = mixed_smartly(&self.songs[from..], None, data, random);
        let (last, first): (Vec<String>, Vec<String>) = mixed.into_iter().partition(|song| not_now.contains(song));
        let ordered: Vec<String> = first.into_iter().chain(last).collect();
        if !self.before_shuffle.is_empty() {
            // Where each old place goes; a song that is there twice is matched in order.
            let mut taken: HashMap<&str, VecDeque<usize>> = HashMap::new();
            for (at, song) in ordered.iter().enumerate() {
                taken.entry(song).or_default().push_back(from + at);
            }
            let mut moved: Vec<usize> = (0..self.songs.len()).collect();
            for (at, song) in self.songs.iter().enumerate().skip(from) {
                moved[at] = taken.get_mut(song.as_str()).and_then(VecDeque::pop_front).unwrap_or(at);
            }
            for place in &mut self.before_shuffle {
                *place = moved.get(*place).copied().unwrap_or(*place);
            }
        }
        self.songs.splice(from.., ordered);
        true
    }

    /// The queue with these songs right after the one that plays, and the place of that one then
    /// (`Song.tsx`, Play next). A song that was elsewhere in the queue is moved; the playing one
    /// stays where it is.
    pub fn with_next(&self, songs: &[String], playing: &str) -> (Vec<String>, Option<usize>) {
        let is_playing = |at: &usize| self.songs.get(*at).is_some_and(|song| song == playing);
        let current = self.current.filter(is_playing).or_else(|| place_of(&self.songs, playing));
        let mut seen = HashSet::new();
        let asked: Vec<&String> = songs.iter().filter(|song| *song != playing && seen.insert(song.as_str())).collect();
        let (mut queue, mut place) = (Vec::with_capacity(self.songs.len() + asked.len()), None);
        for (at, song) in self.songs.iter().enumerate() {
            if Some(at) == current {
                place = Some(queue.len());
            } else if seen.contains(song.as_str()) {
                continue;
            }
            queue.push(song.clone());
        }
        let after = place.map_or(0, |at| at + 1);
        queue.splice(after..after, asked.into_iter().cloned());
        (queue, place)
    }

    /// Takes the song at `from` to the place `to`. The song that plays stays the current one, and a
    /// shuffled queue can still be put back in the order from before. `false`: nothing has moved.
    pub fn move_song(&mut self, from: usize, to: usize) -> bool {
        let count = self.songs.len();
        if from == to || from >= count || to >= count {
            return false;
        }
        let song = self.songs.remove(from);
        self.songs.insert(to, song);
        let moved = |at: usize| match at {
            at if at == from => to,
            at if from < at && at <= to => at - 1,
            at if to <= at && at < from => at + 1,
            at => at,
        };
        self.current = self.current.map(moved);
        for place in &mut self.before_shuffle {
            *place = moved(*place);
        }
        true
    }

    /// Takes the songs at these places out. When the current one is among them, the place before it
    /// becomes current, so what followed it still comes next.
    pub fn take_out(&mut self, places: &HashSet<usize>) {
        let mut left = 0;
        let moved: Vec<Option<usize>> = (0..self.songs.len())
            .map(|at| {
                let stays = !places.contains(&at);
                left += usize::from(stays);
                stays.then(|| left - 1)
            })
            .collect();
        let place = |at: usize| moved.get(at).copied().flatten();
        self.current = self.current.and_then(|at| place(at).or_else(|| (0..at).rev().find_map(place)));
        self.before_shuffle = self.before_shuffle.iter().filter_map(|at| place(*at)).collect();
        let mut at = 0..;
        self.songs.retain(|_| at.next().is_some_and(|at| !places.contains(&at)));
    }

    /// A song has started: the queue's current place follows it. `target` is the place it was
    /// played from, which tells a song that is there twice apart. With `as_current` the song is
    /// moved to follow the one that played, so the queue goes on from there.
    pub fn song_started(&mut self, song: &str, as_current: bool, target: Option<usize>) {
        if self.songs.is_empty() {
            self.songs.push(song.to_owned());
            return;
        }
        let Some(first) = place_of(&self.songs, song) else {
            self.songs.push(song.to_owned());
            self.current = Some(self.current.map_or(0, |at| at + 1));
            return;
        };
        let is_at = |at: Option<usize>| at.is_some_and(|at| self.songs.get(at).is_some_and(|s| s == song));
        if as_current {
            let Some(current) = self.current else {
                self.current = Some(first);
                return;
            };
            let next = current + 1;
            if !is_at(Some(next)) {
                self.songs.retain(|s| s != song);
                self.songs.insert(next.min(self.songs.len()), song.to_owned());
            }
            self.current = Some(next);
        } else if is_at(target) {
            self.current = target;
        } else if !is_at(self.current) {
            self.current = Some(first);
        }
    }

    /// [`song_after`] in this queue.
    pub fn song_after<'a>(&'a self, playing: &'a str, repeat: Repeat) -> Option<&'a str> {
        song_after(|at| self.songs.get(at).map(String::as_str), self.current, playing, repeat)
    }

    /// The queue as the view saves it (`localStorage.queue`).
    pub fn from_json(saved: &Json) -> Self {
        let text = |key| saved.get(key).and_then(Json::as_str).map(str::to_owned);
        let index = |value: &Json| value.as_f64().filter(|n| *n >= 0.0).map(|n| n as usize);
        let list = |key| saved.get(key).and_then(Json::as_array).unwrap_or(&[]);
        Self {
            songs: list("queue").iter().filter_map(Json::as_str).map(str::to_owned).collect(),
            current: saved.get("currentSongIndex").and_then(index),
            before_shuffle: list("queueBeforeShuffle").iter().filter_map(index).collect(),
            kind: text("queueType"),
            id: text("queueId"),
        }
    }

    pub fn to_json(&self) -> Json {
        let mut saved = Object::new();
        saved.insert("currentSongIndex", self.current.map_or(Json::Null, |at| Json::Number(at as f64)));
        saved.insert("queue", Json::Array(self.songs.iter().cloned().map(Json::String).collect()));
        if let Some(id) = &self.id {
            saved.insert("queueId", Json::String(id.clone()));
        }
        if let Some(kind) = &self.kind {
            saved.insert("queueType", Json::String(kind.clone()));
        }
        if !self.before_shuffle.is_empty() {
            let places = self.before_shuffle.iter().map(|at| Json::Number(*at as f64)).collect();
            saved.insert("queueBeforeShuffle", Json::Array(places));
        }
        Json::Object(saved)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn queue(songs: &str, current: Option<usize>) -> PlayQueue {
        PlayQueue { songs: list(songs), current, ..PlayQueue::default() }
    }

    fn list(songs: &str) -> Vec<String> {
        songs.chars().map(String::from).collect()
    }

    #[test]
    fn songs_to_play_next_follow_the_playing_one() {
        let next = |songs, current, asked, playing| {
            let (songs, place) = queue(songs, current).with_next(&list(asked), playing);
            (songs.concat(), place)
        };
        assert_eq!(next("abcd", Some(1), "x", "b"), ("abxcd".to_owned(), Some(1)));
        // Those of the queue are moved, from before the playing song too.
        assert_eq!(next("abcd", Some(2), "da", "c"), ("bcda".to_owned(), Some(1)));
        // A song that is there twice: the one that plays stays.
        assert_eq!(next("abab", Some(2), "ab", "a"), ("aab".to_owned(), Some(1)));
        assert_eq!(next("", None, "xx", ""), ("x".to_owned(), None));
        assert_eq!(next("abc", None, "c", ""), ("cab".to_owned(), None));
    }

    /// The queue's songs, its current one, and its songs after the shuffle is undone.
    fn told(queue: &PlayQueue) -> (String, Option<&str>, String) {
        let mut before = queue.clone();
        before.restore(before.current);
        (queue.songs.concat(), queue.current.map(|at| queue.songs[at].as_str()), before.songs.concat())
    }

    #[test]
    fn a_song_moves_and_the_rest_stay_as_they_were() {
        // "abcde" shuffled into "cadbe".
        let shuffled = || PlayQueue { before_shuffle: vec![1, 3, 0, 2, 4], ..queue("cadbe", Some(1)) };
        let mut queue = shuffled();
        assert_eq!(told(&queue), ("cadbe".to_owned(), Some("a"), "abcde".to_owned()));
        assert!(queue.move_song(0, 3));
        assert_eq!(told(&queue), ("adbce".to_owned(), Some("a"), "abcde".to_owned()));
        assert!(queue.move_song(4, 0));
        assert_eq!(told(&queue), ("eadbc".to_owned(), Some("a"), "abcde".to_owned()));
        assert!(queue.move_song(1, 4));
        assert_eq!(told(&queue), ("edbca".to_owned(), Some("a"), "abcde".to_owned()));
        assert!(!queue.move_song(2, 2) && !queue.move_song(5, 0) && !queue.move_song(0, 5));
    }

    #[test]
    fn songs_taken_out_leave_the_rest_in_place() {
        let shuffled = || PlayQueue { before_shuffle: vec![1, 3, 0, 2, 4], ..queue("cadbe", Some(1)) };
        let mut queue = shuffled();
        queue.take_out(&HashSet::from([0, 3]));
        assert_eq!(told(&queue), ("ade".to_owned(), Some("a"), "ade".to_owned()));
        // The song that plays is taken out: "c" is before it, and "d" still follows.
        let mut queue = shuffled();
        queue.take_out(&HashSet::from([1]));
        assert_eq!(told(&queue), ("cdbe".to_owned(), Some("c"), "bcde".to_owned()));
        assert_eq!(queue.song_after("a", Repeat::Off), Some("d"));
        let mut queue = shuffled();
        queue.take_out(&HashSet::from([0, 1]));
        assert_eq!((queue.current, queue.songs.concat()), (None, "dbe".to_owned()));
    }
}
