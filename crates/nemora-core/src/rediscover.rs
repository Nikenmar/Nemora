//! Rediscover (1.1.9 `rediscover.ts`): songs you clearly love (tier placement, ELO, full listens)
//! that you have not heard for a while. In 1.x it was the best of them, and the same ones for weeks;
//! here every day draws its own from all of them, the more loved the likelier. The day's list is
//! kept, so that it stays the same until tomorrow or until the user asks for another.

use std::collections::{HashMap, HashSet};

use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::db::Db;
use crate::elo::{Rating, positive_score};
use crate::error::Result;
use crate::settings;
use crate::shuffle::{ELO_MIN_DUELS, Tierlist, tier_scores};
use crate::smartlists::{sample, seed_of};

pub const CAP: usize = 50;
/// How long a song has not been heard to be in a day's list.
pub const DAYS: i64 = 30;
/// The list that is kept, and what it was made for ([`Made`]).
const SONGS: &str = "rediscover.songs";
const MADE: &str = "rediscover.made";
/// Sets its draw apart from the one of the day's mix.
const SALT: u64 = 0x7265_6469_7363;

/// The local day a list was made for (YYYY-MM-DD), and which of that day's it is: 0 is its first,
/// each Refresh counts up.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Made {
    day: String,
    round: u32,
}

pub struct Inputs<'a> {
    pub songs: &'a [String],
    pub tierlists: &'a [Tierlist],
    pub ratings: &'a HashMap<String, Rating>,
    pub total_duels: i64,
    pub full_listens: &'a HashMap<String, i64>,
    /// Last time each song was heard (any comparable unit; 1.x used day timestamps).
    pub last_heard: &'a HashMap<String, i64>,
    pub blacklisted: &'a HashSet<String>,
}

/// Up to `CAP` songs, best first, last heard before `cutoff` (or never).
pub fn pick(inputs: &Inputs<'_>, cutoff: i64) -> Vec<String> {
    scored(inputs, cutoff).into_iter().take(CAP).map(|(id, _)| id).collect()
}

/// Every loved song last heard before `cutoff` (or never) with how loved it is, best first.
fn scored(inputs: &Inputs<'_>, cutoff: i64) -> Vec<(String, f64)> {
    let tiers = tier_scores(inputs.tierlists.iter());
    let has_elo = inputs.total_duels >= ELO_MIN_DUELS;
    let max_full = inputs.full_listens.values().copied().fold(1, i64::max) as f64;
    let mut scored: Vec<(String, f64)> = Vec::new();
    for id in inputs.songs {
        if inputs.blacklisted.contains(id) {
            continue;
        }
        let elo = match inputs.ratings.get(id) {
            Some(r) if has_elo && r.games >= 1 => positive_score(r),
            _ => 0.0,
        };
        let score = 0.55 * tiers.get(id).copied().unwrap_or(0.0)
            + 0.35 * elo
            + 0.1 * (inputs.full_listens.get(id).copied().unwrap_or(0) as f64 / max_full);
        if score <= 0.0 || inputs.last_heard.get(id).copied().unwrap_or(0) >= cutoff {
            continue;
        }
        scored.push((id.clone(), score));
    }
    scored.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal).then_with(|| a.0.cmp(&b.0)));
    scored
}

/// The most loved songs of the library not heard for `threshold_days` before `today`, best first.
pub fn stored(db: &Db, threshold_days: i64, today: &str) -> Result<Vec<String>> {
    Ok(forgotten(db, threshold_days, today)?.into_iter().take(CAP).map(|(id, _)| id).collect())
}

/// The list kept last, whatever its day.
pub fn kept(db: &Db) -> Vec<String> {
    let kept = settings::device(db, SONGS).ok().flatten();
    kept.and_then(|songs| serde_json::from_value(songs).ok()).unwrap_or_default()
}

/// The list of `today`: the kept one, or the first of the day while none is.
pub fn of_day(db: &Db, today: &str) -> Result<Vec<String>> {
    if is_of(db, today)? { Ok(kept(db)) } else { drawn(db, DAYS, today, 0) }
}

