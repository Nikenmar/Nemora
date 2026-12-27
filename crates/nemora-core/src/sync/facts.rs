//! What happened (plays, duels, rounds, imported days) and what has one newest state (hearts,
//! hidden songs, lyrics, versions): read from the library as [`Record`]s the storage has not, and
//! taken from the storage into the library.

use std::collections::{HashMap, HashSet};

use rusqlite::{Connection, OptionalExtension, Row, params};

use super::record::{
    Counted, Day, Duel, File, FileIs, Guess, Have, Lost, Lyrics, LyricsAre, Play, Record, Song, Sound, Stamp, Switch,
    Tags, Version, VersionIs, kind,
};
use crate::db::now_ms;
use crate::error::Result;

/// This device's row numbers and the names that hold everywhere.
#[derive(Default)]
pub(crate) struct Names {
    pub version_uid: HashMap<i64, String>,
    pub version_id: HashMap<String, i64>,
    /// By `pending_id`: the name, and the song it turned out to be.
    pub lost_name: HashMap<i64, (String, Option<String>)>,
    pub lost_id: HashMap<String, (i64, Option<String>)>,
}

impl Names {
    pub fn read(conn: &Connection) -> Result<Self> {
        let mut out = Self::default();
        let mut stmt = conn.prepare("SELECT version_id, uid FROM song_versions WHERE uid IS NOT NULL")?;
        for row in stmt.query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)))? {
            let (id, uid) = row?;
            out.version_uid.insert(id, uid.clone());
            out.version_id.insert(uid, id);
        }
        let mut stmt = conn.prepare(
            "SELECT pending_id, source || ':' || old_song_id, resolved_to FROM pending_tracks WHERE old_song_id IS NOT NULL",
        )?;
        for row in stmt.query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?, r.get(2)?)))? {
            let (id, name, song): (i64, String, Option<String>) = row?;
            out.lost_name.insert(id, (name.clone(), song.clone()));
            out.lost_id.insert(name, (id, song));
        }
        Ok(out)
    }
}

/// What the storage has of one key.
struct Known {
    stamp: Stamp,
    gone: bool,
}

fn known(conn: &Connection, kind: &str, key: &str) -> Result<Option<Known>> {
    Ok(conn
        .prepare_cached("SELECT at, by, gone FROM sync_known WHERE kind = ?1 AND key = ?2")?
        .query_row([kind, key], |r| Ok(Known { stamp: Stamp { at: r.get(0)?, by: r.get(1)? }, gone: r.get(2)? }))
        .optional()?)
}

/// Notes that the storage has this record; an older state of the same thing changes nothing. A
/// version that was removed stays so: the plays that named it have forgotten it.
pub(crate) fn know(conn: &Connection, record: &Record) -> Result<()> {
    let ((kind, key), stamp) = (record.key(), record.stamp());
    conn.prepare_cached(
        "INSERT INTO sync_known (kind, key, at, by, mark, gone) VALUES (?1, ?2, ?3, ?4, ?5, ?6)
         ON CONFLICT(kind, key) DO UPDATE SET at = excluded.at, by = excluded.by, mark = excluded.mark, gone = excluded.gone
         WHERE CASE WHEN kind = 'version' AND gone <> excluded.gone THEN excluded.gone
                    ELSE (excluded.at, excluded.by) >= (at, by) END",
    )?
    .execute(params![kind, key, stamp.at, stamp.by, record.mark(), record.is_gone()])?;
    Ok(())
}

pub(crate) fn rows<T>(
    conn: &Connection,
    sql: &str,
    read: impl FnMut(&Row<'_>) -> rusqlite::Result<T>,
) -> Result<Vec<T>> {
    Ok(conn.prepare(sql)?.query_map([], read)?.collect::<rusqlite::Result<_>>()?)
}

// ----- what the storage has not ------------------------------------------------------------------

/// Every record the library has and the storage has not, songs first.
pub(crate) fn unsent(conn: &Connection, me: &str, devices: &HashSet<String>) -> Result<Vec<Record>> {
    let mut out = songs(conn)?;
    out.extend(lost(conn)?);
    out.extend(versions(conn, me)?);
    out.extend(plays(conn)?);
    out.extend(duels(conn)?);
    out.extend(guesses(conn)?);
    out.extend(days(conn, me, devices)?);
    out.extend(switches(conn, "favorites", kind::HEART)?.into_iter().map(Record::Heart));
    out.extend(switches(conn, "blacklist_songs", kind::HIDDEN)?.into_iter().map(Record::Hidden));
    out.extend(lyrics(conn, me)?);
    out.extend(sounds(conn)?);
    out.extend(music(conn)?);
    out.extend(haves(conn, me)?);
    Ok(out)
}

fn songs(conn: &Connection) -> Result<Vec<Record>> {
    let names = |sql: &str| -> Result<HashMap<i64, Vec<String>>> {
        let mut out: HashMap<i64, Vec<String>> = HashMap::new();
        for (variant, name) in rows(conn, sql, |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)))? {
            out.entry(variant).or_default().push(name);
        }
        Ok(out)
    };
    let found = rows(
        conn,
        "SELECT t.song_id, t.codec, t.sample_rate, t.bit_depth, t.channels, t.duration_ms, t.bitrate, t.first_seen_at,
                coalesce(v.last_seen_at, t.last_seen_at), v.variant_id, v.tag_signature, v.title, v.album, v.year,
                v.track_no, v.disc_no
         FROM tracks t LEFT JOIN track_variants v USING (song_id)
         WHERE NOT EXISTS (SELECT 1 FROM sync_known k WHERE k.kind = 'song'
                             AND k.key = t.song_id || '/' || coalesce(v.tag_signature, ''))
         ORDER BY t.song_id, v.variant_id",
        |r| {
            let song = Song {
                id: r.get(0)?,
                codec: r.get(1)?,
                rate: r.get(2)?,
                bits: r.get(3)?,
                channels: r.get(4)?,
                ms: r.get(5)?,
                bitrate: r.get(6)?,
                first: r.get(7)?,
                last: r.get(8)?,
                tags: None,
            };
            let Some(variant) = r.get::<_, Option<i64>>(9)? else { return Ok((song, None)) };
            let tags = Tags {
                signature: r.get(10)?,
                title: r.get(11)?,
                album: r.get(12)?,
                year: r.get(13)?,
                track: r.get(14)?,
                disc: r.get(15)?,
                artists: Vec::new(),
                album_artists: Vec::new(),
                genres: Vec::new(),
            };
            Ok((song, Some((variant, tags))))
        },
    )?;
    if found.is_empty() {
        return Ok(Vec::new());
    }
    let people = "SELECT variant_id, name FROM variant_artists WHERE role = 'artist' ORDER BY variant_id, position";
    let mut artists = names(people)?;
    let mut album_artists = names(&people.replace("'artist'", "'album_artist'"))?;
    let mut genres = names("SELECT variant_id, name FROM variant_genres ORDER BY variant_id, position")?;
    let whole = |(mut song, tags): (Song, Option<(i64, Tags)>)| {
        song.tags = tags.map(|(variant, tags)| Tags {
            artists: artists.remove(&variant).unwrap_or_default(),
            album_artists: album_artists.remove(&variant).unwrap_or_default(),
            genres: genres.remove(&variant).unwrap_or_default(),
            ..tags
        });
        Record::Song(song)
    };
    Ok(found.into_iter().map(whole).collect())
}

