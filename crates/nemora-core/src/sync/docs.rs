//! What the user makes and changes as a whole: playlists, tierlists, the few settings that are
//! about the music, 1.x's ratings. The storage keeps each as one readable JSON file; a file changed
//! on two sides is merged against the one both had ([`super::merge3`]).

use std::collections::{BTreeMap, HashMap, HashSet};

use rusqlite::{Connection, OptionalExtension, params};
use serde_json::{Map, Value, json};

use super::facts::Names;
use super::merge3;
use crate::db::now_ms;
use crate::error::Result;
use crate::import::replace_strings;

/// The document of a path, `None` when there is none (or no more).
pub(crate) type Docs = BTreeMap<String, Value>;

const PLAYLISTS: &str = "docs/playlists/";
const TIERLISTS: &str = "docs/tierlists/";
const SETTINGS: &str = "docs/settings/";
const RATINGS: &str = "docs/ratings.json";
/// `meta` keys of the installs whose 1.x history this library holds.
const INSTALLS: &str = "import:install:";
const TOTAL_DUELS: &str = "elo.imported_total_duels";

/// Settings that go along with the music, by the name they have in the storage. Everything else
/// (the look, the window, the folders, the sound) belongs to the device.
#[derive(Clone, Copy, PartialEq)]
enum Setting {
    /// A row of `settings_shared`.
    Shared(&'static str),
    /// A row of `settings_device`.
    Device(&'static str),
    /// The pinned playlists: the phone's own key, and a preference of the desktop's view.
    Pinned,
}
const SHARED: [(&str, Setting); 4] = [
    ("liked-artists", Setting::Shared("artists.liked")),
    ("tournament", Setting::Shared("elo.tournament")),
    ("dismissed-suggestions", Setting::Device("tierSuggestions.dismissed")),
    ("pinned-playlists", Setting::Pinned),
];
const PINNED_KEY: &str = "playlists.pinned";

pub(crate) fn is_doc(path: &str) -> bool {
    path.starts_with("docs/")
}

/// Two states of a document are one when only who touched it last differs.
fn is_same(a: Option<&Value>, b: Option<&Value>) -> bool {
    let bare = |v: &Value| {
        let mut v = v.clone();
        if let Some(map) = v.as_object_mut() {
            map.remove("at");
            map.remove("by");
        }
        v
    };
    a.map(bare) == b.map(bare)
}

fn stamp(doc: &Value) -> (i64, &str) {
    (doc["at"].as_i64().unwrap_or(0), doc["by"].as_str().unwrap_or(""))
}

/// The file's text: a field to a line, and each song of a list on a line of its own, so the history
/// of the storage reads as what was added and what was removed.
pub(crate) fn text(doc: &Value) -> String {
    let Some(map) = doc.as_object() else { return doc.to_string() };
    let field = |(key, value): (&String, &Value)| {
        let value = match value.as_array().filter(|a| !a.is_empty()) {
            Some(items) => {
                let lines: Vec<String> = items.iter().map(|i| format!("    {i}")).collect();
                format!("[\n{}\n  ]", lines.join(",\n"))
            }
            None => value.to_string(),
        };
        format!("  {}: {value}", Value::from(key.as_str()))
    };
    format!("{{\n{}\n}}\n", map.iter().map(field).collect::<Vec<_>>().join(",\n"))
}

/// A file's name for an id, whatever characters an old one has.
fn path(folder: &str, id: &str) -> String {
    let mut name = String::new();
    for b in id.bytes() {
        if b.is_ascii_alphanumeric() || b == b'-' || b == b'_' {
            name.push(b as char);
        } else {
            name.push_str(&format!("%{b:02X}"));
        }
    }
    format!("{folder}{name}.json")
}

fn id_of(path: &str, folder: &str) -> Option<String> {
    let name = path.strip_prefix(folder)?.strip_suffix(".json")?.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < name.len() {
        if name[i] == b'%' {
            out.push(u8::from_str_radix(std::str::from_utf8(name.get(i + 1..i + 3)?).ok()?, 16).ok()?);
            i += 3;
        } else {
            out.push(name[i]);
            i += 1;
        }
    }
    String::from_utf8(out).ok()
}

// ----- the library's documents -------------------------------------------------------------------

pub(crate) fn bases(conn: &Connection) -> Result<Docs> {
    let mut stmt = conn.prepare("SELECT path, body FROM sync_docs")?;
    let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?;
    rows.map(|row| {
        let (path, body) = row?;
        Ok((path, serde_json::from_str(&body)?))
    })
    .collect()
}

pub(crate) fn set_base(conn: &Connection, path: &str, doc: Option<&Value>) -> Result<()> {
    match doc {
        Some(doc) => conn.execute(
            "INSERT INTO sync_docs (path, body) VALUES (?1, ?2) ON CONFLICT(path) DO UPDATE SET body = excluded.body",
            [path, &doc.to_string()],
        )?,
        None => conn.execute("DELETE FROM sync_docs WHERE path = ?1", [path])?,
    };
    Ok(())
}

/// Every document as this library has it now.
pub(crate) fn local(conn: &Connection, names: &Names, bases: &Docs) -> Result<Docs> {
    let mut out = Docs::new();
    playlists(conn, names, bases, &mut out)?;
    tierlists(conn, names, &mut out)?;
    settings(conn, names, bases, &mut out)?;
    if let Some(ratings) = ratings(conn)? {
        out.insert(RATINGS.into(), ratings);
    }
    Ok(out)
}

fn playlists(conn: &Connection, names: &Names, bases: &Docs, out: &mut Docs) -> Result<()> {
    let mut songs: HashMap<String, Vec<Value>> = HashMap::new();
    let mut stmt = conn.prepare(
        "SELECT playlist_id, song_id, pending_id, variant_hint FROM playlist_items ORDER BY playlist_id, position",
    )?;
    let rows = stmt.query_map([], |r| {
        Ok((r.get::<_, String>(0)?, r.get::<_, Option<String>>(1)?, r.get::<_, Option<i64>>(2)?, r.get(3)?))
    })?;
    for row in rows {
        let (playlist, song, pending, hint): (_, _, _, Option<String>) = row?;
        let entry = match (song, pending.and_then(|p| names.lost_name.get(&p))) {
            (Some(song), _) => match (&hint, crate::versions::from_hint(hint.as_deref())) {
                (_, Some(version)) => match names.version_uid.get(&version) {
                    Some(uid) => json!({ "song": song, "version": uid }),
                    None => Value::from(song),
                },
                (Some(tags), None) => json!({ "song": song, "tags": tags }),
                (None, None) => Value::from(song),
            },
            (None, Some((lost, _))) => json!({ "lost": lost }),
            (None, None) => continue,
        };
        songs.entry(playlist).or_default().push(entry);
    }
    let mut stmt = conn.prepare(
        "SELECT playlist_id, name, cover_hash, pinned_position, created_at, updated_at, updated_by
         FROM playlists WHERE deleted_at IS NULL",
    )?;
    let rows = stmt.query_map([], |r| {
        let mut doc = Map::new();
        doc.insert("name".into(), r.get::<_, String>(1)?.into());
        if let Some(cover) = r.get::<_, Option<String>>(2)? {
            doc.insert("cover".into(), cover.into());
        }
        if let Some(pinned) = r.get::<_, Option<i64>>(3)? {
            doc.insert("pinned".into(), pinned.into());
        }
        doc.insert("created".into(), r.get::<_, i64>(4)?.into());
        doc.insert("at".into(), r.get::<_, i64>(5)?.into());
        doc.insert("by".into(), r.get::<_, String>(6)?.into());
        Ok((r.get::<_, String>(0)?, doc))
    })?;
    for row in rows {
        let (id, mut doc) = row?;
        let path = path(PLAYLISTS, &id);
        // Nobody takes a cover away: where there is none, this device has not got it yet.
        if !doc.contains_key("cover")
            && let Some(cover) = cover_of(bases, &id)
        {
            doc.insert("cover".into(), cover.into());
        }
        doc.insert("songs".into(), songs.remove(&id).unwrap_or_default().into());
        out.insert(path, Value::Object(doc));
    }
    Ok(())
}

/// The hash of the picture this playlist has in the storage.
pub(super) fn cover_of<'a>(bases: &'a Docs, playlist: &str) -> Option<&'a str> {
    bases.get(&path(PLAYLISTS, playlist))?["cover"].as_str()
}

