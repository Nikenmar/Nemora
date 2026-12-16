//! A tierlist and the board it is arranged on (`TierlistEditorPage/tierlistBoard.ts` and the parts of
//! its page that decide what stands where, 3.0.5).
//!
//! The rule that cost a tierlist twice: what the sources OFFER makes the pool and nothing else. A
//! song the user has ranked stays in its tier when its source is taken away, and keeps its place
//! unseen while the library does not have it.

use std::collections::{HashMap, HashSet};

use serde::{Deserialize, Deserializer, Serialize};
use serde_json::{Map, Value};
use unicode_normalization::UnicodeNormalization;

/// What the caption of a card says.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum LabelMode {
    #[serde(rename = "artistAndTrack")]
    ArtistAndTrack,
    #[default]
    #[serde(rename = "track", other)]
    Track,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Tier {
    #[serde(rename = "tierId")]
    pub id: String,
    /// What the user wrote on its band.
    #[serde(default, deserialize_with = "or_default")]
    pub name: String,
    /// The songs placed in it, the best first.
    #[serde(default, deserialize_with = "or_default")]
    pub items: Vec<String>,
    /// What this build does not know about.
    #[serde(flatten)]
    rest: Map<String, Value>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Tierlist {
    #[serde(rename = "tierlistId")]
    pub id: String,
    #[serde(default, deserialize_with = "or_default")]
    pub name: String,
    /// The playlists whose songs wait in the pool.
    #[serde(default, deserialize_with = "or_default")]
    pub source_playlist_ids: Vec<String>,
    /// The folders whose songs do; one that is also in a playlist is the folder's.
    #[serde(default, deserialize_with = "or_default")]
    pub source_folder_paths: Vec<String>,
    /// The best first.
    #[serde(default, deserialize_with = "or_default")]
    pub tiers: Vec<Tier>,
    #[serde(default, deserialize_with = "or_default")]
    pub label_mode: LabelMode,
    /// The cards have a play button; they do where nothing is said.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub show_play_button: Option<bool>,
    /// Smart Shuffle leans to the songs ranked high here.
    #[serde(default, deserialize_with = "or_default")]
    pub influences_shuffle: bool,
    /// The songs whose place here means nothing to that shuffle.
    #[serde(default, deserialize_with = "or_default")]
    pub shuffle_excluded: Vec<String>,
    #[serde(flatten)]
    rest: Map<String, Value>,
}

/// `null` is what nothing is.
fn or_default<'de, D: Deserializer<'de>, T: Default + Deserialize<'de>>(from: D) -> Result<T, D::Error> {
    Ok(Option::deserialize(from)?.unwrap_or_default())
}

impl Tierlist {
    pub fn shows_play_button(&self) -> bool {
        self.show_play_button != Some(false)
    }

    /// Every song ranked here, the best first.
    pub fn ranked(&self) -> impl Iterator<Item = &String> {
        self.tiers.iter().flat_map(|tier| &tier.items)
    }

    /// Puts an empty tier without a name below the others.
    pub fn add_tier(&mut self, id: String) {
        self.tiers.push(Tier { id, ..Tier::default() });
    }

    /// Keeps a song out of Smart Shuffle, or lets it back in.
    pub fn turn_exclusion(&mut self, song: &str) {
        match self.shuffle_excluded.iter().position(|id| id == song) {
            Some(at) => drop(self.shuffle_excluded.remove(at)),
            None => self.shuffle_excluded.push(song.to_owned()),
        }
    }
}

/// What tells one recording from another here, whichever file it is: its title and who plays it.
pub fn track_key<'a>(title: &str, artists: impl IntoIterator<Item = &'a str>) -> String {
    let plain = |words: &str| words.nfc().collect::<String>().trim().to_lowercase();
    let mut artists: Vec<String> = artists.into_iter().map(plain).collect();
    artists.sort();
    format!("{}|{}", plain(title), artists.join(","))
}

/// The songs a tierlist can be made of.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Source {
    /// Those the pool offers, each recording once.
    offered: Vec<String>,
    /// Those the library has, offered or ranked.
    known: HashSet<String>,
    /// Another copy of an offered song → the one that stands for it.
    same: HashMap<String, String>,
}

impl Source {
    /// `offered` are the songs of the folders, then of the playlists: the first copy of a recording
    /// stands for all. `keys` has the [key](track_key) of every song the library knows, those ranked
    /// already among them.
    pub fn new(offered: impl IntoIterator<Item = String>, keys: &HashMap<String, String>) -> Self {
        let (mut source, mut first) = (Self::default(), HashMap::<&str, String>::new());
        let mut seen = HashSet::new();
        for id in offered {
            let Some(key) = keys.get(&id).filter(|_| seen.insert(id.clone())) else { continue };
            match first.get(key.as_str()) {
                Some(stands) => drop(source.same.insert(id, stands.clone())),
                None => {
                    first.insert(key, id.clone());
                    source.offered.push(id);
                }
            }
        }
        source.known = keys.keys().cloned().collect();
        source
    }