/// Keeps the first list of `today`, unless one of that day is kept already. Whether it did.
pub fn begin_day(db: &Db, today: &str) -> Result<bool> {
    if is_of(db, today)? {
        return Ok(false);
    }
    let songs = drawn(db, DAYS, today, 0)?;
    if songs.is_empty() && kept(db).is_empty() {
        return Ok(false);
    }
    keep(db, &songs, Made { day: today.to_owned(), round: 0 })?;
    Ok(true)
}

/// Whether the kept list is one of `today`. An empty one is of no day: a library that has only
/// begun to fill gets its list as soon as there is something for it.
pub fn is_of(db: &Db, today: &str) -> Result<bool> {
    Ok(made(db)?.is_some_and(|made| made.day == today) && !kept(db).is_empty())
}

/// Another list for `today`, of songs not heard for `threshold_days`; it is kept.
pub fn another(db: &Db, threshold_days: i64, today: &str) -> Result<Vec<String>> {
    let round = made(db)?.filter(|made| made.day == today).map_or(0, |made| made.round + 1);
    let songs = drawn(db, threshold_days, today, round)?;
    keep(db, &songs, Made { day: today.to_owned(), round })?;
    Ok(songs)
}

fn made(db: &Db) -> Result<Option<Made>> {
    Ok(settings::device(db, MADE)?.and_then(|made| serde_json::from_value(made).ok()))
}

/// The day goes last: a list half kept is made again.
fn keep(db: &Db, songs: &[String], made: Made) -> Result<()> {
    settings::set_device(db, SONGS, &json!(songs))?;
    settings::set_device(db, MADE, &serde_json::to_value(made)?)
}

/// Up to `CAP` of the forgotten songs, drawn by how loved they are and in the order drawn, so the
/// more loved ones tend to come first.
fn drawn(db: &Db, threshold_days: i64, today: &str, round: u32) -> Result<Vec<String>> {
    let pool = forgotten(db, threshold_days, today)?;
    Ok(sample(&pool, CAP, seed_of(today, round) ^ SALT, &HashSet::new()))
}