fn lost(conn: &Connection) -> Result<Vec<Record>> {
    let mut out = rows(
        conn,
        "SELECT source || ':' || old_song_id AS name, file_name, title, artists, duration_ms FROM pending_tracks
         WHERE old_song_id IS NOT NULL
           AND NOT EXISTS (SELECT 1 FROM sync_known k WHERE k.kind = 'lost' AND k.key = source || ':' || old_song_id)
         ORDER BY name",
        |r| {
            Ok(Record::Lost(Lost {
                id: r.get(0)?,
                file: r.get(1)?,
                title: r.get(2)?,
                artists: r.get(3)?,
                ms: r.get(4)?,
            }))
        },
    )?;
    out.extend(rows(
        conn,
        "SELECT source || ':' || old_song_id AS name, resolved_to FROM pending_tracks
         WHERE old_song_id IS NOT NULL AND resolved_to IS NOT NULL
           AND NOT EXISTS (SELECT 1 FROM sync_known k WHERE k.kind = 'found' AND k.key = source || ':' || old_song_id)
         ORDER BY name",
        |r| Ok(Record::Found { lost: r.get(0)?, song: r.get(1)? }),
    )?);
    Ok(out)
}

/// The things of `kind` the storage has and this library has no more: they were removed here.
fn removed(conn: &Connection, kind: &str, still_there: &str, me: &str) -> Result<Vec<(String, Stamp)>> {
    let now = now_ms();
    let sql =
        format!("SELECT key, at FROM sync_known WHERE kind = '{kind}' AND gone = 0 AND key NOT IN ({still_there})");
    rows(conn, &sql, |r| Ok((r.get(0)?, Stamp { at: now.max(r.get::<_, i64>(1)? + 1), by: me.to_owned() })))
}

fn versions(conn: &Connection, me: &str) -> Result<Vec<Record>> {
    let mut out = rows(
        conn,
        "SELECT v.uid, v.updated_at, v.updated_by, v.song_id, v.name, v.semitones, v.keep_pitch, v.reverb, v.size,
                v.created_at
         FROM song_versions v LEFT JOIN sync_known k ON k.kind = 'version' AND k.key = v.uid
         WHERE v.uid IS NOT NULL AND (k.key IS NULL OR k.gone OR k.at <> v.updated_at OR k.by <> v.updated_by)
         ORDER BY v.uid",
        |r| {
            let is = VersionIs {
                song: r.get(3)?,
                name: r.get(4)?,
                semitones: r.get(5)?,
                keep_pitch: r.get(6)?,
                reverb: r.get(7)?,
                size: r.get(8)?,
                created: r.get(9)?,
            };
            Ok(Record::Version(Version { id: r.get(0)?, stamp: Stamp { at: r.get(1)?, by: r.get(2)? }, is: Some(is) }))
        },
    )?;
    let gone = removed(conn, kind::VERSION, "SELECT uid FROM song_versions WHERE uid IS NOT NULL", me)?;
    out.extend(gone.into_iter().map(|(id, stamp)| Record::Version(Version { id, stamp, is: None })));
    Ok(out)
}

fn plays(conn: &Connection) -> Result<Vec<Record>> {
    rows(
        conn,
        "SELECT e.event_id, e.song_id, e.started_at, e.ended_at, e.utc_offset_min, e.heard_ms, e.duration_ms,
                e.max_position_ms, e.end_reason, e.source_kind, e.source_id, e.seeks, d.start_reason, d.seeks, v.uid
         FROM play_events e LEFT JOIN play_details d USING (event_id)
           LEFT JOIN song_versions v ON v.version_id = d.version_id
         WHERE NOT EXISTS (SELECT 1 FROM sync_known k WHERE k.kind = 'play' AND k.key = e.event_id)
         ORDER BY e.started_at, e.event_id",
        |r| {
            Ok(Record::Play(Play {
                id: r.get(0)?,
                song: r.get(1)?,
                start: r.get(2)?,
                end: r.get(3)?,
                zone: r.get(4)?,
                heard: r.get(5)?,
                ms: r.get(6)?,
                furthest: r.get(7)?,
                ended: r.get(8)?,
                from: r.get(9)?,
                from_id: r.get(10)?,
                hot: r.get(11)?,
                began: r.get(12)?,
                seeks: r.get(13)?,
                version: r.get(14)?,
            }))
        },
    )
}