    fn stands_for<'a>(&'a self, id: &'a str) -> &'a str {
        self.same.get(id).map_or(id, String::as_str)
    }
}

/// A row of the board.
#[derive(Debug, Clone, Default, PartialEq)]
struct Row {
    tier: String,
    items: Vec<String>,
    /// The songs of the tier the library does not have now, with the places they held.
    gone: Vec<(usize, String)>,
}

/// A place on the board: the tiers have the first numbers, the pool the one after them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Place {
    pub list: usize,
    pub at: usize,
}

/// Where the arrows lead.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Way {
    Left,
    Right,
    Up,
    Down,
}

/// What stands in each tier and what is left in the pool. From the moment it is laid out it is what
/// the order is: the saved tierlist follows it.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Board {
    tiers: Vec<Row>,
    pool: Vec<String>,
}

impl Board {
    /// Lays out what was saved.
    pub fn new(tierlist: &Tierlist, source: &Source) -> Self {
        let tiers = tierlist.tiers.iter().map(|tier| (tier.id.clone(), tier.items.clone()));
        Self::laid(tiers.collect(), Vec::new(), source)
    }

    /// Follows the tiers the tierlist has now and the songs there are, and keeps the order.
    pub fn follow(&mut self, tierlist: &Tierlist, source: &Source) {
        let tiers = tierlist.tiers.iter().map(|tier| {
            let row = self.tiers.iter().find(|row| row.tier == tier.id);
            (tier.id.clone(), row.map(Row::all).unwrap_or_default())
        });
        *self = Self::laid(tiers.collect(), std::mem::take(&mut self.pool), source);
    }

    fn laid(tiers: Vec<(String, Vec<String>)>, pool: Vec<String>, source: &Source) -> Self {
        let mut placed = HashSet::new();
        let tiers = tiers
            .into_iter()
            .map(|(tier, songs)| {
                let mut row = Row { tier, ..Row::default() };
                let songs = songs.iter().map(|id| source.stands_for(id).to_owned());
                for (at, id) in songs.filter(|id| placed.insert(id.clone())).collect::<Vec<_>>().into_iter().enumerate()
                {
                    if source.known.contains(&id) {
                        row.items.push(id);
                    } else {
                        row.gone.push((at, id));
                    }
                }
                row
            })
            .collect();
        let offered: HashSet<&String> = source.offered.iter().collect();
        let mut pool: Vec<String> =
            pool.into_iter().filter(|id| offered.contains(id) && placed.insert(id.clone())).collect();
        pool.extend(source.offered.iter().filter(|&id| placed.insert(id.clone())).cloned());
        Self { tiers, pool }
    }

    /// The number of the pool's list.
    pub fn pool(&self) -> usize {
        self.tiers.len()
    }

    pub fn items(&self, list: usize) -> &[String] {
        self.tiers.get(list).map_or(&self.pool, |row| &row.items)
    }

    fn items_mut(&mut self, list: usize) -> &mut Vec<String> {
        match self.tiers.get_mut(list) {
            Some(row) => &mut row.items,
            None => &mut self.pool,
        }
    }

    pub fn find(&self, song: &str) -> Option<Place> {
        (0..=self.pool()).find_map(|list| {
            let at = self.items(list).iter().position(|id| id == song)?;
            Some(Place { list, at })
        })
    }

    /// Takes a song to a place, counted without the song itself. Answers where it came to stand.
    pub fn put(&mut self, song: &str, to: Place) -> Option<Place> {
        let from = self.find(song)?;
        let id = self.items_mut(from.list).remove(from.at);
        let items = self.items_mut(to.list);
        let at = to.at.min(items.len());
        items.insert(at, id);
        Some(Place { list: to.list.min(self.pool()), at })
    }

    /// Takes a song off the board.
    pub fn take_away(&mut self, song: &str) {
        if let Some(place) = self.find(song) {
            self.items_mut(place.list).remove(place.at);
        }
    }

    /// Sends a song to the end of the tier a digit names, counted from one, or of the pool for zero.
    pub fn send(&mut self, song: &str, digit: usize) -> Option<Place> {
        let to = match digit {
            0 => self.pool(),
            digit if digit <= self.tiers.len() => digit - 1,
            _ => return None,
        };
        (self.find(song)?.list != to).then(|| self.put(song, Place { list: to, at: usize::MAX })).flatten()
    }

    /// Moves a song one step within its tier.
    pub fn nudge(&mut self, song: &str, is_back: bool) -> Option<Place> {
        let Place { list, at } = self.find(song)?;
        self.put(song, Place { list, at: if is_back { at.saturating_sub(1) } else { at + 1 } })
    }

