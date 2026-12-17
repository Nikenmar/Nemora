//! The map as its page holds it: the songs with their places and links, the islands and the land, and
//! what a part of it adds up to.

use std::collections::HashMap;

use nemora_core::shuffle::{self, Options};
use nemora_core::tastemap::{Island, Point as Song, TasteMap, annotate};

use super::land::Land;
use super::plane::{Dot, Grid, spot};
use crate::shelf::Reader;

/// What the search finds at most, and from how many letters.
const FOUND: usize = 8;
const LEAST_LETTERS: usize = 2;

pub struct Chart {
    pub songs: Vec<Song>,
    pub islands: Vec<Island>,
    /// Plays the map is made from.
    pub plays: usize,
    /// What it was laid out from.
    pub hash: String,
    /// The songs on the plane, in their order.
    pub dots: Vec<Dot>,
    pub grid: Grid,
    pub land: Land,
    pub by_id: HashMap<String, usize>,
}

/// What a part of the map adds up to.
#[derive(Debug, Clone, PartialEq)]
pub struct Sum {
    pub songs: Vec<usize>,
    /// The island it is, when it is a whole one.
    pub island: Option<usize>,
    pub hours: f64,
    /// Those with the most songs in it, and how many.
    pub artists: Vec<(String, usize)>,
    pub tiers: Vec<(String, usize)>,
    pub last_day: Option<i64>,
    /// Its share of the library, and of what Smart Shuffle plays.
    pub of_library: f64,
    pub of_shuffle: f64,
}

/// The names met most often, the first met before others as frequent.
fn most<'a>(names: impl Iterator<Item = &'a String>, count: usize) -> Vec<(String, usize)> {
    let (mut places, mut counted) = (HashMap::new(), Vec::<(String, usize)>::new());
    for name in names {
        let place = *places.entry(name).or_insert_with(|| {
            counted.push((name.clone(), 0));
            counted.len() - 1
        });
        counted[place].1 += 1;
    }
    counted.sort_by_key(|(_, count)| std::cmp::Reverse(*count));
    counted.truncate(count);
    counted
}

impl Chart {
    /// Takes a while: for another thread.
    pub fn new(map: TasteMap) -> Self {
        let dots: Vec<Dot> =
            map.points.iter().map(|song| Dot { at: spot(song.x, song.y), weight: song.weight }).collect();
        Self {
            by_id: map.points.iter().enumerate().map(|(at, song)| (song.song_id.clone(), at)).collect(),
            grid: Grid::new(&dots),
            land: Land::new(&dots),
            dots,
            songs: map.points,
            islands: map.islands,
            plays: map.plays,
            hash: map.hash,
        }
    }

    /// The map kept in a profile that is only read, with what changes about its songs as it is now.
    pub fn saved(reader: &Reader, intensity: f64, options: &Options) -> Result<Self, String> {
        let mut map = nemora_shell::tastemap::saved(reader.profile()).ok_or("no taste map was ever drawn")?;
        reader.db(|db| {
            let weights = shuffle::weights_prepared(db, &shuffle::prepare(db)?, &[], intensity, options)?;
            annotate(db, &mut map, &weights)
        })?;
        Ok(Self::new(map))
    }

