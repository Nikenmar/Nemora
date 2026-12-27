//! Two changes of one document made apart, put together. Each function takes the document as both
//! sides last had it (`base`, none when they never shared it), mine and theirs; `mine_is_later`
//! decides only where both changed the same thing.

use std::collections::{BTreeSet, HashMap, HashSet};

use serde_json::{Map, Value};

/// A value both may have changed.
pub(crate) fn value(base: Option<&Value>, mine: &Value, theirs: &Value, mine_is_later: bool) -> Value {
    if mine == theirs || base == Some(mine) {
        theirs.clone()
    } else if base == Some(theirs) || mine_is_later {
        mine.clone()
    } else {
        theirs.clone()
    }
}

/// Objects by their keys, one level deep. `null` stands for a key that is not there.
pub(crate) fn object(
    base: Option<&Value>,
    mine: &Value,
    theirs: &Value,
    mine_is_later: bool,
    leave_out: &[&str],
) -> Map<String, Value> {
    let empty = Map::new();
    let of = |v: &Value| v.as_object().cloned().unwrap_or_default();
    let (mine, theirs) = (of(mine), of(theirs));
    let base_map = base.and_then(Value::as_object).unwrap_or(&empty);
    let keys: BTreeSet<&String> = mine.keys().chain(theirs.keys()).collect();
    let mut out = Map::new();
    for key in keys.into_iter().filter(|k| !leave_out.contains(&k.as_str())) {
        let at = |m: &Map<String, Value>| m.get(key).cloned().unwrap_or(Value::Null);
        let before = base.map(|_| at(base_map));
        let merged = value(before.as_ref(), &at(&mine), &at(&theirs), mine_is_later);
        if !merged.is_null() {
            out.insert(key.clone(), merged);
        }
    }
    out
}

/// A list in the user's order. What either added stays, what either removed goes, and the order is
/// that of the later one; what only the earlier one added keeps its place after its neighbour.
pub(crate) fn list(base: Option<&[Value]>, mine: &[Value], theirs: &[Value], mine_is_later: bool) -> Vec<Value> {
    let (base_n, mine_n, theirs_n) = (numbered(base.unwrap_or_default()), numbered(mine), numbered(theirs));
    if base.is_some() && base_n == mine_n {
        return theirs.to_vec();
    }
    if base.is_some() && base_n == theirs_n {
        return mine.to_vec();
    }
    let set = |l: &[(String, usize)]| l.iter().cloned().collect::<HashSet<_>>();
    let (in_base, in_mine, in_theirs) = (set(&base_n), set(&mine_n), set(&theirs_n));
    let stays = |k: &(String, usize)| match (in_mine.contains(k), in_theirs.contains(k)) {
        (true, true) => true,
        (false, false) => false,
        _ => !in_base.contains(k),
    };
    // Whoever kept the order as it was has no say in it.
    let moved = |l: &[(String, usize)], other: &HashSet<(String, usize)>| {
        let now: Vec<_> = l.iter().filter(|k| in_base.contains(*k)).collect();
        let was: Vec<_> = base_n.iter().filter(|k| other.contains(*k)).collect();
        now != was
    };
    let mine_leads = match (moved(&mine_n, &in_mine), moved(&theirs_n, &in_theirs)) {
        (true, false) => true,
        (false, true) => false,
        _ => mine_is_later,
    };
    let (lead, lead_values, follow, follow_values) =
        if mine_leads { (&mine_n, mine, &theirs_n, theirs) } else { (&theirs_n, theirs, &mine_n, mine) };
    let mut out: Vec<(&(String, usize), &Value)> = lead.iter().zip(lead_values).filter(|(k, _)| stays(k)).collect();
    weave(&mut out, follow.iter().zip(follow_values).filter(|(k, _)| stays(k)));
    out.into_iter().map(|(_, v)| v.clone()).collect()
}