    /// The song an arrow leads to: the one before or after, or the one above or below in the nearest
    /// tier that has any.
    pub fn beside(&self, song: &str, way: Way) -> Option<&str> {
        let Place { list, at } = self.find(song)?;
        let (before, after) = (|| (0..list).rev(), || list + 1..=self.pool());
        let filled =
            |lists: &mut dyn Iterator<Item = usize>| lists.map(|list| self.items(list)).find(|items| !items.is_empty());
        let found = match way {
            Way::Left if at > 0 => &self.items(list)[at - 1],
            Way::Right if at + 1 < self.items(list).len() => &self.items(list)[at + 1],
            Way::Left => filled(&mut before())?.last()?,
            Way::Right => filled(&mut after())?.first()?,
            Way::Up | Way::Down => {
                let items = if way == Way::Up { filled(&mut before()) } else { filled(&mut after()) }?;
                &items[at.min(items.len() - 1)]
            }
        };
        Some(found)
    }

    /// Every song on the board, the best first and the pool last: what plays after one of them.
    pub fn queue(&self) -> Vec<String> {
        (0..=self.pool()).flat_map(|list| self.items(list)).cloned().collect()
    }

    /// Writes the order into the tierlist. `false` when it has it already.
    pub fn save_to(&self, tierlist: &mut Tierlist) -> bool {
        let mut is_changed = false;
        for tier in &mut tierlist.tiers {
            let Some(row) = self.tiers.iter().find(|row| row.tier == tier.id) else { continue };
            let items = row.all();
            if tier.items != items {
                (tier.items, is_changed) = (items, true);
            }
        }
        is_changed
    }
}