fn duels(conn: &Connection) -> Result<Vec<Record>> {
    let found = rows(
        conn,
        "SELECT duel_id, imported, at, song_a, song_b, outcome, skip_reason, delta_a, delta_b FROM duels d
         WHERE imported = 1 OR NOT EXISTS (SELECT 1 FROM sync_known k WHERE k.kind = 'duel' AND k.key = d.duel_id)
         ORDER BY at, duel_id",
        |r| {
            let id: String = r.get(0)?;
            Ok(Duel {
                id: (!r.get::<_, bool>(1)?).then_some(id),
                at: r.get(2)?,
                a: r.get(3)?,
                b: r.get(4)?,
                outcome: r.get(5)?,
                skipped: r.get(6)?,
                moved_a: r.get(7)?,
                moved_b: r.get(8)?,
            })
        },
    )?;
    let mut out = Vec::new();
    for duel in found {
        if duel.id.is_none() && known(conn, kind::DUEL, &duel.name())?.is_some() {
            continue;
        }
        out.push(Record::Duel(duel));
    }
    Ok(out)
}

fn guesses(conn: &Connection) -> Result<Vec<Record>> {
    rows(
        conn,
        "SELECT round_id, device_id, song_id, at, attempts, gave_up, pool_kind FROM guessr_rounds g
         WHERE NOT EXISTS (SELECT 1 FROM sync_known k WHERE k.kind = 'guess' AND k.key = g.round_id) ORDER BY at, round_id",
        |r| {
            Ok(Record::Guess(Guess {
                id: r.get(0)?,
                device: r.get(1)?,
                song: r.get(2)?,
                at: r.get(3)?,
                attempts: r.get(4)?,
                gave_up: r.get(5)?,
                pool: r.get(6)?,
            }))
        },
    )
}

/// Days counted by 1.x. A source that is itself a device here has its plays in the storage; its
/// days, brought by a stats export, would count them twice.
fn days(conn: &Connection, me: &str, devices: &HashSet<String>) -> Result<Vec<Record>> {
    let now = now_ms();
    let changed: Vec<(String, String, Stamp)> = rows(
        conn,
        "SELECT d.source_id, d.day, sum(d.l) || ':' || sum(d.f) || ':' || sum(d.s) AS mark, k.mark, k.at
         FROM legacy_daily d LEFT JOIN sync_known k ON k.kind = 'day' AND k.key = d.source_id || '/' || d.day
         GROUP BY d.source_id, d.day ORDER BY d.source_id, d.day",
        |r| {
            let (mark, was): (String, Option<String>) = (r.get(2)?, r.get(3)?);
            let at = r.get::<_, Option<i64>>(4)?.map_or(now, |at| now.max(at + 1));
            Ok((was.as_ref() != Some(&mark)).then_some((r.get(0)?, r.get(1)?, Stamp { at, by: me.to_owned() })))
        },
    )?
    .into_iter()
    .flatten()
    .filter(|(source, ..): &(String, String, Stamp)| !devices.contains(source))
    .collect();
    let mut of_day = conn.prepare(
        "SELECT d.song_id, p.source || ':' || p.old_song_id, d.l, d.f, d.s, d.hours
         FROM legacy_daily d LEFT JOIN pending_tracks p USING (pending_id)
         WHERE d.source_id = ?1 AND d.day = ?2 ORDER BY 1, 2",
    )?;
    let mut out = Vec::new();
    for (source, day, stamp) in changed {
        let songs = of_day
            .query_map([&source, &day], |r| {
                Ok(Counted {
                    song: r.get(0)?,
                    lost: r.get(1)?,
                    listens: r.get(2)?,
                    full: r.get(3)?,
                    skips: r.get(4)?,
                    hours: r.get(5)?,
                })
            })?
            .collect::<rusqlite::Result<_>>()?;
        out.push(Record::Day(Day { source, day, stamp, songs }));
    }
    Ok(out)
}

fn switches(conn: &Connection, table: &str, kind: &str) -> Result<Vec<Switch>> {
    let sql = format!(
        "SELECT t.song_id, t.value, t.updated_at, t.updated_by
         FROM {table} t LEFT JOIN sync_known k ON k.kind = '{kind}' AND k.key = t.song_id
         WHERE k.key IS NULL OR k.at <> t.updated_at OR k.by <> t.updated_by ORDER BY t.song_id"
    );
    rows(conn, &sql, |r| Ok(Switch { song: r.get(0)?, on: r.get(1)?, stamp: Stamp { at: r.get(2)?, by: r.get(3)? } }))
}

