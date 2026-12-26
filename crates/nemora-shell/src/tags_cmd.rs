//! The tag editor: tags read from the file, edits written back. The audio is never touched, so a
//! song keeps its id and statistics through any edit; lyrics go into the library, not the file.

use std::path::Path;

use nemora_core::library::{self, SongRow};
use nemora_core::tags::{TagEdit, read_details, read_tags, write_tags, write_tags_without_pictures};
use serde::Serialize;
use serde_json::{Value, json};

use crate::app::App;
use crate::commands::{Res, albums_of, artists_of, fail, genres_of, notify, rows_for, view};

/// The file of a known song (view id), or the path itself for a file outside the library.
fn resolve(app: &App, id_or_path: &str, known: bool) -> Res<(String, Option<SongRow>)> {
    if !known {
        let path = crate::view::local_path_from_asset_url(id_or_path).unwrap_or_else(|| id_or_path.to_owned());
        return Ok((path, None));
    }
    let row = rows_for(&app.read(), &[id_or_path.to_owned()]).map_err(fail)?.into_iter().next();
    let row = row.ok_or("SONG_NOT_FOUND")?;
    let path = row.path.clone().ok_or("SONG_NOT_FOUND")?;
    Ok((path, Some(row)))
}

fn names(list: &[String]) -> Vec<Value> {
    list.iter().map(|n| json!({ "artistId": n, "name": n })).collect()
}

struct Entries {
    artists: Vec<Value>,
    album_artists: Vec<Value>,
    album: Option<Value>,
    genres: Vec<Value>,
}

/// The artists, album and genres of a library song as the editor shows them, with their artwork
/// and the album's size, as 1.x took them from its library. Names the library does not know stay
/// plain names.
fn library_entries(app: &App, tags: &nemora_core::tags::TrackTags) -> Res<Entries> {
    let db = app.read();
    let v = view(app);
    let people = |list: &[String]| -> Res<Vec<Value>> {
        let known = artists_of(&db, &v, list, None, 0).map_err(fail)?;
        Ok(list
            .iter()
            .map(|name| match known.iter().find(|a| a["name"] == name.as_str()) {
                Some(a) => {
                    json!({ "artistId": a["artistId"], "name": name, "artworkPath": a["artworkPaths"]["artworkPath"] })
                }
                None => json!({ "name": name }),
            })
            .collect())
    };
    let album = match &tags.album {
        Some(title) => {
            let found = albums_of(&db, &v, std::slice::from_ref(title), None).map_err(fail)?;
            Some(match found.into_iter().find(|a| a["title"] == title.as_str()) {
                Some(a) => json!({
                    "title": title,
                    "albumId": a["albumId"],
                    "noOfSongs": a["songs"].as_array().map_or(0, Vec::len),
                    "artists": a["artists"].as_array().map(|list| list.iter().map(|x| x["name"].clone()).collect::<Vec<_>>()),
                    "artworkPath": a["artworkPaths"]["artworkPath"],
                }),
                None => json!({ "title": title }),
            })
        }
        None => None,
    };
    let known_genres = genres_of(&db, &v, &tags.genres, None).map_err(fail)?;
    let genres = tags
        .genres
        .iter()
        .map(|name| match known_genres.iter().find(|g| g["name"] == name.as_str()) {
            Some(g) => {
                json!({ "genreId": g["genreId"], "name": name, "artworkPath": g["artworkPaths"]["artworkPath"] })
            }
            None => json!({ "name": name }),
        })
        .collect();
    Ok(Entries { artists: people(&tags.artists)?, album_artists: people(&tags.album_artists)?, album, genres })
}

/// 1.x `SongTags` for the editor.
/// What the song's page shows beyond the library's row (`nemora_core::tags::FileDetails`).
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct SongFileDetails {
    pub publisher: Option<String>,
    pub composer: Option<String>,
    pub copyright: Option<String>,
    pub isrc: Option<String>,
    pub bpm: Option<String>,
    pub disc_no: Option<u32>,
    pub sample_rate: Option<u32>,
    pub bit_depth: Option<u8>,
    pub channels: Option<u8>,
    pub bitrate_kbps: Option<u32>,
    pub size_bytes: f64,
}

/// Reads them from the file as the page opens; nothing is written or kept.
pub async fn song_file_details(path: String) -> Res<SongFileDetails> {
    let details =
        tokio::task::spawn_blocking(move || read_details(Path::new(&path))).await.map_err(fail)?.map_err(fail)?;
    Ok(SongFileDetails {
        publisher: details.publisher,
        composer: details.composer,
        copyright: details.copyright,
        isrc: details.isrc,
        bpm: details.bpm,
        disc_no: details.disc_no,
        sample_rate: details.sample_rate,
        bit_depth: details.bit_depth,
        channels: details.channels,
        bitrate_kbps: details.bitrate_kbps,
        size_bytes: details.size_bytes as f64,
    })
}

