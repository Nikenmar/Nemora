//! Song Guessr's comparison keys, share grid and version-one localStorage value.
mod persistence;
mod stats;

use std::sync::LazyLock;

use regex::Regex;
use serde::{Deserialize, Serialize};
use unicode_normalization::UnicodeNormalization;

pub use persistence::{Pool, State};
pub use stats::{Missed, Round, RoundResult, Stats};

/// Number of guesses before a loss.
pub const MAX_ATTEMPTS: usize = nemora_core::guessr::MAX_ATTEMPTS as usize;
/// Seconds unlocked by each attempt.
pub const SNIPPETS: [f64; MAX_ATTEMPTS] = [0.1, 0.5, 1.0, 3.0, 6.0, 12.0];
/// Key of the web profile's saved game.
pub const STORAGE_KEY: &str = "nora_song_guessr";
/// Where the web dock sends focus when the game opens.
pub const GUESS_INPUT_ID: &str = "song-guessr-guess-input";
/// Focus target while the guess input is loading.
pub const PANEL_ATTRIBUTE: &str = "data-song-guessr-panel";
/// Size of the rolling history used by the stats panel.
pub const RECENT_ROUNDS_CAP: usize = 50;

/// Answer or candidate metadata, including the view's song id.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Song {
    pub song_id: String,
    pub title: String,
    pub artists: Vec<String>,
}

/// Drops combining marks and bracketed text anywhere in the name, keeping letters and numbers.
pub fn normalize_guess_text(value: &str) -> String {
    static MARKS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\p{M}").unwrap());
    static BRACKETS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\([^)]*\)|\[[^\]]*\]").unwrap());
    static SEPARATOR: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[^\p{L}\p{N}]+").unwrap());
    let decomposed: String = value.nfd().collect();
    let key = MARKS.replace_all(&decomposed, "").to_lowercase();
    SEPARATOR.replace_all(&BRACKETS.replace_all(&key, " "), " ").trim().to_owned()
}

impl Song {
    /// Accepts an identical id or a duplicate with the same nonempty title and a shared artist.
    pub fn is_correct_guess(&self, guess: &Self) -> bool {
        if self.song_id == guess.song_id {
            return true;
        }
        let title = normalize_guess_text(&self.title);
        if title.is_empty() || title != normalize_guess_text(&guess.title) {
            return false;
        }
        let artists: std::collections::HashSet<_> = self.artists.iter().map(|s| normalize_guess_text(s)).collect();
        guess.artists.iter().any(|s| {
            let key = normalize_guess_text(s);
            !key.is_empty() && artists.contains(&key)
        })
    }

    /// The label shown for a candidate and kept in the guess list.
    pub fn label(&self) -> String {
        let artists = self.artists.join(", ");
        if artists.is_empty() { self.title.clone() } else { format!("{} — {artists}", self.title) }
    }
}

/// The part of an attempt that goes into the share grid.
#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum Attempt {
    Skip,
    Wrong,
    Correct,
}

/// Six squares and the score, without revealing the answer.
pub fn build_share_text(attempts: &[Attempt], won: bool, round_label: &str) -> String {
    let count = attempts.len().min(MAX_ATTEMPTS);
    let squares: String = attempts[..count]
        .iter()
        .map(|attempt| match attempt {
            Attempt::Skip => '⬜',
            Attempt::Wrong => '🟥',
            Attempt::Correct => '🟩',
        })
        .collect();
    let padding = "⬛".repeat(MAX_ATTEMPTS - count);
    let score = if won { count.to_string() } else { "X".to_owned() };
    format!("SongGuessr — {round_label}\n{squares}{padding}\n{score}/{MAX_ATTEMPTS}")
}
