//! Duels as their window shows them: the two songs of one, and the tournament.

use std::collections::HashMap;
use std::path::PathBuf;

use gpui_kit::SharedString;
use nemora_core::library::SongRow;
use nemora_core::tournament::{self, Match, State};
use nemora_core::{elo, library};
use nemora_shell::{commands, duels};

use crate::shelf::Reader;
use crate::things::CARD_THUMB;

/// A song of a duel.
#[derive(Debug, Clone, PartialEq)]
pub struct Contender {
    pub id: String,
    pub title: SharedString,
    pub artists: SharedString,
    pub seconds: f64,
    pub path: Option<PathBuf>,
    pub cover: Option<PathBuf>,
    pub rating: f64,
    pub games: i64,
}

/// The two songs of a duel, the left one first.
#[derive(Debug, Clone, PartialEq)]
pub struct Pair {
    pub sides: [Contender; 2],
    /// The song the duel was made for: one that earned it, or one Smart Shuffle is to learn about.
    pub around: Option<String>,
}

/// The next duel: of the song asked for, or of any. None when there is no such duel.
pub fn draw(reader: &Reader, of: Option<&str>, teaches: bool) -> Result<Option<Pair>, String> {
    let Some(drawn) = reader.db(|db| duels::draw_pair(db, of, teaches))? else { return Ok(None) };
    pair(reader, [drawn.left, drawn.right], drawn.around)
}

/// The duel of the two songs with these titles, for the stand.
pub fn of_titles(reader: &Reader, titles: [&str; 2]) -> Result<Option<Pair>, String> {
    let songs =
        reader.db(|db| library::songs(db, &library::SongScope::All, &library::SongSort::TitleAsc, 0, 100_000))?;
    let id = |title: &str| songs.rows.iter().find(|song| song.title == title).map(|song| song.song_id.clone());
    let [Some(left), Some(right)] = titles.map(id) else { return Err(format!("no songs named {titles:?}")) };
    pair(reader, [left, right], None)
}

fn pair(reader: &Reader, songs: [String; 2], around: Option<String>) -> Result<Option<Pair>, String> {
    let mut found = contenders(reader, &songs)?;
    let sides = songs.map(|song| found.remove(&song));
    Ok(match sides {
        [Some(left), Some(right)] => Some(Pair { sides: [left, right], around }),
        _ => None,
    })
}

/// The songs with their ratings, by their ids; one without a file is left out.
fn contenders(reader: &Reader, songs: &[String]) -> Result<HashMap<String, Contender>, String> {
    let rows = reader.db(|db| commands::rows_for(db, songs))?;
    let ratings = reader.db(elo::ratings)?;
    let contender = |row: SongRow| {
        let rated = ratings.get(&row.song_id).cloned().unwrap_or_default();
        Contender {
            title: row.title.into(),
            artists: row.artists.join(", ").into(),
            seconds: row.duration_ms as f64 / 1000.0,
            path: row.path.map(PathBuf::from),
            cover: reader.cover(row.cover_hash.as_deref(), CARD_THUMB),
            rating: if rated.games > 0 { rated.rating } else { elo::START_RATING },
            games: rated.games,
            id: row.song_id,
        }
    };
    Ok(rows.into_iter().map(|row| (row.song_id.clone(), contender(row))).collect())
}

/// The tournament, and what a new one could be made of.
#[derive(Debug, Clone, Default)]
pub struct Bracket {
    pub state: Option<State>,
    /// The duel to play now.
    pub now: Option<Match>,
    /// Those who take part and are still in the library.
    pub songs: HashMap<String, Contender>,
    /// How many songs a tournament can be made of.
    pub eligible: usize,
}

pub fn bracket(reader: &Reader) -> Result<Bracket, String> {
    let eligible = reader.db(|db| Ok(tournament::eligible(db)?.len()))?;
    let Some((state, _)) = reader.db(tournament::read)? else { return Ok(Bracket { eligible, ..Bracket::default() }) };
    let taking_part: Vec<String> = state.participants.iter().map(|one| one.song_id.clone()).collect();
    let songs = contenders(reader, &taking_part)?;
    Ok(Bracket { now: tournament::current_match(&state).cloned(), state: Some(state), songs, eligible })
}