fn lyrics(conn: &Connection, me: &str) -> Result<Vec<Record>> {
    // Words saved in place of removed ones, by a clock that is late.
    conn.execute(
        "UPDATE lyrics SET updated_at = k.at + 1, updated_by = ?1 FROM sync_known k
         WHERE k.kind = 'lyrics' AND k.key = lyrics.song_id AND (lyrics.updated_at, lyrics.updated_by) <= (k.at, k.by)
           AND (k.gone OR lyrics.updated_at <> k.at OR lyrics.updated_by <> k.by)",
        [me],
    )?;
    let mut out = rows(
        conn,
        "SELECT l.song_id, l.updated_at, l.updated_by, l.text, l.source, l.language, l.synced, l.user_edited
         FROM lyrics l LEFT JOIN sync_known k ON k.kind = 'lyrics' AND k.key = l.song_id
         WHERE k.key IS NULL OR k.gone OR k.at <> l.updated_at OR k.by <> l.updated_by ORDER BY l.song_id",
        |r| {
            let is = LyricsAre {
                text: r.get(3)?,
                source: r.get(4)?,
                language: r.get(5)?,
                synced: r.get(6)?,
                edited: r.get(7)?,
            };
            Ok(Record::Lyrics(Lyrics { song: r.get(0)?, stamp: Stamp { at: r.get(1)?, by: r.get(2)? }, is: Some(is) }))
        },
    )?;
    let gone = removed(conn, kind::LYRICS, "SELECT song_id FROM lyrics", me)?;
    out.extend(gone.into_iter().map(|(song, stamp)| Record::Lyrics(Lyrics { song, stamp, is: None })));
    Ok(out)
}

fn sounds(conn: &Connection) -> Result<Vec<Record>> {
    rows(
        conn,
        "SELECT f.song_id, f.version, f.energy, f.brightness, f.dynamics, f.analysed_at
         FROM track_features f LEFT JOIN sync_known k ON k.kind = 'sound' AND k.key = f.song_id
         WHERE k.key IS NULL OR k.at < f.version ORDER BY f.song_id",
        |r| {
            Ok(Record::Sound(Sound {
                song: r.get(0)?,
                version: r.get(1)?,
                energy: r.get(2)?,
                brightness: r.get(3)?,
                dynamics: r.get(4)?,
                at: r.get(5)?,
            }))
        },
    )
}

// ----- one identity, two devices -----------------------------------------------------------------

/// Whether this library and the storage disagree about who did what: an event has another's name
/// here, or another name there. Its database came back from an older copy, or was copied to a second
/// device.
pub(crate) fn collides(conn: &Connection, records: &[Record]) -> Result<bool> {
    if !records.iter().any(|r| matches!(r, Record::Play(_) | Record::Duel(_))) {
        return Ok(false);
    }
    let own: Vec<Record> = plays(conn)?.into_iter().chain(duels(conn)?).collect();
    let (mut events, mut names) = (HashMap::new(), HashMap::new());
    // Plays and duels are numbered apart: a device has a first of each.
    for (event, name) in own.iter().filter_map(event_of) {
        events.insert((std::mem::discriminant(&event), name), event);
        names.insert(event, name);
    }
    Ok(records.iter().filter_map(event_of).any(|(event, name)| {
        events.get(&(std::mem::discriminant(&event), name)).is_some_and(|mine| *mine != event)
            || names.get(&event).is_some_and(|mine| *mine != name)
    }))
}