/// Puts what `out` has not after the one it follows in its own list.
fn weave<'a, K: PartialEq, V>(out: &mut Vec<(&'a K, V)>, others: impl Iterator<Item = (&'a K, V)>) {
    let mut before: Option<&K> = None;
    for (key, value) in others {
        if !out.iter().any(|(k, _)| *k == key) {
            let at = before.and_then(|b| out.iter().position(|(k, _)| *k == b)).map_or(0, |i| i + 1);
            out.insert(at, (key, value));
        }
        before = Some(key);
    }
}

/// The same song twice in a playlist is two entries. The tags it was added by only help to find its
/// file: with other tags noted, or none, it is the same entry.
fn numbered(list: &[Value]) -> Vec<(String, usize)> {
    let mut seen: HashMap<String, usize> = HashMap::new();
    list.iter()
        .map(|v| {
            let text = if v["tags"].is_string() { &v["song"] } else { v }.to_string();
            let n = seen.entry(text.clone()).or_default();
            *n += 1;
            (text, *n)
        })
        .collect()
}

fn array(doc: &Value, key: &str) -> Vec<Value> {
    doc[key].as_array().cloned().unwrap_or_default()
}

/// A playlist: its own fields one by one, its songs as a [`list`].
pub(crate) fn playlist(base: Option<&Value>, mine: &Value, theirs: &Value, mine_is_later: bool) -> Value {
    let mut out = object(base, mine, theirs, mine_is_later, &["songs", "created"]);
    let before = base.map(|b| array(b, "songs"));
    let songs = list(before.as_deref(), &array(mine, "songs"), &array(theirs, "songs"), mine_is_later);
    out.insert("songs".into(), Value::Array(songs));
    out.insert("created".into(), mine["created"].as_i64().into_iter().chain(theirs["created"].as_i64()).min().into());
    Value::Object(out)
}

/// A tierlist: every song by itself, so two people ranking different songs both keep their work.
pub(crate) fn tierlist(base: Option<&Value>, mine: &Value, theirs: &Value, mine_is_later: bool) -> Value {
    const LISTS: [&str; 2] = ["shuffleExcluded", "sourcePlaylistIds"];
    let mut out = object(base, mine, theirs, mine_is_later, &["tiers", LISTS[0], LISTS[1]]);
    for key in LISTS {
        if mine[key].is_array() || theirs[key].is_array() {
            let before = base.map(|b| array(b, key));
            let merged = list(before.as_deref(), &array(mine, key), &array(theirs, key), mine_is_later);
            out.insert(key.into(), Value::Array(merged));
        }
    }
    out.insert("tiers".into(), Value::Array(tiers(base, mine, theirs, mine_is_later)));
    Value::Object(out)
}