/// The pictures of all playlists in the storage.
pub(super) fn covers(bases: &Docs) -> impl Iterator<Item = String> {
    let lists = bases.iter().filter(|(path, _)| path.starts_with(PLAYLISTS));
    lists.filter_map(|(_, doc)| Some(doc["cover"].as_str()?.to_owned()))
}

pub(super) fn has_cover(conn: &Connection, hash: &str) -> Result<bool> {
    Ok(conn.prepare_cached("SELECT 1 FROM covers WHERE cover_hash = ?1")?.exists([hash])?)
}

/// Documents name a song not found yet `pending:<row>`; between devices it is `lost:<name>`.
fn to_names(names: &Names) -> HashMap<String, String> {
    names.lost_name.iter().map(|(id, (name, _))| (format!("pending:{id}"), format!("lost:{name}"))).collect()
}

/// The document with the songs that were found since it was written.
fn found(path: &str, doc: &Value, names: &Names) -> Value {
    let song = |lost: &str| names.lost_id.get(lost).and_then(|(_, song)| song.as_deref());
    if !path.starts_with(PLAYLISTS) {
        let of = names.lost_id.iter().filter_map(|(lost, (_, song))| Some((format!("lost:{lost}"), song.clone()?)));
        return replace_strings(doc, &of.collect());
    }
    let mut doc = doc.clone();
    for entry in doc["songs"].as_array_mut().into_iter().flatten() {
        if let Some(song) = entry["lost"].as_str().and_then(song) {
            *entry = song.into();
        }
    }
    doc
}