/// A play or a duel by what makes it that one, and its name.
fn event_of(record: &Record) -> Option<(Event<'_>, &str)> {
    match record {
        Record::Play(p) => Some((Event::Play(&p.song, p.start, p.end, p.heard), &p.id)),
        Record::Duel(d) => Some((Event::Duel(d.at, &d.a, &d.b), d.id.as_ref()?)),
        _ => None,
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Event<'a> {
    Play(&'a str, i64, i64, i64),
    Duel(i64, &'a str, &'a str),
}

/// Goes on as a new device: the old name stays with what the storage has from it, and what only this
/// library has is numbered anew under `new`.
pub(crate) fn become_new_device(conn: &Connection, new: &str, records: &[Record]) -> Result<()> {
    // What the storage has under any name comes from there under that name.
    let told: HashSet<Event> = records.iter().filter_map(event_of).map(|(event, _)| event).collect();
    conn.pragma_update(None, "defer_foreign_keys", "ON")?;
    let own = plays(conn)?;
    let (mut n, mut is_less) = (0, false);
    for (event, name) in own.iter().filter_map(event_of) {
        if told.contains(&event) {
            conn.execute("DELETE FROM play_details WHERE event_id = ?1", [name])?;
            conn.execute("DELETE FROM play_events WHERE event_id = ?1", [name])?;
            is_less = true;
            continue;
        }
        n += 1;
        let now = format!("{new}:{n}");
        conn.execute(
            "UPDATE play_events SET event_id = ?2, device_id = ?3, seq = ?4 WHERE event_id = ?1",
            params![name, now, new, n],
        )?;
        conn.execute("UPDATE play_details SET event_id = ?2 WHERE event_id = ?1", [name, &now])?;
    }
    if is_less {
        crate::plays::rebuild_in(conn)?;
    }
    let own = duels(conn)?;
    let mut n = 0;
    for (event, name) in own.iter().filter_map(event_of) {
        if told.contains(&event) {
            conn.execute("DELETE FROM duels WHERE duel_id = ?1", [name])?;
            continue;
        }
        n += 1;
        conn.execute(
            "UPDATE duels SET duel_id = ?2, device_id = ?3 WHERE duel_id = ?1",
            params![name, format!("{new}:{n}"), new],
        )?;
    }
    // Rounds have names nobody else can have, and stay as they are.
    conn.execute("UPDATE meta SET value = ?1 WHERE key = 'device_id'", [new])?;
    Ok(())
}

/// The files whose pieces this device has put into the storage, and those it deleted everywhere.
fn music(conn: &Connection) -> Result<Vec<Record>> {
    let found = rows(
        conn,
        "SELECT m.* FROM (SELECT song_id, updated_at, updated_by, path, recipe, 0 AS is_gone, 0 AS is_over FROM sync_music
                          UNION ALL SELECT song_id, updated_at, updated_by, path, recipe, 1, is_over FROM sync_bin) m
           LEFT JOIN sync_known k ON k.kind = 'file' AND k.key = m.song_id
         WHERE k.key IS NULL OR k.at <> m.updated_at OR k.by <> m.updated_by ORDER BY m.song_id",
        |r| {
            let file = File { song: r.get(0)?, stamp: Stamp { at: r.get(1)?, by: r.get(2)? }, is: None, bin: None, over: r.get(6)? };
            Ok((file, r.get(3)?, r.get::<_, Option<String>>(4)?, r.get::<_, bool>(5)?))
        },
    )?;
    let whole = |(mut file, path, recipe, is_gone): (File, String, Option<String>, bool)| {
        let is = recipe.map(|recipe| Ok::<_, crate::Error>(FileIs { path, recipe: serde_json::from_str(&recipe)? }));
        *(if is_gone { &mut file.bin } else { &mut file.is }) = is.transpose()?;
        Ok(Record::File(file))
    };
    found.into_iter().map(whole).collect()
}

/// The songs whose files have come to this device or gone from it. One went when a scan missed it and
/// not when the next sync says so: a wish made in between asks for it again.
fn haves(conn: &Connection, me: &str) -> Result<Vec<Record>> {
    let now = now_ms();
    let mut found = conn.prepare(
        "SELECT v.song_id, 1, k.at, NULL FROM (SELECT DISTINCT song_id FROM track_variants WHERE present = 1) v
           LEFT JOIN sync_known k ON k.kind = 'have' AND k.key = v.song_id || '/' || ?1
         WHERE k.key IS NULL OR k.gone
         UNION ALL
         SELECT t.song_id, 0, k.at, (SELECT MAX(l.missing_since) FROM track_variants v JOIN locations l USING (variant_id)
                                     WHERE v.song_id = t.song_id) FROM tracks t
           JOIN sync_known k ON k.kind = 'have' AND k.key = t.song_id || '/' || ?1
         WHERE NOT k.gone AND NOT EXISTS (SELECT 1 FROM track_variants v WHERE v.song_id = t.song_id AND v.present = 1)
         ORDER BY 1",
    )?;
    let found = found.query_map([me], |r| {
        let seen = r.get::<_, Option<i64>>(3)?.unwrap_or(now);
        let at = r.get::<_, Option<i64>>(2)?.map_or(seen, |at| seen.max(at + 1));
        Ok(Record::Have(Have { song: r.get(0)?, on: r.get(1)?, stamp: Stamp { at, by: me.to_owned() } }))
    })?;
    Ok(found.collect::<rusqlite::Result<_>>()?)
}

// ----- into the library --------------------------------------------------------------------------

/// What came in, by [`kind`].
pub(crate) type Counts = HashMap<&'static str, usize>;

/// Takes records from the storage. What the library changed itself and has not sent yet is weighed
/// against them; the later one of the two is right.
pub(crate) fn take_in(
    conn: &Connection,
    mut records: Vec<Record>,
    me: &str,
    devices: &HashSet<String>,
) -> Result<Counts> {
    records.sort_by_cached_key(|r| (r.order(), r.stamp()));
    let mut counts = Counts::new();
    let mut names = Names::read(conn)?;
    // A device that syncs tells its plays itself.
    let mut days_changed = false;
    for source in rows(conn, "SELECT DISTINCT source_id FROM legacy_daily", |r| r.get::<_, String>(0))? {
        if devices.contains(&source) {
            conn.execute("DELETE FROM legacy_daily WHERE source_id = ?1", [&source])?;
            days_changed = true;
        }
    }
    let mut heard_anew = false;
    let mut is_told = false;
    for record in &records {
        if !is_told && record.order() > Lost::ORDER {
            is_told = true;
            days_changed |= find_named(conn, &mut names)?;
        }
        let (kind, key) = record.key();
        let had = known(conn, kind, &key)?;
        let is_old = had.as_ref().is_some_and(|k| match record {
            Record::Version(v) if k.gone || v.is.is_none() => k.gone,
            _ => k.stamp >= record.stamp(),
        });
        if is_old {
            continue;
        }
        let is_new = match record {
            Record::Song(s) => take_song(conn, s)?,
            Record::Lost(l) => take_lost(conn, l, &mut names)?,
            Record::Found { lost, song } => {
                days_changed = true;
                take_found(conn, lost, song, &mut names)?
            }
            Record::Version(v) => take_version(conn, v, had.as_ref(), &mut names)?,
            Record::Play(p) => {
                let is_new = take_play(conn, p, &names)?;
                heard_anew |= is_new;
                is_new
            }
            Record::Duel(d) => take_duel(conn, d, me)?,
            Record::Guess(g) => {
                let is_new = take_guess(conn, g)?;
                heard_anew |= is_new;
                is_new
            }
            Record::Day(d) if devices.contains(&d.source) => false,
            Record::Day(d) => {
                days_changed = true;
                let is_taken = take_day(conn, d, &names)?;
                if !is_taken {
                    know(conn, record)?;
                    // This library knows more of that day: it is sent again.
                    conn.prepare_cached("UPDATE sync_known SET mark = '' WHERE kind = 'day' AND key = ?1")?
                        .execute([&key])?;
                    continue;
                }
                true
            }
            Record::Heart(s) => take_switch(conn, "favorites", s, had.as_ref())?,
            Record::Hidden(s) => take_switch(conn, "blacklist_songs", s, had.as_ref())?,
            Record::Lyrics(l) => take_lyrics(conn, l, had.as_ref(), me)?,
            Record::Sound(s) => take_sound(conn, s)?,
            Record::File(f) => take_file(conn, f, had.as_ref(), me)?,
            // `sync_known` is where it is kept.
            Record::Have(_) => false,
        };
        know(conn, record)?;
        if is_new {
            *counts.entry(kind).or_default() += 1;
        }
    }
    if days_changed {
        crate::plays::recompute_legacy_plays(conn)?;
        crate::plays::rebuild_song_totals(conn)?;
    }
    if heard_anew {
        crate::signals::rebuild_in(conn)?;
    }
    Ok(counts)
}

fn take_song(conn: &Connection, s: &Song) -> Result<bool> {
    let is_new = conn
        .prepare_cached(
            "INSERT INTO tracks (song_id, codec, sample_rate, bit_depth, channels, duration_ms, bitrate, first_seen_at, last_seen_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9) ON CONFLICT(song_id) DO NOTHING",
        )?
        .execute(params![s.id, s.codec, s.rate, s.bits, s.channels, s.ms, s.bitrate, s.first, s.last])?
        > 0;
    let Some(tags) = &s.tags else { return Ok(is_new) };
    let has = conn
        .prepare_cached("SELECT 1 FROM track_variants WHERE song_id = ?1 AND tag_signature = ?2")?
        .exists([&s.id, &tags.signature])?;
    // A library with the file reads its tags from there.
    let has_file =
        conn.prepare_cached("SELECT 1 FROM track_variants WHERE song_id = ?1 AND present = 1")?.exists([&s.id])?;
    if !has && !has_file {
        let narrow = |n: Option<i64>| n.and_then(|n| u32::try_from(n).ok());
        let read = crate::tags::TrackTags {
            title: tags.title.clone(),
            artists: tags.artists.clone(),
            album_artists: tags.album_artists.clone(),
            album: tags.album.clone(),
            genres: tags.genres.clone(),
            composer: None,
            year: tags.year,
            track_no: narrow(tags.track),
            disc_no: narrow(tags.disc),
            duration_ms: 0,
            sample_rate: None,
            bit_depth: None,
            channels: None,
            bitrate_kbps: None,
            cover: None,
        };
        let variant = crate::scan::insert_variant(conn, &s.id, &tags.signature, &read, None, s.last)?;
        conn.execute("UPDATE track_variants SET present = 0 WHERE variant_id = ?1", [variant])?;
    }
    Ok(is_new)
}

fn take_lost(conn: &Connection, l: &Lost, names: &mut Names) -> Result<bool> {
    let Some((source, old)) = l.id.split_once(':').filter(|_| !names.lost_id.contains_key(&l.id)) else {
        return Ok(false);
    };
    conn.execute(
        "INSERT INTO pending_tracks (source, old_song_id, file_name, title, artists, duration_ms) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        params![source, old, l.file, l.title, l.artists, l.ms],
    )?;
    let id = conn.last_insert_rowid();
    names.lost_name.insert(id, (l.id.clone(), None));
    names.lost_id.insert(l.id.clone(), (id, None));
    Ok(true)
}

/// A stats export names songs by the id they have in the library it came from: once that song is
/// known here too, nothing has to be guessed.
fn find_named(conn: &Connection, names: &mut Names) -> Result<bool> {
    let found = rows(
        conn,
        "SELECT p.pending_id, t.song_id FROM pending_tracks p JOIN tracks t ON t.song_id = p.old_song_id
         WHERE p.resolved_to IS NULL ORDER BY p.pending_id",
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;
    if !found.is_empty() {
        crate::import::attach(conn, &found)?;
        *names = Names::read(conn)?;
    }
    Ok(!found.is_empty())
}

fn take_found(conn: &Connection, lost: &str, song: &str, names: &mut Names) -> Result<bool> {
    // One found here already stays what it was found to be.
    let Some((id, found @ None)) = names.lost_id.get_mut(lost) else { return Ok(false) };
    crate::import::attach(conn, &[(*id, song.to_owned())])?;
    *found = Some(song.to_owned());
    names.lost_name.insert(*id, (lost.to_owned(), Some(song.to_owned())));
    Ok(true)
}

/// Whether a state from the storage gives way to one this library has and never sent.
fn mine_is_later(mine: &Stamp, had: Option<&Known>, theirs: &Stamp) -> bool {
    let is_unsent = had.is_none_or(|k| k.gone || k.stamp != *mine);
    is_unsent && mine > theirs
}

fn take_version(conn: &Connection, v: &Version, had: Option<&Known>, names: &mut Names) -> Result<bool> {
    let Some(is) = &v.is else {
        let Some(id) = names.version_id.remove(&v.id) else { return Ok(false) };
        names.version_uid.remove(&id);
        crate::versions::remove_in(conn, id)?;
        return Ok(true);
    };
    let mine: Option<Stamp> = conn
        .prepare_cached("SELECT updated_at, updated_by FROM song_versions WHERE uid = ?1")?
        .query_row([&v.id], |r| Ok(Stamp { at: r.get(0)?, by: r.get(1)? }))
        .optional()?;
    // One the storage had and this library has not was removed here.
    if mine.as_ref().map_or(had.is_some(), |mine| mine_is_later(mine, had, &v.stamp)) {
        return Ok(false);
    }
    conn.execute(
        "INSERT INTO song_versions (uid, song_id, name, semitones, keep_pitch, reverb, size, created_at, updated_at, updated_by)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)
         ON CONFLICT(uid) DO UPDATE SET name = excluded.name, semitones = excluded.semitones,
           keep_pitch = excluded.keep_pitch, reverb = excluded.reverb, size = excluded.size,
           updated_at = excluded.updated_at, updated_by = excluded.updated_by",
        params![
            v.id,
            is.song,
            is.name,
            is.semitones,
            is.keep_pitch,
            is.reverb,
            crate::versions::size_of(&is.size),
            is.created,
            v.stamp.at,
            v.stamp.by
        ],
    )?;
    let id = conn.query_row("SELECT version_id FROM song_versions WHERE uid = ?1", [&v.id], |r| r.get(0))?;
    names.version_uid.insert(id, v.id.clone());
    names.version_id.insert(v.id.clone(), id);
    Ok(true)
}

fn take_play(conn: &Connection, p: &Play, names: &Names) -> Result<bool> {
    let Some((device, seq)) = p.id.rsplit_once(':').and_then(|(d, n)| Some((d, n.parse::<i64>().ok()?))) else {
        return Ok(false);
    };
    let is_new = conn
        .prepare_cached(
            "INSERT INTO play_events (event_id, device_id, seq, song_id, started_at, ended_at, utc_offset_min, heard_ms,
               duration_ms, max_position_ms, end_reason, source_kind, source_id, seeks)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14) ON CONFLICT(event_id) DO NOTHING",
        )?
        .execute(params![
            p.id, device, seq, p.song, p.start, p.end, p.zone, p.heard, p.ms, p.furthest, p.ended, p.from, p.from_id,
            p.hot
        ])?
        > 0;
    let version = p.version.as_ref().and_then(|uid| names.version_id.get(uid));
    if !is_new {
        // The version was removed here, and is there again.
        conn.prepare_cached("UPDATE play_details SET version_id = ?2 WHERE event_id = ?1 AND version_id IS NULL")?
            .execute(params![p.id, version])?;
        return Ok(false);
    }
    if let Some(began) = &p.began {
        conn.prepare_cached(
            "INSERT INTO play_details (event_id, start_reason, seeks, version_id) VALUES (?1, ?2, ?3, ?4)",
        )?
        .execute(params![p.id, began, p.seeks, version])?;
    }
    crate::plays::roll_up(conn, &p.song, (p.start, p.end, p.zone), p.heard, p.ms, p.furthest, &p.ended)?;
    Ok(true)
}