fn tiers(base: Option<&Value>, mine: &Value, theirs: &Value, mine_is_later: bool) -> Vec<Value> {
    let (before, mine, theirs) = (base.map(Tiers::of), Tiers::of(mine), Tiers::of(theirs));
    let (lead, follow) = if mine_is_later { (&mine, &theirs) } else { (&theirs, &mine) };
    let songs: BTreeSet<&str> = mine.place.keys().chain(theirs.place.keys()).copied().collect();
    let mut place: HashMap<&str, &str> = HashMap::new();
    for song in songs {
        let was = before.as_ref().and_then(|b| b.place.get(song)).copied();
        let (m, t) = (mine.place.get(song).copied(), theirs.place.get(song).copied());
        let now = if m == t || (before.is_some() && m == was) {
            t
        } else if before.is_some() && t == was {
            m
        } else {
            // Both moved it: the later one's place, unless that one took it away.
            lead.place.get(song).or_else(|| follow.place.get(song)).copied()
        };
        if let Some(tier) = now {
            place.insert(song, tier);
        }
    }
    let ids = |t: &Tiers| t.ids.iter().map(|id| Value::from(*id)).collect::<Vec<_>>();
    let base_ids = before.as_ref().map(ids);
    let mut order = list(base_ids.as_deref(), &ids(&mine), &ids(&theirs), mine_is_later);
    // A tier one side removed while the other ranked a song in it stays.
    for id in lead.ids.iter().chain(&follow.ids) {
        if place.values().any(|p| p == id) && !order.iter().any(|o| o == id) {
            order.push(Value::from(*id));
        }
    }
    order
        .iter()
        .filter_map(Value::as_str)
        .map(|id| {
            let null = Value::Null;
            let of = |t: &Tiers| t.docs.get(id).copied().unwrap_or(&null).clone();
            let (m, t) = (of(&mine), of(&theirs));
            // One that only one side has, or that neither had before, is taken as it is.
            let (m, t) = (if m.is_null() { t.clone() } else { m }, if t.is_null() { of(&mine) } else { t });
            let was = before.as_ref().map(of);
            let mut tier = object(was.as_ref(), &m, &t, mine_is_later, &["items"]);
            // The order inside it is of the side that changed the tier, or of the later one.
            let items = |t: &Tiers| t.docs.get(id).map(|d| array(d, "items")).unwrap_or_default();
            let unchanged = |t: &Tiers| before.as_ref().is_some_and(|b| items(b) == items(t));
            let (first, second) = if unchanged(lead) { (follow, lead) } else { (lead, follow) };
            let (first, second) = (items(first), items(second));
            let here = |list: &[Value]| -> Vec<String> {
                list.iter()
                    .filter_map(Value::as_str)
                    .filter(|s| place.get(s).is_some_and(|p| *p == id))
                    .map(str::to_owned)
                    .collect()
            };
            let (first, second) = (here(&first), here(&second));
            let mut songs: Vec<(&String, ())> = first.iter().map(|s| (s, ())).collect();
            weave(&mut songs, second.iter().map(|s| (s, ())));
            tier.insert("items".into(), songs.into_iter().map(|(s, ())| Value::from(s.as_str())).collect());
            Value::Object(tier)
        })
        .collect()
}

struct Tiers<'a> {
    ids: Vec<&'a str>,
    docs: HashMap<&'a str, &'a Value>,
    /// Which tier a song stands in.
    place: HashMap<&'a str, &'a str>,
}