fn from_names(names: &Names) -> HashMap<String, String> {
    let here = |(name, (id, song)): (&String, &(i64, Option<String>))| {
        (format!("lost:{name}"), song.clone().unwrap_or_else(|| format!("pending:{id}")))
    };
    names.lost_id.iter().map(here).collect()
}

fn tierlists(conn: &Connection, names: &Names, out: &mut Docs) -> Result<()> {
    let names = to_names(names);
    let mut stmt = conn.prepare(
        "SELECT tierlist_id, doc, created_at, updated_at, updated_by FROM tierlists WHERE deleted_at IS NULL",
    )?;
    let rows = stmt.query_map([], |r| {
        Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, i64>(2)?, r.get::<_, i64>(3)?, r.get(4)?))
    })?;
    for row in rows {
        let (id, doc, created, at, by): (_, _, _, _, String) = row?;
        let Ok(Value::Object(list)) = serde_json::from_str(&doc) else { continue };
        let Value::Object(mut list) = replace_strings(&Value::Object(list), &names) else { continue };
        // Its folders are paths of this device.
        list.remove("sourceFolderPaths");
        list.remove("tierlistId");
        list.insert("created".into(), created.into());
        list.insert("at".into(), at.into());
        list.insert("by".into(), by.into());
        out.insert(path(TIERLISTS, &id), Value::Object(list));
    }
    Ok(())
}