fn take_duel(conn: &Connection, d: &Duel, me: &str) -> Result<bool> {
    let same = "at = ?1 AND song_a = ?2 AND song_b = ?3 AND (outcome = 'skip') = (?4 = 'skip')";
    let (id, device, imported) = match &d.id {
        Some(id) => {
            // The duel itself, in place of a copy a stats export had brought.
            conn.prepare_cached(&format!("DELETE FROM duels WHERE imported = 1 AND {same}"))?
                .execute(params![d.at, d.a, d.b, d.outcome])?;
            (id.clone(), id.rsplit_once(':').map_or(me, |(device, _)| device).to_owned(), false)
        }
        None => {
            let has = conn
                .prepare_cached(&format!("SELECT 1 FROM duels WHERE {same}"))?
                .exists(params![d.at, d.a, d.b, d.outcome])?;
            if has {
                return Ok(false);
            }
            (format!("import:{}", d.name()), me.to_owned(), true)
        }
    };
    Ok(conn
        .prepare_cached(
            "INSERT INTO duels (duel_id, device_id, at, song_a, song_b, outcome, skip_reason, imported, delta_a, delta_b)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10) ON CONFLICT(duel_id) DO NOTHING",
        )?
        .execute(params![id, device, d.at, d.a, d.b, d.outcome, d.skipped, imported, d.moved_a, d.moved_b])?
        > 0)
}