impl<'a> Tiers<'a> {
    fn of(doc: &'a Value) -> Self {
        let mut out = Tiers { ids: Vec::new(), docs: HashMap::new(), place: HashMap::new() };
        for tier in doc["tiers"].as_array().into_iter().flatten() {
            let Some(id) = tier["tierId"].as_str() else { continue };
            out.ids.push(id);
            out.docs.insert(id, tier);
            for song in tier["items"].as_array().into_iter().flatten().filter_map(Value::as_str) {
                out.place.entry(song).or_insert(id);
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn words(text: &str) -> Vec<Value> {
        text.split_whitespace().map(Value::from).collect()
    }

    fn lists(base: Option<&str>, mine: &str, theirs: &str, mine_is_later: bool) -> String {
        let base = base.map(words);
        let out = list(base.as_deref(), &words(mine), &words(theirs), mine_is_later);
        out.iter().filter_map(Value::as_str).collect::<Vec<_>>().join(" ")
    }

    #[test]
    fn additions_of_both_stay_and_removals_of_either_go() {
        assert_eq!(lists(Some("a b c"), "a b c x", "a c y", true), "a c y x");
        assert_eq!(lists(Some("a b c"), "a b c x", "a c y", false), "a c x y", "the later addition is last");
        assert_eq!(lists(Some("a b c"), "b c", "a b", true), "b");
        // The same on the other device, where mine is theirs.
        assert_eq!(lists(Some("a b c"), "a c y", "a b c x", true), "a c x y");
        assert_eq!(lists(Some("a b"), "a b", "", true), "", "emptied by the other");
    }

    #[test]
    fn the_order_is_of_who_changed_it() {
        assert_eq!(lists(Some("a b c"), "c b a", "a b c x", false), "c x b a");
        assert_eq!(lists(Some("a b c"), "a b c x", "c b a", true), "c x b a");
        assert_eq!(lists(Some("a b c"), "c a b", "b c a", true), "c a b", "both: the later one");
        assert_eq!(lists(Some("a b c"), "c a b", "b c a", false), "b c a");
    }

    #[test]
    fn lists_never_shared_are_joined_and_a_song_twice_is_two() {
        assert_eq!(lists(None, "a b", "b c", false), "a b c");
        assert_eq!(lists(None, "a a b", "a", false), "a a b");
        assert_eq!(lists(Some("a"), "a a", "a a", true), "a a", "the same addition is one");
        assert_eq!(lists(Some("a a b"), "a b", "a a b c", true), "a b c");
    }

    fn ranked(tiers: &[(&str, &str)]) -> Value {
        let tiers: Vec<Value> =
            tiers.iter().map(|(id, items)| json!({ "tierId": id, "name": id, "items": words(items) })).collect();
        json!({ "name": "Best", "tiers": tiers })
    }

    fn shown(doc: &Value) -> String {
        let tier = |t: &Value| {
            let items: Vec<_> = t["items"].as_array().unwrap().iter().filter_map(Value::as_str).collect();
            format!("{}:{}", t["tierId"].as_str().unwrap(), items.join(","))
        };
        doc["tiers"].as_array().unwrap().iter().map(tier).collect::<Vec<_>>().join(" ")
    }

    #[test]
    fn two_who_ranked_different_songs_both_keep_their_work() {
        let base = ranked(&[("s", "a b"), ("b", "c d")]);
        let mine = ranked(&[("s", "c a b"), ("b", "d")]);
        let theirs = ranked(&[("s", "b"), ("b", "c d a e")]);
        assert_eq!(shown(&tierlist(Some(&base), &mine, &theirs, false)), "s:c,b b:d,a,e");
        assert_eq!(shown(&tierlist(Some(&base), &theirs, &mine, true)), "s:c,b b:d,a,e", "the same seen from there");
    }

    #[test]
    fn a_song_both_moved_goes_where_the_later_put_it() {
        let base = ranked(&[("s", ""), ("a", "x"), ("b", "")]);
        let (up, down) = (ranked(&[("s", "x"), ("a", ""), ("b", "")]), ranked(&[("s", ""), ("a", ""), ("b", "x")]));
        assert_eq!(shown(&tierlist(Some(&base), &up, &down, true)), "s:x a: b:");
        assert_eq!(shown(&tierlist(Some(&base), &up, &down, false)), "s: a: b:x");
        // Taken away by one, moved by the other: it stays.
        let away = ranked(&[("s", ""), ("a", ""), ("b", "")]);
        assert_eq!(shown(&tierlist(Some(&base), &up, &away, false)), "s:x a: b:");
    }

    #[test]
    fn a_tier_removed_here_and_used_there_stays() {
        let base = ranked(&[("s", "a"), ("b", "")]);
        let mine = ranked(&[("s", "a")]);
        let theirs = ranked(&[("s", ""), ("b", "a")]);
        assert_eq!(shown(&tierlist(Some(&base), &mine, &theirs, true)), "s: b:a");
        let mut named = theirs.clone();
        named["tiers"][0]["name"] = json!("Superb");
        let merged = tierlist(Some(&base), &mine, &named, true);
        assert_eq!(merged["tiers"][0]["name"], "Superb", "a name changed by one is taken");
    }

    #[test]
    fn fields_of_a_playlist_go_one_by_one() {
        let base = json!({ "name": "Road", "created": 5, "songs": ["a"] });
        let mine = json!({ "name": "Long road", "created": 5, "songs": ["a"] });
        let theirs = json!({ "name": "Road", "pinned": 2, "created": 5, "songs": ["a", "b"] });
        let merged = playlist(Some(&base), &mine, &theirs, false);
        assert_eq!(merged, json!({ "name": "Long road", "pinned": 2, "created": 5, "songs": ["a", "b"] }));
    }
}