    /// Where the songs with these ids are; those not on the map are left out.
    pub fn places<'a>(&self, ids: impl IntoIterator<Item = &'a str>) -> Vec<usize> {
        ids.into_iter().filter_map(|id| self.by_id.get(id).copied()).collect()
    }

    pub fn ids(&self, songs: &[usize]) -> Vec<String> {
        songs.iter().map(|at| self.songs[*at].song_id.clone()).collect()
    }

    pub fn of_island(&self, island: usize) -> Vec<usize> {
        (0..self.songs.len()).filter(|at| self.songs[*at].island == island).collect()
    }

    /// The first songs whose title or artist has these letters in it.
    pub fn find(&self, words: &str) -> Vec<usize> {
        let words = words.trim().to_lowercase();
        if words.chars().count() < LEAST_LETTERS {
            return Vec::new();
        }
        let has = |text: &str| text.to_lowercase().contains(&words);
        let is_found = |song: &Song| has(&song.title) || song.artist.as_deref().is_some_and(has);
        (0..self.songs.len()).filter(|at| is_found(&self.songs[*at])).take(FOUND).collect()
    }

    /// What these songs add up to; nothing for none.
    pub fn sum(&self, songs: Vec<usize>, island: Option<usize>) -> Option<Sum> {
        if songs.is_empty() {
            return None;
        }
        let chosen = || songs.iter().map(|at| &self.songs[*at]);
        let weight: f64 = self.songs.iter().map(|song| song.weight).sum();
        Some(Sum {
            island,
            hours: chosen().map(|song| song.heard_ms).sum::<i64>() as f64 / 3_600_000.0,
            artists: most(chosen().filter_map(|song| song.artist.as_ref()).filter(|name| !name.is_empty()), 3),
            tiers: most(chosen().filter_map(|song| song.tier.as_ref()).filter(|name| !name.is_empty()), 4),
            last_day: chosen().filter_map(|song| song.last_day).max(),
            of_library: songs.len() as f64 / self.songs.len() as f64,
            of_shuffle: chosen().map(|song| song.weight).sum::<f64>() / if weight > 0.0 { weight } else { 1.0 },
            songs,
        })
    }

    /// The same songs on the map drawn anew.
    pub fn moved(&self, songs: impl IntoIterator<Item = usize>, to: &Self) -> Vec<usize> {
        to.places(songs.into_iter().map(|at| self.songs[at].song_id.as_str()))
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;

    /// A song of the map with what the tests ask of it.
    fn song(id: &str, artist: Option<&str>, island: usize, weight: f64) -> Song {
        Song {
            song_id: id.to_owned(),
            x: 0.5,
            y: 0.5,
            weight,
            title: format!("Song {id}"),
            artist: artist.map(str::to_owned),
            tone: None,
            neighbours: Vec::new(),
            link_kinds: Vec::new(),
            island,
            plays: 1,
            heard_ms: 1_800_000,
            last_day: Some(100 + island as i64),
            tier: (island == 0).then(|| "S".to_owned()),
            tier_value: None,
            energy: None,
        }
    }

    fn chart(points: Vec<Song>) -> Chart {
        Chart::new(TasteMap { points, islands: Vec::new(), plays: 3, hash: String::new(), span: 1.0 })
    }

    fn four() -> Chart {
        chart(vec![
            song("a", Some("Юность"), 0, 0.1),
            song("b", Some("Bloom"), 0, 0.1),
            song("c", Some("Bloom"), 1, 0.8),
            song("d", None, 1, 0.0),
        ])
    }

    #[test]
    fn a_part_of_the_map_is_summed_up() {
        let chart = four();
        let sum = chart.sum(chart.of_island(0), Some(0)).unwrap();
        assert_eq!((sum.songs.as_slice(), sum.hours, sum.last_day), (&[0, 1][..], 1.0, Some(100)));
        assert_eq!((sum.of_library, (sum.of_shuffle * 100.0).round()), (0.5, 20.0));
        assert_eq!(sum.tiers, [("S".to_owned(), 2)]);
        let all = chart.sum((0..4).collect(), None).unwrap();
        assert_eq!(all.artists, [("Bloom".to_owned(), 2), ("Юность".to_owned(), 1)]);
        assert_eq!(chart.sum(Vec::new(), None), None);
    }

    #[test]
    fn a_song_is_found_by_its_title_or_artist() {
        let chart = four();
        assert_eq!(chart.find(" bloOm "), [1, 2]);
        assert_eq!(chart.find("юн"), [0]);
        assert_eq!(chart.find("song d"), [3]);
        assert_eq!(chart.find("s"), [0; 0], "one letter finds too much");
    }

    #[test]
    fn songs_keep_their_place_in_what_is_picked_when_the_map_is_drawn_anew() {
        let (before, after) = (four(), chart(vec![song("c", None, 0, 0.5), song("a", None, 0, 0.5)]));
        assert_eq!(before.moved([0, 1, 2], &after), [1, 0]);
    }
}