pub fn tags_get(app: &App, song_id_or_path: String, is_known_source: bool) -> Res<Value> {
    let (path, row) = resolve(app, &song_id_or_path, is_known_source)?;
    let tags = read_tags(Path::new(&path)).map_err(fail)?;
    let v = view(app);
    let stored = match &row {
        Some(r) => nemora_core::lyrics::stored(&app.read(), &r.song_id).map_err(fail)?.map(|(text, _)| text),
        None => None,
    };
    let (synced, unsynced) = match stored {
        Some(text) if nemora_core::lyrics::is_synced(&text) => (Some(text), None),
        Some(text) => (None, Some(text)),
        None => (None, None),
    };
    let artwork =
        row.as_ref().and_then(|r| r.cover_hash.as_deref()).map(|h| v.artwork(Some(h), "")["artworkPath"].clone());
    let Entries { artists, album_artists, album, genres } = match &row {
        Some(_) => library_entries(app, &tags)?,
        None => Entries {
            artists: names(&tags.artists),
            album_artists: names(&tags.album_artists),
            album: tags.album.as_ref().map(|a| json!({ "title": a })),
            genres: tags.genres.iter().map(|g| json!({ "name": g })).collect(),
        },
    };
    Ok(json!({
        "title": tags.title,
        "artists": artists,
        "albumArtists": album_artists,
        "album": album,
        "trackNumber": tags.track_no,
        "releasedYear": tags.year,
        "genres": genres,
        "composer": tags.composer,
        "synchronizedLyrics": synced,
        "unsynchronizedLyrics": unsynced,
        "artworkPath": artwork,
        "duration": tags.duration_ms as f64 / 1000.0,
    }))
}

fn list_of(value: &Value) -> Vec<String> {
    value
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|v| v["name"].as_str().map(|s| s.trim().to_owned()))
        .filter(|s| !s.is_empty())
        .collect()
}

/// The picture the editor names, when it is a new one: a file the user picked. The current cover
/// comes back as its own URL and is kept as it is.
fn new_cover(artwork_path: Option<&str>) -> Option<Vec<u8>> {
    let path = artwork_path.filter(|p| !p.is_empty())?;
    if path.starts_with("http://nemora.localhost/") || path.starts_with("http") || path.starts_with("data:") {
        return None;
    }
    std::fs::read(path).ok()
}

/// Writes the editor's tags into the file, keeps its lyrics in the library, rescans, and answers
/// with the song as the player shows it.
pub async fn tags_update(
    handle: impl crate::Events,
    app: &App,
    song_id_or_path: String,
    tags: Value,
    is_known_source: bool,
) -> Res<Value> {
    let (path, row) = resolve(app, &song_id_or_path, is_known_source)?;
    let edit = TagEdit {
        title: tags["title"].as_str().unwrap_or("").trim().to_owned(),
        artists: list_of(&tags["artists"]),
        album_artists: list_of(&tags["albumArtists"]),
        album: tags["album"]["title"].as_str().map(|a| a.trim().to_owned()).filter(|a| !a.is_empty()),
        genres: list_of(&tags["genres"]),
        year: tags["releasedYear"].as_i64(),
        track_no: tags["trackNumber"].as_u64().map(|n| n as u32),
        composer: tags["composer"].as_str().map(str::to_owned),
        cover: new_cover(tags["artworkPath"].as_str()),
    };
    if let Err(error) = write_tags(Path::new(&path), &edit) {
        return Ok(json!({ "success": false, "reason": error.to_string() }));
    }
    if let Some(row) = &row {
        let lyrics = tags["synchronizedLyrics"].as_str().or(tags["unsynchronizedLyrics"].as_str());
        if let Some(text) = lyrics.filter(|t| !t.trim().is_empty()) {
            let changed =
                nemora_core::lyrics::stored(&app.read(), &row.song_id).map_err(fail)?.is_none_or(|(s, _)| s != text);
            if changed {
                app.write(|db| nemora_core::lyrics::save(db, &row.song_id, text, "user")).map_err(fail)?;
            }
        }
    }
    settle(&handle, app)?;
    let updated = match &row {
        Some(r) => {
            let fresh = rows_for(&app.read(), std::slice::from_ref(&r.song_id)).map_err(fail)?.into_iter().next();
            fresh.map(|r| view(app).player_data(&r))
        }
        None => None,
    };
    Ok(json!({ "success": true, "updatedData": updated }))
}

/// The library after the tags of a song were written.
fn settle(handle: &impl crate::Events, app: &App) -> Res<()> {
    let report = app.scan().map_err(fail)?;
    crate::commands::report_partial_scan(handle, app, &report, false);
    notify(handle, &["songs/updatedSong", "songs", "artists", "albums", "genres", "songs/lyrics"]);
    Ok(())
}