fn take_guess(conn: &Connection, g: &Guess) -> Result<bool> {
    Ok(conn
        .prepare_cached(
            "INSERT INTO guessr_rounds (round_id, device_id, song_id, at, attempts, gave_up, pool_kind)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7) ON CONFLICT(round_id) DO NOTHING",
        )?
        .execute(params![g.id, g.device, g.song, g.at, g.attempts, g.gave_up, g.pool])?
        > 0)
}

/// One of the two days, never both: two imports of one install are one history, though its songs may
/// go by different names in them. The fuller one is right, and of two alike the one with more songs
/// found. Answers whether the storage's was taken.
fn take_day(conn: &Connection, d: &Day, names: &Names) -> Result<bool> {
    let song_of = |c: &Counted| match (&c.song, c.lost.as_ref().and_then(|l| names.lost_id.get(l))) {
        (Some(song), _) | (None, Some((_, Some(song)))) => Some((Some(song.clone()), None)),
        (None, Some((pending, None))) => Some((None, Some(*pending))),
        (None, None) => None,
    };
    let sum = |f: fn(&Counted) -> i64| d.songs.iter().map(f).sum::<i64>();
    let found = d.songs.iter().filter(|c| matches!(song_of(c), Some((Some(_), _)))).map(|c| c.listens).sum::<i64>();
    let theirs = (sum(|c| c.listens), sum(|c| c.full), sum(|c| c.skips), found);
    let mine = conn.query_row(
        "SELECT ifnull(sum(l), 0), ifnull(sum(f), 0), ifnull(sum(s), 0), ifnull(sum(l) FILTER (WHERE song_id IS NOT NULL), 0)
         FROM legacy_daily WHERE source_id = ?1 AND day = ?2",
        [&d.source, &d.day],
        |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?, r.get::<_, i64>(2)?, r.get::<_, i64>(3)?)),
    )?;
    if mine > theirs {
        return Ok(false);
    }
    conn.execute("DELETE FROM legacy_daily WHERE source_id = ?1 AND day = ?2", [&d.source, &d.day])?;
    let mut insert = conn.prepare_cached(
        "INSERT INTO legacy_daily (source_id, song_id, pending_id, day, l, f, s, hours) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
         ON CONFLICT(source_id, day, ifnull(song_id, ''), ifnull(pending_id, 0)) DO UPDATE SET
           l = l + excluded.l, f = f + excluded.f, s = s + excluded.s, hours = coalesce(hours, excluded.hours)",
    )?;
    for c in &d.songs {
        if let Some((song, pending)) = song_of(c) {
            insert.execute(params![d.source, song, pending, d.day, c.listens, c.full, c.skips, c.hours])?;
        }
    }
    Ok(true)
}

