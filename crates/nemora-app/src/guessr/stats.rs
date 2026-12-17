use serde::{Deserialize, Serialize};

use super::{MAX_ATTEMPTS, RECENT_ROUNDS_CAP, Song};
use crate::json::{Json, Object};

/// A finished round. The view supplies a zero-based attempt and milliseconds since the epoch.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RoundResult {
    pub won: bool,
    pub attempt_index: f64,
    pub at: f64,
    pub skips: Option<f64>,
    pub answer: Option<Song>,
}

impl RoundResult {
    fn winning_index(&self) -> Option<usize> {
        let i = self.attempt_index;
        (self.won && i.fract() == 0.0 && (0.0..MAX_ATTEMPTS as f64).contains(&i)).then_some(i as usize)
    }

    fn record(&self, song: &Song) -> Json {
        let attempts = if self.attempt_index.fract() == 0.0 {
            (self.attempt_index + 1.0).clamp(1.0, MAX_ATTEMPTS as f64)
        } else {
            1.0
        };
        let mut round = Object::new();
        round.insert("at", Json::Number(self.at));
        round.insert("won", Json::Bool(self.won));
        round.insert("attempts", Json::Number(attempts));
        round.insert("songId", Json::String(song.song_id.clone()));
        round.insert("title", Json::String(song.title.clone()));
        round.insert("artists", Json::Array(song.artists.iter().cloned().map(Json::String).collect()));
        Json::Object(round)
    }
}

/// A frequently missed answer, with the most recent spelling of its name.
#[derive(Debug, Serialize)]
pub struct Missed {
    #[serde(flatten)]
    pub song: Song,
    pub misses: usize,
}

/// A round of the history.
#[derive(Debug, Clone, PartialEq)]
pub struct Round {
    pub at_ms: i64,
    pub won: bool,
    /// The attempts it took.
    pub attempts: usize,
    pub song: Song,
}

/// A validated stats object. Older saves keep extra keys and their original order until a round is applied.
#[derive(Debug, Clone, PartialEq)]
pub struct Stats(Json);

const COUNTERS: [&str; 5] = ["gamesPlayed", "wins", "losses", "currentStreak", "maxStreak"];

/// The song of a round of the history.
fn song_of(round: &Json) -> Song {
    let words = |json: &Json| json.as_str().unwrap().to_owned();
    Song {
        song_id: words(round.get("songId").unwrap()),
        title: words(round.get("title").unwrap()),
        artists: round.get("artists").unwrap().as_array().unwrap().iter().map(words).collect(),
    }
}

fn time(n: &Json) -> bool {
    n.as_f64().is_some_and(|n| n.is_finite() && n >= 0.0)
}

fn counter(n: &Json) -> bool {
    n.as_f64().is_some_and(|n| n.fract() == 0.0 && n >= 0.0)
}

fn valid_round(r: &Json) -> bool {
    r.get("at").is_some_and(time)
        && r.get("won").and_then(Json::as_bool).is_some()
        && r.get("attempts").is_some_and(counter)
        && ["songId", "title"].iter().all(|k| r.get(k).and_then(Json::as_str).is_some())
        && r.get("artists").and_then(Json::as_array).is_some_and(|a| a.iter().all(|v| v.as_str().is_some()))
}

impl Default for Stats {
    fn default() -> Self {
        let mut out = Object::new();
        for key in COUNTERS {
            out.insert(key, Json::Number(0.0));
        }
        out.insert("distribution", Json::Array(vec![Json::Number(0.0); MAX_ATTEMPTS]));
        for key in ["lastPlayedAt", "skips", "firstPlayedAt"] {
            out.insert(key, Json::Number(0.0));
        }
        out.insert("recentRounds", Json::Array(Vec::new()));
        Self(Json::Object(out))
    }
}

impl Stats {
    pub(super) fn load(value: &Json) -> Option<Self> {
        let mut out = value.as_object()?.clone();
        let distribution = out.get("distribution")?.as_array()?;
        if distribution.len() != MAX_ATTEMPTS
            || !distribution.iter().all(counter)
            || !COUNTERS.iter().all(|key| out.get(key).is_some_and(counter))
            || !time(out.get("lastPlayedAt")?)
        {
            return None;
        }
        if !out.get("skips").is_some_and(counter) {
            out.insert("skips", Json::Number(0.0));
        }
        if !out.get("firstPlayedAt").is_some_and(time) {
            out.insert("firstPlayedAt", Json::Number(0.0));
        }
        let rounds = out
            .get("recentRounds")
            .and_then(Json::as_array)
            .unwrap_or_default()
            .iter()
            .filter(|r| valid_round(r))
            .take(RECENT_ROUNDS_CAP)
            .cloned()
            .collect();
        out.insert("recentRounds", Json::Array(rounds));
        Some(Self(Json::Object(out)))
    }

    /// Validated counters and history in web key order.
    pub fn json(&self) -> &Json {
        &self.0
    }

    fn number(&self, key: &str) -> f64 {
        self.0.get(key).unwrap().as_f64().unwrap()
    }
    fn array(&self, key: &str) -> &[Json] {
        self.0.get(key).unwrap().as_array().unwrap()
    }