fn shared(conn: &Connection, key: &str) -> Result<Option<(Value, i64, String)>> {
    let row: Option<(String, i64, String)> = conn
        .prepare_cached("SELECT value, updated_at, updated_by FROM settings_shared WHERE key = ?1")?
        .query_row([key], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
        .optional()?;
    Ok(row.and_then(|(value, at, by)| Some((serde_json::from_str(&value).ok()?, at, by))))
}

fn settings(conn: &Connection, names: &Names, bases: &Docs, out: &mut Docs) -> Result<()> {
    let names = to_names(names);
    for (name, setting) in SHARED {
        let path = path(SETTINGS, name);
        let found = match setting {
            Setting::Shared(key) => shared(conn, key)?,
            Setting::Device(key) => conn
                .query_row("SELECT value FROM settings_device WHERE key = ?1", [key], |r| r.get::<_, String>(0))
                .optional()?
                .and_then(|v| Some((serde_json::from_str(&v).ok()?, 0, String::new()))),
            Setting::Pinned => {
                let base = bases.get(&path).map(|b| &b["value"]);
                let view = shared(conn, "preferences")?
                    .and_then(|(mut p, at, by)| Some((p.get_mut("pinnedPlaylists")?.take(), at, by)));
                // Each app writes its own key: the one that moved away from what both had is new.
                match (view, shared(conn, PINNED_KEY)?) {
                    (Some(view), Some(own)) => Some(if base == Some(&view.0) { own } else { view }),
                    (view, own) => view.or(own),
                }
            }
        };
        if let Some((value, at, by)) = found.filter(|(v, ..)| !v.is_null()) {
            out.insert(path, json!({ "value": replace_strings(&value, &names), "at": at, "by": by }));
        }
    }
    Ok(())
}

/// What 1.x left behind: ratings and the count of its duels, and which installs they come from.
fn ratings(conn: &Connection) -> Result<Option<Value>> {
    let mut stmt =
        conn.prepare("SELECT song_id, rating, games, wins, losses, draws FROM elo_baseline ORDER BY song_id")?;
    let songs: Map<String, Value> = stmt
        .query_map([], |r| {
            let of = [r.get::<_, i64>(2)?, r.get(3)?, r.get(4)?, r.get(5)?];
            Ok((r.get::<_, String>(0)?, json!([r.get::<_, f64>(1)?, of[0], of[1], of[2], of[3]])))
        })?
        .collect::<rusqlite::Result<_>>()?;
    if songs.is_empty() {
        return Ok(None);
    }
    let mut stmt = conn.prepare("SELECT substr(key, ?1) FROM meta WHERE key LIKE ?2 ORDER BY key")?;
    let installs: Vec<String> = stmt
        .query_map(params![INSTALLS.len() as i64 + 1, format!("{INSTALLS}%")], |r| r.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    let total = shared(conn, TOTAL_DUELS)?.map(|(v, ..)| v);
    let mut out = json!({ "installs": installs, "songs": songs });
    if let Some(total) = total {
        out["total"] = total;
    }
    Ok(Some(out))
}

// ----- from the storage --------------------------------------------------------------------------

/// What became of a document both sides had changed, for the report.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Merged {
    pub path: String,
    /// The playlist's or tierlist's name.
    pub name: String,
}

pub(crate) struct Taken {
    pub changed: usize,
    pub merged: Vec<Merged>,
}

/// Merges the documents that changed in the storage (`None`: removed there) into the library and
/// makes them the base of the next merge.
pub(crate) fn take_in(
    conn: &Connection,
    theirs: BTreeMap<String, Option<Value>>,
    names: &Names,
    devices: &HashSet<String>,
    me: &str,
) -> Result<Taken> {
    let bases = bases(conn)?;
    let written = theirs;
    let known = |(path, doc): (&String, &Value)| (path.clone(), found(path, doc, names));
    let theirs: BTreeMap<String, Option<Value>> =
        written.iter().map(|(p, d)| (p.clone(), d.as_ref().map(|d| found(p, d, names)))).collect();
    let bases: Docs = bases.iter().map(known).collect();
    let mut mine = local(conn, names, &bases)?;
    if adopt_namesakes(conn, &theirs, &bases, &mine)? {
        mine = local(conn, names, &bases)?;
    }
    let mut taken = Taken { changed: 0, merged: Vec::new() };
    for (path, their) in theirs {
        let (base, my) = (bases.get(&path), mine.get(&path));
        let merged = if is_same(my, base) {
            their.clone()
        } else if is_same(their.as_ref(), base) || is_same(their.as_ref(), my) {
            my.cloned()
        } else {
            match (my, &their) {
                (Some(my), Some(their)) => {
                    taken
                        .merged
                        .push(Merged { path: path.clone(), name: my["name"].as_str().unwrap_or("").to_owned() });
                    Some(both(&path, base, my, their, devices))
                }
                // Removed by one and changed by the other: it stays.
                (my, their) => my.cloned().or_else(|| their.clone()),
            }
        };
        let merged = if path == RATINGS { clean_ratings(merged, their.as_ref(), devices) } else { merged };
        if !is_same(merged.as_ref(), my) {
            write(conn, &path, merged.as_ref(), names, me)?;
            taken.changed += 1;
        }
        // As the storage has it: songs found since are news for the others.
        set_base(conn, &path, written[&path].as_ref())?;
    }
    // Ratings that came with a stats export of a device that syncs count its duels a second time.
    let is_told = bases.contains_key(RATINGS) || written.contains_key(RATINGS);
    if mine.get(RATINGS).is_some_and(|r| !is_told && is_tainted(r, devices)) {
        write(conn, RATINGS, None, names, me)?;
    }
    Ok(taken)
}

fn both(path: &str, base: Option<&Value>, mine: &Value, theirs: &Value, devices: &HashSet<String>) -> Value {
    let mine_is_later = stamp(mine) > stamp(theirs);
    let mut out = if path.starts_with(PLAYLISTS) {
        merge3::playlist(base, mine, theirs, mine_is_later)
    } else if path.starts_with(TIERLISTS) {
        merge3::tierlist(base, mine, theirs, mine_is_later)
    } else if path == RATINGS {
        merge_ratings(base, mine, theirs, devices)
    } else {
        let value = match (&mine["value"], &theirs["value"]) {
            (Value::Array(m), Value::Array(t)) => Value::Array(merge3::list(
                base.and_then(|b| b["value"].as_array()).map(Vec::as_slice),
                m,
                t,
                mine_is_later,
            )),
            (m, t) => merge3::value(base.map(|b| &b["value"]), m, t, mine_is_later),
        };
        json!({ "value": value })
    };
    if path != RATINGS {
        let (at, by) = stamp(mine).max(stamp(theirs));
        out["at"] = at.into();
        out["by"] = by.into();
    }
    out
}

fn installs(doc: &Value) -> HashSet<&str> {
    doc["installs"].as_array().into_iter().flatten().filter_map(Value::as_str).collect()
}

fn is_tainted(ratings: &Value, devices: &HashSet<String>) -> bool {
    installs(ratings).iter().any(|i| devices.contains(*i))
}

/// Never ratings that hold the duels of a device whose duels the storage has.
fn clean_ratings(merged: Option<Value>, theirs: Option<&Value>, devices: &HashSet<String>) -> Option<Value> {
    let clean = |doc: &Value| !is_tainted(doc, devices);
    merged.filter(clean).or_else(|| theirs.filter(|t| clean(t)).cloned())
}

fn merge_ratings(base: Option<&Value>, mine: &Value, theirs: &Value, devices: &HashSet<String>) -> Value {
    if is_tainted(theirs, devices) {
        return mine.clone();
    }
    let (of_mine, of_theirs) = (installs(mine), installs(theirs));
    if is_tainted(mine, devices) || !of_mine.is_disjoint(&of_theirs) || base.is_some() || of_mine.is_empty() {
        // One history told twice; the longer telling is right.
        return if of_mine.is_superset(&of_theirs) && of_mine.len() > of_theirs.len() && !is_tainted(mine, devices) {
            mine.clone()
        } else {
            theirs.clone()
        };
    }
    // Two old installs: games add up, the rating is their mean by games, as 1.x put two devices together.
    let mut songs = theirs["songs"].as_object().cloned().unwrap_or_default();
    for (song, m) in mine["songs"].as_object().into_iter().flatten() {
        let merged = match songs.get(song) {
            None => m.clone(),
            Some(t) => {
                let n = |v: &Value, i: usize| v[i].as_f64().unwrap_or(0.0);
                let games = n(m, 1) + n(t, 1);
                let mean = (n(m, 0) * n(m, 1) + n(t, 0) * n(t, 1)) / games;
                let rating = if games > 0.0 { crate::elo::round1(mean) } else { 1200.0 };
                let sum = |i: usize| (n(m, i) + n(t, i)) as i64;
                json!([rating, sum(1), sum(2), sum(3), sum(4)])
            }
        };
        songs.insert(song.clone(), merged);
    }
    let mut all: Vec<&str> = of_mine.union(&of_theirs).copied().collect();
    all.sort_unstable();
    let count = |doc: &Value| doc["total"].as_str().and_then(|t| t.parse::<i64>().ok()).unwrap_or(0);
    json!({ "installs": all, "songs": songs, "total": (count(mine) + count(theirs)).to_string() })
}

/// A playlist or a tierlist made on each device before they met is one, when it plainly is: a
/// playlist by its name, a tierlist when most of its songs are the same too. Here it takes the id it
/// has in the storage. Answers whether any did.
fn adopt_namesakes(
    conn: &Connection,
    theirs: &BTreeMap<String, Option<Value>>,
    bases: &Docs,
    mine: &Docs,
) -> Result<bool> {
    let mut renamed: HashMap<String, String> = HashMap::new();
    for folder in [PLAYLISTS, TIERLISTS] {
        let name = |doc: &Value| crate::search::fold::normalize(doc["name"].as_str().unwrap_or(""));
        let ranked = |doc: &Value| -> HashSet<String> {
            let tiers = doc["tiers"].as_array().into_iter().flatten();
            tiers
                .flat_map(|t| t["items"].as_array().into_iter().flatten())
                .filter_map(Value::as_str)
                .map(str::to_owned)
                .collect()
        };
        for (path, their) in theirs.range(folder.to_owned()..).take_while(|(p, _)| p.starts_with(folder)) {
            let Some(their) = their.as_ref().filter(|_| !mine.contains_key(path) && !bases.contains_key(path)) else {
                continue;
            };
            let twin = mine.range(folder.to_owned()..).take_while(|(p, _)| p.starts_with(folder)).find(|(p, my)| {
                if bases.contains_key(*p) || theirs.contains_key(*p) || name(my) != name(their) {
                    return false;
                }
                let is_taken = id_of(p, folder).is_none_or(|id| renamed.contains_key(&id));
                let (a, b) = (ranked(my), ranked(their));
                !is_taken && (folder == PLAYLISTS || a.intersection(&b).count() * 2 >= a.len().min(b.len()).max(1))
            });
            if let Some((old, new)) = twin.and_then(|(p, _)| Some((id_of(p, folder)?, id_of(path, folder)?))) {
                let (table, column) =
                    if folder == PLAYLISTS { ("playlists", "playlist_id") } else { ("tierlists", "tierlist_id") };
                // One of this id was removed here long ago; its row gives way.
                conn.execute(&format!("DELETE FROM {table} WHERE {column} = ?1"), [&new])?;
                conn.pragma_update(None, "defer_foreign_keys", "ON")?;
                conn.execute(&format!("UPDATE {table} SET {column} = ?2 WHERE {column} = ?1"), [&old, &new])?;
                if folder == PLAYLISTS {
                    conn.execute("UPDATE playlist_items SET playlist_id = ?2 WHERE playlist_id = ?1", [&old, &new])?;
                    conn.execute(
                        "UPDATE play_events SET source_id = ?2 WHERE source_kind = 'playlist' AND source_id = ?1
                           AND event_id NOT IN (SELECT key FROM sync_known WHERE kind = 'play')",
                        [&old, &new],
                    )?;
                }
                renamed.insert(old, new);
            }
        }
    }
    if renamed.is_empty() {
        return Ok(false);
    }
    // Whatever names them by id.
    for (table, key, value) in
        [("tierlists", "tierlist_id", "doc"), ("settings_shared", "key", "value"), ("settings_device", "key", "value")]
    {
        let rows: Vec<(String, String)> = conn
            .prepare(&format!("SELECT {key}, {value} FROM {table}"))?
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<rusqlite::Result<_>>()?;
        for (id, text) in rows {
            let Ok(was) = serde_json::from_str::<Value>(&text) else { continue };
            let now = replace_strings(&was, &renamed);
            if now != was {
                conn.execute(&format!("UPDATE {table} SET {value} = ?2 WHERE {key} = ?1"), [&id, &now.to_string()])?;
            }
        }
    }
    Ok(true)
}

// ----- into the library --------------------------------------------------------------------------

fn write(conn: &Connection, path: &str, doc: Option<&Value>, names: &Names, me: &str) -> Result<()> {
    let (at, by) = doc.map(stamp).map_or((now_ms(), me), |(at, by)| (at, if by.is_empty() { me } else { by }));
    if let Some(id) = id_of(path, PLAYLISTS) {
        return write_playlist(conn, &id, doc, names, (at, by));
    }
    if let Some(id) = id_of(path, TIERLISTS) {
        return write_tierlist(conn, &id, doc, names, (at, by));
    }
    if path == RATINGS {
        return write_ratings(conn, doc, me);
    }
    let setting = id_of(path, SETTINGS).and_then(|id| SHARED.iter().find(|(name, _)| id.as_str() == *name));
    let Some((_, setting)) = setting else { return Ok(()) };
    let value = doc.map(|d| replace_strings(&d["value"], &from_names(names)));
    let put = |key: &str, value: &Value| {
        conn.execute(
            "INSERT INTO settings_shared (key, value, updated_at, updated_by) VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value, updated_at = excluded.updated_at, updated_by = excluded.updated_by",
            params![key, value.to_string(), at, by],
        )
    };
    match (setting, value) {
        (Setting::Shared(key), Some(value)) => put(key, &value)?,
        (Setting::Shared(key), None) => conn.execute("DELETE FROM settings_shared WHERE key = ?1", [key])?,
        (Setting::Device(key), Some(value)) => conn.execute(
            "INSERT INTO settings_device (key, value) VALUES (?1, ?2) ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params![key, value.to_string()],
        )?,
        (Setting::Device(key), None) => conn.execute("DELETE FROM settings_device WHERE key = ?1", [key])?,
        (Setting::Pinned, value) => {
            let value = value.unwrap_or_else(|| json!([]));
            put(PINNED_KEY, &value)?;
            let mut preferences = shared(conn, "preferences")?.map_or_else(|| json!({}), |(p, ..)| p);
            preferences["pinnedPlaylists"] = value;
            put("preferences", &preferences)?
        }
    };
    Ok(())
}

fn write_playlist(
    conn: &Connection,
    id: &str,
    doc: Option<&Value>,
    names: &Names,
    (at, by): (i64, &str),
) -> Result<()> {
    let Some(doc) = doc else {
        conn.execute(
            "UPDATE playlists SET deleted_at = ?2, updated_at = ?2, updated_by = ?3 WHERE playlist_id = ?1",
            params![id, at, by],
        )?;
        return Ok(());
    };
    let cover = match doc["cover"].as_str() {
        Some(cover) if has_cover(conn, cover)? => Some(cover),
        _ => None,
    };
    conn.execute(
        "INSERT INTO playlists (playlist_id, name, cover_hash, pinned_position, created_at, updated_at, updated_by)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
         ON CONFLICT(playlist_id) DO UPDATE SET name = excluded.name, cover_hash = excluded.cover_hash,
           pinned_position = excluded.pinned_position, created_at = excluded.created_at,
           updated_at = excluded.updated_at, updated_by = excluded.updated_by, deleted_at = NULL",
        params![
            id,
            doc["name"].as_str().unwrap_or(""),
            cover,
            doc["pinned"].as_i64(),
            doc["created"].as_i64().unwrap_or(at),
            at,
            by
        ],
    )?;
    conn.execute("DELETE FROM playlist_items WHERE playlist_id = ?1", [id])?;
    let mut insert = conn.prepare_cached(
        "INSERT INTO playlist_items (playlist_id, position, song_id, pending_id, variant_hint) VALUES (?1, ?2, ?3, ?4, ?5)",
    )?;
    let mut position = 0;
    for entry in doc["songs"].as_array().into_iter().flatten() {
        let version = entry["version"].as_str().and_then(|uid| names.version_id.get(uid));
        let hint = version.map(|id| crate::versions::hint(*id)).or_else(|| entry["tags"].as_str().map(str::to_owned));
        let (song, pending) = match entry.as_str().or_else(|| entry["song"].as_str()) {
            Some(song) => (Some(song), None),
            None => match entry["lost"].as_str().and_then(|name| names.lost_id.get(name)) {
                Some((_, Some(song))) => (Some(song.as_str()), None),
                Some((pending, None)) => (None, Some(*pending)),
                None => continue,
            },
        };
        insert.execute(params![id, position, song, pending, hint])?;
        position += 1;
    }
    Ok(())
}

fn write_tierlist(
    conn: &Connection,
    id: &str,
    doc: Option<&Value>,
    names: &Names,
    (at, by): (i64, &str),
) -> Result<()> {
    let Some(mut list) = doc.map(|d| replace_strings(d, &from_names(names))) else {
        conn.execute(
            "UPDATE tierlists SET deleted_at = ?2, updated_at = ?2, updated_by = ?3 WHERE tierlist_id = ?1",
            params![id, at, by],
        )?;
        return Ok(());
    };
    let created = list["created"].as_i64().unwrap_or(at);
    let folders: Option<String> = conn
        .query_row("SELECT doc -> '$.sourceFolderPaths' FROM tierlists WHERE tierlist_id = ?1", [id], |r| r.get(0))
        .optional()?
        .flatten();
    if let Some(map) = list.as_object_mut() {
        for key in ["created", "at", "by"] {
            map.remove(key);
        }
        map.insert("tierlistId".into(), id.into());
        let folders = folders.and_then(|f| serde_json::from_str(&f).ok()).unwrap_or_else(|| json!([]));
        map.insert("sourceFolderPaths".into(), folders);
    }
    conn.execute(
        "INSERT INTO tierlists (tierlist_id, doc, created_at, updated_at, updated_by) VALUES (?1, ?2, ?3, ?4, ?5)
         ON CONFLICT(tierlist_id) DO UPDATE SET doc = excluded.doc, created_at = excluded.created_at,
           updated_at = excluded.updated_at, updated_by = excluded.updated_by, deleted_at = NULL",
        params![id, list.to_string(), created, at, by],
    )?;
    Ok(())
}

fn write_ratings(conn: &Connection, doc: Option<&Value>, me: &str) -> Result<()> {
    conn.execute("DELETE FROM elo_baseline", [])?;
    let now = now_ms();
    for (song, r) in doc.and_then(|d| d["songs"].as_object()).into_iter().flatten() {
        let n = |i: usize| r[i].as_i64().unwrap_or(0);
        conn.prepare_cached("INSERT INTO elo_baseline VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)")?.execute(params![
            song,
            r[0].as_f64().unwrap_or(1200.0),
            n(1),
            n(2),
            n(3),
            n(4),
            now
        ])?;
    }
    conn.execute("DELETE FROM meta WHERE key LIKE ?1", [format!("{INSTALLS}%")])?;
    for install in doc.map(installs).into_iter().flatten() {
        conn.execute(
            "INSERT INTO meta (key, value) VALUES (?1, ?2) ON CONFLICT(key) DO NOTHING",
            [format!("{INSTALLS}{install}"), now.to_string()],
        )?;
    }
    match doc.map(|d| &d["total"]).filter(|t| t.is_string()) {
        Some(total) => conn.execute(
            "INSERT INTO settings_shared (key, value, updated_at, updated_by) VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params![TOTAL_DUELS, total.to_string(), now, me],
        )?,
        None => conn.execute("DELETE FROM settings_shared WHERE key = ?1", [TOTAL_DUELS])?,
    };
    Ok(())
}

/// The songs a document speaks of: the library must have them before it can take it.
pub(crate) fn songs<'a>(path: &str, doc: &'a Value) -> Vec<&'a str> {
    if path.starts_with(PLAYLISTS) {
        let entries = doc["songs"].as_array().into_iter().flatten();
        entries.filter_map(|e| e.as_str().or_else(|| e["song"].as_str())).collect()
    } else if path == RATINGS {
        doc["songs"].as_object().into_iter().flatten().map(|(song, _)| song.as_str()).collect()
    } else {
        // A tierlist or a setting names songs without the library's help.
        Vec::new()
    }
}

/// What the library has otherwise than the storage: the document to put there, `None` to remove it.
/// `leave` are the paths the library could not take in yet.
pub(crate) fn unsent(
    conn: &Connection,
    names: &Names,
    leave: &HashSet<String>,
) -> Result<Vec<(String, Option<Value>)>> {
    let bases = bases(conn)?;
    let mut mine = local(conn, names, &bases)?;
    let mut out = Vec::new();
    for (path, base) in bases.iter().filter(|(p, _)| is_doc(p) && !leave.contains(*p)) {
        let my = mine.remove(path);
        if !is_same(my.as_ref(), Some(base)) {
            out.push((path.clone(), my));
        }
    }
    out.extend(
        mine.into_iter().filter(|(p, _)| !bases.contains_key(p) && !leave.contains(p)).map(|(p, d)| (p, Some(d))),
    );
    Ok(out)
}