/// What becomes of the lyrics the library keeps for a song as its tags are saved.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LyricsEdit {
    Keep,
    Save(String),
    Remove,
}

/// A song as the native window's tag editor saves it. Beside what the web view's one could do, the
/// pictures of the file can be taken out of it and the lyrics of the song forgotten.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SongEdit {
    pub tags: TagEdit,
    pub removes_pictures: bool,
    pub lyrics: LyricsEdit,
}

/// Writes the edit into the file at `path`, keeps the lyrics of its song in the library and rescans.
pub fn tags_save(handle: &impl crate::Events, app: &App, path: &Path, song_id: &str, edit: &SongEdit) -> Res<()> {
    let write = if edit.removes_pictures { write_tags_without_pictures } else { write_tags };
    write(path, &edit.tags).map_err(fail)?;
    match &edit.lyrics {
        LyricsEdit::Keep => {}
        LyricsEdit::Save(text) => {
            app.write(|db| nemora_core::lyrics::save(db, song_id, text, "user")).map_err(fail)?;
        }
        LyricsEdit::Remove => {
            app.write(|db| nemora_core::lyrics::remove(db, song_id)).map_err(fail)?;
        }
    }
    settle(handle, app)
}

/// Reads a file's tags again (after an outside edit) by rescanning; answers with the song.
pub async fn song_reparse(handle: impl crate::Events, app: &App, path: String) -> Res<Value> {
    let report = app.scan().map_err(fail)?;
    crate::commands::report_partial_scan(&handle, app, &report, false);
    notify(&handle, &["songs/updatedSong"]);
    let db = app.read();
    let Some(song) = library::song_at(&db, &path).map_err(fail)? else { return Ok(Value::Null) };
    let row = rows_for(&db, &[song]).map_err(fail)?.into_iter().next();
    Ok(row.map_or(Value::Null, |r| view(app).song_data(&r)))
}

/// Saves a cover to a file the user chose: the full-size picture from a song that carries it (the
/// store keeps thumbnails only), converted to the format the destination's extension names.
pub fn artwork_save(app: &App, source: String, destination: String) -> Res<()> {
    let local = crate::view::local_path_from_asset_url(&source).unwrap_or(source);
    let hash = Path::new(&local)
        .file_stem()
        .and_then(|s| s.to_str())
        .and_then(|s| s.split('-').next())
        .filter(|h| h.len() == 64 && h.bytes().all(|b| b.is_ascii_hexdigit()))
        .map(str::to_owned);
    let original = match hash {
        Some(hash) => library::file_with_cover(&app.read(), &hash)
            .map_err(fail)?
            .and_then(|song| read_tags(Path::new(&song)).ok()?.cover.map(|c| c.data)),
        None => None,
    };
    let bytes = match original {
        Some(bytes) => bytes,
        None => std::fs::read(&local).map_err(fail)?,
    };
    let format = image::ImageFormat::from_path(&destination).ok();
    let same = format.is_some_and(|f| image::guess_format(&bytes).ok() == Some(f));
    match format {
        Some(format) if !same => {
            let picture = image::load_from_memory(&bytes).map_err(fail)?;
            picture.save_with_format(&destination, format).map_err(fail)
        }
        _ => std::fs::write(&destination, bytes).map_err(fail),
    }
}

// ----- artist suggestions ---------------------------------------------------------------------

/// A file's current tags as an edit that changes nothing yet.
fn current_edit(path: &str) -> nemora_core::Result<TagEdit> {
    let t = read_tags(Path::new(path))?;
    Ok(TagEdit {
        title: t.title,
        artists: t.artists,
        album_artists: t.album_artists,
        album: t.album,
        genres: t.genres,
        year: t.year,
        track_no: t.track_no,
        composer: t.composer,
        cover: None,
    })
}

/// The files of every song credited to one of `names` (as artist or album artist).
fn files_of_artists(app: &App, names: &[String]) -> Res<Vec<String>> {
    let db = app.read();
    let members = library::members(&db, library::Group::Artist).map_err(fail)?;
    let variants: std::collections::HashSet<i64> =
        names.iter().flat_map(|n| members.get(n).into_iter().flatten().map(|m| m.variant_id)).collect();
    Ok(library::files(&db)
        .map_err(fail)?
        .into_iter()
        .filter(|f| variants.contains(&f.variant_id))
        .map(|f| f.path)
        .collect())
}

/// Applies `change` to the tags of every file, rescans and tells the view.
fn rewrite(handle: &impl crate::Events, app: &App, files: &[String], change: impl Fn(&mut TagEdit)) -> Res<Value> {
    match write_all(files, change)? {
        Some(failed) => Ok(failed),
        None => rescan(handle, app),
    }
}