    /// Counts a completed round and keeps its answer, when known, at the front of the history.
    pub fn apply(&mut self, result: &RoundResult) {
        let streak = if result.won { self.number("currentStreak") + 1.0 } else { 0.0 };
        let mut distribution = self.array("distribution").to_vec();
        if let Some(index) = result.winning_index() {
            distribution[index] = Json::Number(distribution[index].as_f64().unwrap() + 1.0);
        }
        let skips = result.skips.filter(|s| s.fract() == 0.0 && *s >= 0.0).unwrap_or(0.0).min(MAX_ATTEMPTS as f64);
        let first = self.number("firstPlayedAt");
        let rounds = result
            .answer
            .as_ref()
            .map(|a| result.record(a))
            .into_iter()
            .chain(self.array("recentRounds").iter().cloned())
            .take(RECENT_ROUNDS_CAP)
            .collect();
        let mut out = Object::new();
        out.insert("gamesPlayed", Json::Number(self.number("gamesPlayed") + 1.0));
        out.insert("wins", Json::Number(self.number("wins") + f64::from(result.won)));
        out.insert("losses", Json::Number(self.number("losses") + f64::from(!result.won)));
        out.insert("currentStreak", Json::Number(streak));
        out.insert("maxStreak", Json::Number(self.number("maxStreak").max(streak)));
        out.insert("distribution", Json::Array(distribution));
        out.insert("lastPlayedAt", Json::Number(result.at));
        out.insert("skips", Json::Number(self.number("skips") + skips));
        out.insert("firstPlayedAt", Json::Number(if first > 0.0 { first } else { result.at }));
        out.insert("recentRounds", Json::Array(rounds));
        self.0 = Json::Object(out);
    }

    pub fn games_played(&self) -> u64 {
        self.number("gamesPlayed") as u64
    }

    /// Rounds won one after another, up to the last one.
    pub fn current_streak(&self) -> u64 {
        self.number("currentStreak") as u64
    }

    pub fn max_streak(&self) -> u64 {
        self.number("maxStreak") as u64
    }

    /// Rounds won at each attempt.
    pub fn distribution(&self) -> [u64; MAX_ATTEMPTS] {
        let won = self.array("distribution");
        std::array::from_fn(|at| won[at].as_f64().unwrap() as u64)
    }

    /// Attempts given up, in all the rounds.
    pub fn skips(&self) -> u64 {
        self.number("skips") as u64
    }

    /// When the first round was played, where that is known.
    pub fn first_played_at(&self) -> Option<i64> {
        Some(self.number("firstPlayedAt") as i64).filter(|at| *at > 0)
    }

    /// The rounds played last, newest first.
    pub fn recent_rounds(&self, limit: usize) -> Vec<Round> {
        let round = |round: &Json| Round {
            at_ms: round.get("at").unwrap().as_f64().unwrap() as i64,
            won: round.get("won") == Some(&Json::Bool(true)),
            attempts: round.get("attempts").unwrap().as_f64().unwrap() as usize,
            song: song_of(round),
        };
        self.array("recentRounds").iter().take(limit).map(round).collect()
    }

    /// Percentage rounded to the nearest integer as in the stats panel.
    pub fn win_percentage(&self) -> f64 {
        let games = self.number("gamesPlayed");
        if games <= 0.0 {
            return 0.0;
        }
        (self.number("wins") / games * 100.0).round().clamp(0.0, 100.0)
    }

    /// Mean attempts per win, to one decimal.
    pub fn average_win_attempts(&self) -> f64 {
        let wins = self.number("wins");
        if wins <= 0.0 {
            return 0.0;
        }
        let total: f64 =
            self.array("distribution").iter().enumerate().map(|(i, v)| v.as_f64().unwrap() * (i + 1) as f64).sum();
        (total / wins * 10.0).round() / 10.0
    }

    /// Most misses first, breaking ties by recency. Negative limits count from the end like JS slice.
    pub fn most_missed(&self, limit: isize) -> Vec<Missed> {
        let mut misses: Vec<Missed> = Vec::new();
        for round in self.array("recentRounds") {
            if round.get("won") == Some(&Json::Bool(true)) {
                continue;
            }
            let song = song_of(round);
            match misses.iter_mut().find(|missed| missed.song.song_id == song.song_id) {
                Some(found) => found.misses += 1,
                None => misses.push(Missed { song, misses: 1 }),
            }
        }
        misses.sort_by_key(|m| std::cmp::Reverse(m.misses));
        misses.truncate(if limit < 0 { misses.len().saturating_add_signed(limit) } else { limit as usize });
        misses
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_round_is_read_back_from_the_history() {
        let mut stats = Stats::default();
        assert_eq!((stats.first_played_at(), stats.recent_rounds(8)), (None, Vec::new()));
        let song = |id: &str| Song { song_id: id.into(), title: format!("Song {id}"), artists: vec!["Ash".into()] };
        for (at, won, id) in [(1_000.0, true, "a"), (2_000.0, false, "b")] {
            let (attempt_index, answer) = (if won { 1.0 } else { MAX_ATTEMPTS as f64 }, Some(song(id)));
            stats.apply(&RoundResult { won, attempt_index, at, skips: Some(1.0), answer });
        }
        assert_eq!((stats.skips(), stats.first_played_at()), (2, Some(1_000)));
        let lost = Round { at_ms: 2_000, won: false, attempts: MAX_ATTEMPTS, song: song("b") };
        let won = Round { at_ms: 1_000, won: true, attempts: 2, song: song("a") };
        assert_eq!(stats.recent_rounds(1), vec![lost.clone()]);
        assert_eq!(stats.recent_rounds(8), vec![lost, won]);
    }
}