fn take_switch(conn: &Connection, table: &str, s: &Switch, had: Option<&Known>) -> Result<bool> {
    let mine: Option<(bool, Stamp)> = conn
        .prepare_cached(&format!("SELECT value, updated_at, updated_by FROM {table} WHERE song_id = ?1"))?
        .query_row([&s.song], |r| Ok((r.get(0)?, Stamp { at: r.get(1)?, by: r.get(2)? })))
        .optional()?;
    if mine.as_ref().is_some_and(|(_, mine)| mine_is_later(mine, had, &s.stamp)) {
        return Ok(false);
    }
    conn.prepare_cached(&format!(
        "INSERT INTO {table} (song_id, value, updated_at, updated_by) VALUES (?1, ?2, ?3, ?4)
         ON CONFLICT(song_id) DO UPDATE SET value = excluded.value, updated_at = excluded.updated_at, updated_by = excluded.updated_by"
    ))?
    .execute(params![s.song, s.on, s.stamp.at, s.stamp.by])?;
    Ok(mine.map_or(s.on, |(on, _)| on != s.on))
}

fn take_lyrics(conn: &Connection, l: &Lyrics, had: Option<&Known>, me: &str) -> Result<bool> {
    let mine: Option<(bool, Stamp)> = conn
        .prepare_cached("SELECT user_edited, updated_at, updated_by FROM lyrics WHERE song_id = ?1")?
        .query_row([&l.song], |r| Ok((r.get(0)?, Stamp { at: r.get(1)?, by: r.get(2)? })))
        .optional()?;
    let mut stamp = l.stamp.clone();
    if let Some((edited, mine)) = &mine
        && had.is_none_or(|k| k.gone || k.stamp != *mine)
    {
        // Both have new words. What the user wrote is right whenever it was written: it gets a
        // stamp later than what was found, so that every device sees it so.
        let after = |other: &Stamp| Stamp { at: other.at + 1, by: me.to_owned() };
        match (*edited, l.is.as_ref().map(|is| is.edited)) {
            (true, Some(false)) => {
                if *mine <= l.stamp {
                    let now = after(&l.stamp);
                    conn.execute(
                        "UPDATE lyrics SET updated_at = ?2, updated_by = ?3 WHERE song_id = ?1",
                        params![l.song, now.at, now.by],
                    )?;
                }
                return Ok(false);
            }
            (false, Some(true)) if *mine > l.stamp => stamp = after(mine),
            _ if *mine > l.stamp => return Ok(false),
            _ => {}
        }
    }
    let Some(is) = &l.is else {
        return Ok(conn.execute("DELETE FROM lyrics WHERE song_id = ?1", [&l.song])? > 0);
    };
    conn.prepare_cached(
        "INSERT INTO lyrics (song_id, text, synced, source, language, user_edited, updated_at, updated_by)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
         ON CONFLICT(song_id) DO UPDATE SET text = excluded.text, synced = excluded.synced, source = excluded.source,
           language = excluded.language, user_edited = excluded.user_edited, updated_at = excluded.updated_at,
           updated_by = excluded.updated_by",
    )?
    .execute(params![l.song, is.text, is.synced, is.source, is.language, is.edited, stamp.at, stamp.by])?;
    Ok(true)
}

fn take_sound(conn: &Connection, s: &Sound) -> Result<bool> {
    Ok(conn
        .prepare_cached(
            "INSERT INTO track_features (song_id, version, energy, brightness, dynamics, analysed_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)
             ON CONFLICT(song_id) DO UPDATE SET version = excluded.version, energy = excluded.energy,
               brightness = excluded.brightness, dynamics = excluded.dynamics, analysed_at = excluded.analysed_at
             WHERE excluded.version > version",
        )?
        .execute(params![s.song, s.version, s.energy, s.brightness, s.dynamics, s.at])?
        > 0)
}

fn take_file(conn: &Connection, f: &File, had: Option<&Known>, me: &str) -> Result<bool> {
    let mine: Option<Stamp> = conn
        .prepare_cached(
            "SELECT updated_at, updated_by FROM sync_music WHERE song_id = ?1
             UNION ALL SELECT updated_at, updated_by FROM sync_bin WHERE song_id = ?1",
        )?
        .query_row([&f.song], |r| Ok(Stamp { at: r.get(0)?, by: r.get(1)? }))
        .optional()?;
    if mine.as_ref().is_some_and(|mine| mine_is_later(mine, had, &f.stamp)) {
        return Ok(false);
    }
    match &f.is {
        Some(is) => super::music::keep(conn, &f.song, is, &f.stamp)?,
        None => super::music::keep_deleted(conn, f, me)?,
    }
    Ok(true)
}