/// Applies `change` to the tags of every file. The answer for the view if one cannot be written: the
/// rest are left as they are.
fn write_all(files: &[String], change: impl Fn(&mut TagEdit)) -> Res<Option<Value>> {
    for path in files {
        let mut edit = current_edit(path).map_err(fail)?;
        change(&mut edit);
        if let Err(error) = write_tags(Path::new(path), &edit) {
            return Ok(Some(json!({ "success": false, "reason": error.to_string() })));
        }
    }
    Ok(None)
}

/// Puts the artists `to` in the place of `from`, in the files of their songs and among the hearts.
fn replace_artists(handle: &impl crate::Events, app: &App, from: &[String], to: &[String]) -> Res<Value> {
    let files = files_of_artists(app, from)?;
    let failed = write_all(&files, |edit| {
        replace_names(&mut edit.artists, from, to);
        replace_names(&mut edit.album_artists, from, to);
    })?;
    if let Some(failed) = failed {
        return Ok(failed);
    }
    app.write(|db| crate::commands::pass_on_hearts(db, from, to)).map_err(fail)?;
    rescan(handle, app)
}

fn rescan(handle: &impl crate::Events, app: &App) -> Res<Value> {
    let report = app.scan().map_err(fail)?;
    crate::commands::report_partial_scan(handle, app, &report, false);
    notify(handle, &["songs/updatedSong", "songs", "artists", "albums"]);
    Ok(json!({ "success": true }))
}

/// Replaces `from` names with `to` names in a list, keeping order and dropping repeats.
pub(crate) fn replace_names(list: &mut Vec<String>, from: &[String], to: &[String]) {
    let mut out: Vec<String> = Vec::new();
    for name in list.drain(..) {
        let replacement: Vec<String> = if from.contains(&name) { to.to_vec() } else { vec![name] };
        for n in replacement {
            if !out.contains(&n) {
                out.push(n);
            }
        }
    }
    *list = out;
}

/// Artists whose names differ only in case, accents or spacing.
pub fn artist_duplicates(app: &App, artist_name: String) -> Res<Vec<Value>> {
    let db = app.read();
    let names = library::spellings(&db, &artist_name).map_err(fail)?;
    crate::commands::artists_of(&db, &view(app), &names, None, 0).map_err(fail)
}

/// Merges duplicate artists into the chosen spelling, in the files of their songs.
pub fn artist_resolve_duplicates(
    handle: impl crate::Events,
    app: &App,
    selected_artist_id: String,
    duplicate_ids: Vec<String>,
) -> Res<Value> {
    let duplicates: Vec<String> = duplicate_ids.into_iter().filter(|d| *d != selected_artist_id).collect();
    replace_artists(&handle, app, &duplicates, &[selected_artist_id])
}

/// Splits one artist credit ("A & B") into separate artists, in the files of its songs.
pub fn artist_resolve_separate(
    handle: impl crate::Events,
    app: &App,
    separate_artist_id: String,
    separate_artist_names: Vec<String>,
) -> Res<Value> {
    let to: Vec<String> = separate_artist_names.iter().map(|n| n.trim().to_owned()).filter(|n| !n.is_empty()).collect();
    replace_artists(&handle, app, &[separate_artist_id], &to)
}

/// Adds the artists named in a "feat." credit to a song, optionally taking the credit out of the
/// title (1.x's pattern).
pub fn artist_resolve_featuring(
    handle: impl crate::Events,
    app: &App,
    song_id: String,
    feat_artist_names: Vec<String>,
    remove_feat_info_in_title: Option<bool>,
) -> Res<Value> {
    let (path, _) = resolve(app, &song_id, true)?;
    let names: Vec<String> = feat_artist_names.iter().map(|n| n.trim().to_owned()).filter(|n| !n.is_empty()).collect();
    if names.is_empty() {
        return Err("At least one featuring artist is required.".into());
    }
    let feat = regex::Regex::new(r"(?i)\s*\(?\s*feat\.?\s+[^)]+\)?").expect("a valid pattern");
    let strip = remove_feat_info_in_title.unwrap_or(false);
    rewrite(&handle, app, &[path], |edit| {
        for name in &names {
            if !edit.artists.contains(name) {
                edit.artists.push(name.clone());
            }
        }
        if strip {
            edit.title = feat.replace_all(&edit.title, "").trim().to_owned();
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn replaced_names_keep_their_place_once() {
        let mut list = vec!["A & B".to_owned(), "C".to_owned(), "A".to_owned()];
        replace_names(&mut list, &["A & B".to_owned()], &["A".to_owned(), "B".to_owned()]);
        assert_eq!(list, ["A", "B", "C"]);
    }
}