impl Row {
    /// The songs with those that are gone at their places.
    fn all(&self) -> Vec<String> {
        let mut items = self.items.clone();
        for (at, id) in &self.gone {
            items.insert((*at).min(items.len()), id.clone());
        }
        items
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn tierlist(tiers: &[(&str, &[&str])]) -> Tierlist {
        let tiers: Vec<Value> =
            tiers.iter().map(|(id, items)| json!({ "tierId": id, "name": id, "items": items })).collect();
        serde_json::from_value(json!({ "tierlistId": "t", "name": "Best", "tiers": tiers })).expect("a tierlist")
    }

    /// Songs whose key is their id, or the part before a dot: `a.2` is another copy of `a`.
    fn source(offered: &[&str], known: &[&str]) -> Source {
        let all = offered.iter().chain(known);
        let keys = all.map(|id| ((*id).to_owned(), id.split('.').next().unwrap_or(id).to_owned())).collect();
        Source::new(offered.iter().map(|id| (*id).to_owned()), &keys)
    }

    fn lists(board: &Board) -> Vec<Vec<&str>> {
        (0..=board.pool()).map(|list| board.items(list).iter().map(String::as_str).collect()).collect()
    }

    #[test]
    fn what_was_saved_is_laid_out_and_the_rest_waits_in_the_pool() {
        let board = Board::new(&tierlist(&[("s", &["b"]), ("a", &["c", "b"])]), &source(&["a", "b", "c", "d"], &[]));
        assert_eq!(lists(&board), [vec!["b"], vec!["c"], vec!["a", "d"]]);
    }

    #[test]
    fn a_ranked_song_outlives_its_source() {
        let list = tierlist(&[("s", &["a", "b"])]);
        let mut board = Board::new(&list, &source(&["a", "b", "c"], &[]));
        // The source is another one now: its songs are the pool, the ranking stays.
        board.follow(&list, &source(&["d"], &["a", "b"]));
        assert_eq!(lists(&board), [vec!["a", "b"], vec!["d"]]);
        board.follow(&list, &source(&[], &["a", "b"]));
        assert_eq!(lists(&board), [vec!["a", "b"], vec![]]);
    }

    #[test]
    fn a_song_the_library_lost_keeps_its_place_unseen() {
        let mut list = tierlist(&[("s", &["a", "b", "c"])]);
        let mut board = Board::new(&list, &source(&["a", "c", "d"], &[]));
        assert_eq!(lists(&board), [vec!["a", "c"], vec!["d"]]);
        assert!(!board.save_to(&mut list), "nothing to write: only the library changed");
        board.put("d", Place { list: 0, at: 0 });
        assert!(board.save_to(&mut list));
        assert_eq!(list.tiers[0].items, ["d", "b", "a", "c"]);
        // It is back where it was.
        board.follow(&list, &source(&["a", "b", "c", "d"], &[]));
        assert_eq!(lists(&board), [vec!["d", "b", "a", "c"], vec![]]);
    }

    #[test]
    fn copies_of_a_recording_are_one_card() {
        let source = source(&["a", "b", "a.2", "b"], &[]);
        assert_eq!(lists(&Board::new(&tierlist(&[("s", &["a.2"])]), &source)), [vec!["a"], vec!["b"]]);
        // Ranked twice, once as each copy: the better place counts.
        let twice = tierlist(&[("s", &["a.2"]), ("a", &["a"])]);
        assert_eq!(lists(&Board::new(&twice, &source)), [vec!["a"], vec![], vec!["b"]]);
        assert_eq!(track_key(" Sóng", ["B", "a"]), track_key("SO\u{301}NG", ["A", "b"]));
        assert_ne!(track_key("Song", ["A"]), track_key("Song", ["B"]));
    }

    #[test]
    fn the_pool_keeps_its_order_and_new_songs_go_last() {
        let list = tierlist(&[("s", &[])]);
        let mut board = Board::new(&list, &source(&["a", "b", "c"], &[]));
        board.put("c", Place { list: 1, at: 0 });
        board.follow(&list, &source(&["new", "a", "c"], &[]));
        assert_eq!(lists(&board), [vec![], vec!["c", "a", "new"]]);
    }

    #[test]
    fn a_tier_taken_away_gives_its_songs_back() {
        let mut list = tierlist(&[("s", &["a"]), ("a", &["b"])]);
        let source = source(&["a", "b"], &[]);
        let mut board = Board::new(&list, &source);
        list.tiers.remove(0);
        board.follow(&list, &source);
        assert_eq!(lists(&board), [vec!["b"], vec!["a"]]);
        list.add_tier("new".to_owned());
        board.follow(&list, &source);
        assert_eq!(lists(&board), [vec!["b"], vec![], vec!["a"]]);
    }

    #[test]
    fn songs_are_put_sent_and_nudged() {
        let list = tierlist(&[("s", &["a", "b", "c"]), ("a", &[])]);
        let mut board = Board::new(&list, &source(&["a", "b", "c", "d"], &[]));
        assert_eq!(board.put("a", Place { list: 0, at: 2 }), Some(Place { list: 0, at: 2 }));
        assert_eq!(lists(&board)[0], ["b", "c", "a"]);
        assert_eq!(board.nudge("a", true), Some(Place { list: 0, at: 1 }));
        assert_eq!(board.nudge("c", false), Some(Place { list: 0, at: 2 }));
        assert_eq!(board.send("b", 2), Some(Place { list: 1, at: 0 }));
        assert_eq!(board.send("b", 2), None);
        assert_eq!(board.send("b", 3), None, "there is no third tier");
        assert_eq!(board.send("b", 0), Some(Place { list: 2, at: 1 }));
        assert_eq!(lists(&board), [vec!["a", "c"], vec![], vec!["d", "b"]]);
        assert_eq!(board.queue(), ["a", "c", "d", "b"]);
        board.take_away("c");
        assert_eq!(board.find("c"), None);
    }

    #[test]
    fn the_arrows_pass_over_what_is_empty() {
        let list = tierlist(&[("s", &["a", "b"]), ("a", &[]), ("b", &["c"])]);
        let board = Board::new(&list, &source(&["a", "b", "c", "d", "e"], &[]));
        assert_eq!(board.beside("a", Way::Left), None);
        assert_eq!(board.beside("a", Way::Right), Some("b"));
        assert_eq!(board.beside("b", Way::Right), Some("c"));
        assert_eq!(board.beside("b", Way::Down), Some("c"));
        assert_eq!(board.beside("c", Way::Up), Some("a"));
        assert_eq!(board.beside("c", Way::Left), Some("b"));
        assert_eq!(board.beside("d", Way::Up), Some("c"));
        assert_eq!(board.beside("e", Way::Down), None);
    }

    #[test]
    fn what_is_not_known_here_is_written_back() {
        let saved = json!({
            "tierlistId": "t", "name": "Best", "createdDate": "2026-01-01T00:00:00.000Z",
            "sourcePlaylistIds": ["p"], "sourceFolderPaths": [], "labelMode": "artistAndTrack",
            "influencesShuffle": true, "shuffleExcluded": ["a"],
            "tiers": [{ "tierId": "s", "name": "S", "items": ["a"], "orphanedItems": [{ "songId": "x" }] }],
        });
        let mut list: Tierlist = serde_json::from_value(saved.clone()).expect("a tierlist");
        assert!(list.shows_play_button());
        assert_eq!(serde_json::to_value(&list).expect("json"), saved);
        list.turn_exclusion("b");
        list.turn_exclusion("a");
        assert_eq!(list.shuffle_excluded, ["b"]);
        let odd = json!({ "tierlistId": "t", "tiers": null, "labelMode": "other", "shuffleExcluded": null });
        let list: Tierlist = serde_json::from_value(odd).expect("a tierlist");
        assert_eq!((list.label_mode, list.tiers.len()), (LabelMode::Track, 0));
    }
}