fn forgotten(db: &Db, threshold_days: i64, today: &str) -> Result<Vec<(String, f64)>> {
    let conn = db.conn();
    let songs: Vec<String> = conn
        .prepare("SELECT DISTINCT song_id FROM track_variants WHERE present = 1 ORDER BY song_id")?
        .query_map([], |r| r.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    let full: HashMap<String, i64> = conn
        .prepare("SELECT song_id, full FROM song_totals")?
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<rusqlite::Result<_>>()?;
    // Last heard, as days since the epoch: the last day with a play of either source.
    let mut last_heard: HashMap<String, i64> = HashMap::new();
    let mut stmt = conn.prepare(
        "SELECT song_id, max(day) FROM (SELECT song_id, day FROM play_daily WHERE plays > 0
           UNION ALL SELECT song_id, day FROM legacy_daily WHERE song_id IS NOT NULL AND l > 0) GROUP BY song_id",
    )?;
    for row in stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))? {
        let (id, day) = row?;
        if let Some(d) = crate::time::parse_day(&day) {
            last_heard.insert(id, d);
        }
    }
    let blacklisted: HashSet<String> = conn
        .prepare("SELECT song_id FROM blacklist_songs WHERE value = 1")?
        .query_map([], |r| r.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    let tierlists = crate::shuffle::stored_tierlists(db)?;
    let ratings = crate::elo::ratings(db)?;
    let cutoff = crate::time::parse_day(today).unwrap_or(0) - threshold_days.max(1);
    // Days count from 1970, so "never heard" (0) is always before the cutoff.
    let inputs = Inputs {
        songs: &songs,
        tierlists: &tierlists,
        ratings: &ratings,
        total_duels: crate::elo::total_duels(db)?,
        full_listens: &full,
        last_heard: &last_heard,
        blacklisted: &blacklisted,
    };
    Ok(scored(&inputs, cutoff))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Two hundred songs heard to the end once in spring, and each of the first twenty fifty times.
    fn library() -> Db {
        let db = Db::open_in_memory().unwrap();
        for at in 0..200 {
            let id = format!("s{at:03}");
            let full = if at < 20 { 50 } else { 1 };
            let conn = db.conn();
            conn.execute("INSERT INTO tracks VALUES (?1, 'flac', 44100, 16, 2, 1000, NULL, 0, 0)", [&id]).unwrap();
            conn.execute(
                "INSERT INTO track_variants (song_id, tag_signature, title, title_sort, artist_sort, last_seen_at)
                 VALUES (?1, '', ?1, ?1, '', 0)",
                [&id],
            )
            .unwrap();
            conn.execute(
                "INSERT INTO song_totals VALUES (?1, ?2, ?2, ?2, 0, 0, '2026-04-01')",
                rusqlite::params![id, full],
            )
            .unwrap();
            hear(&db, &id, "2026-04-01");
        }
        db
    }

    fn hear(db: &Db, song: &str, day: &str) {
        db.conn().execute("INSERT INTO play_daily VALUES (?1, ?2, 1, 1, 1, 0, 0)", [song, day]).unwrap();
    }

    fn in_both(one: &[String], other: &[String]) -> usize {
        one.iter().filter(|song| other.contains(song)).count()
    }

    #[test]
    fn a_day_has_its_own_list_and_keeps_it() {
        let db = library();
        assert!(begin_day(&db, "2026-06-01").unwrap());
        let first = kept(&db);
        assert_eq!(first.len(), CAP);

        // What is heard since stays in it until the day is over.
        hear(&db, &first[0], "2026-06-01");
        assert!(!begin_day(&db, "2026-06-01").unwrap());
        assert_eq!((kept(&db), of_day(&db, "2026-06-01").unwrap()), (first.clone(), first.clone()));

        // The next day is known before it is kept, and is another draw.
        let next = of_day(&db, "2026-06-02").unwrap();
        assert_eq!(kept(&db), first);
        assert!(begin_day(&db, "2026-06-02").unwrap());
        assert_eq!(kept(&db), next);
        assert!(!next.contains(&first[0]));
        assert!(in_both(&first, &next) < 35, "{}", in_both(&first, &next));
    }

    #[test]
    fn the_more_loved_a_song_the_more_days_it_is_there() {
        let db = library();
        let days: Vec<_> = (1..=28).map(|day| of_day(&db, &format!("2026-06-{day:02}")).unwrap()).collect();
        let days_of = |song: &str| days.iter().filter(|list| list.iter().any(|id| id == song)).count();
        let loved = (0..20).map(|at| days_of(&format!("s{at:03}"))).sum::<usize>() as f64 / 20.0;
        let others = (20..200).map(|at| days_of(&format!("s{at:03}"))).sum::<usize>() as f64 / 180.0;
        assert!(loved > 3.0 * others && others > 1.0, "{loved} days of 28, the others {others}");
        // They come first too.
        let ahead = days.iter().flat_map(|list| &list[..9]).filter(|id| id.as_str() < "s020").count();
        assert!(ahead * 10 > 28 * 9 * 7, "{ahead}");
    }

    #[test]
    fn refresh_makes_another_list_for_the_same_day() {
        let db = library();
        begin_day(&db, "2026-06-01").unwrap();
        let first = kept(&db);
        let second = another(&db, DAYS, "2026-06-01").unwrap();
        assert_eq!(kept(&db), second);
        assert_ne!(second, first);
        assert_ne!(another(&db, DAYS, "2026-06-01").unwrap(), second);
        assert!(!begin_day(&db, "2026-06-01").unwrap());
        // Nothing has been silent for so long.
        assert!(another(&db, 90, "2026-06-01").unwrap().is_empty());
    }

    #[test]
    fn a_library_that_has_only_begun_to_fill_gets_its_list_the_same_day() {
        let db = Db::open_in_memory().unwrap();
        assert!(!begin_day(&db, "2026-06-01").unwrap());
        let full = library();
        // The list of 1.x is of no day.
        settings::set_device(&full, SONGS, &json!(["s001"])).unwrap();
        assert!(begin_day(&full, "2026-06-01").unwrap());
        assert_eq!(kept(&full).len(), CAP);
    }
}
