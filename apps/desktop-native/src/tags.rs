//! What a song's file says of it, as the tag editor edits it, and what the internet knows of it.

use std::path::{Path, PathBuf};

use nemora_app::net::{MetadataCache, NetClient, SongMetadataResult, search_song_metadata_results_in_internet_with_tz};
use nemora_core::covers::cover_hash;
use nemora_core::lyrics;
use nemora_core::tags::{EDITABLE, TagEdit, read_tags};
use nemora_shell::Host;
use nemora_shell::commands::rows_for;
use nemora_shell::native::Native;
use nemora_shell::tags_cmd::{LyricsEdit, SongEdit, tags_save};

use crate::online::Online;
use crate::selection::Kind;
use crate::shelf::Reader;
use crate::things::{self, CARD_THUMB, Thing};

/// The picture of the song.
#[derive(Debug, Clone, Default, PartialEq)]
pub enum Picture {
    /// The one in the file.
    #[default]
    Own,
    Removed,
    File(PathBuf),
    Online(Online),
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Tags {
    pub title: String,
    pub artists: Vec<Thing>,
    pub album_artists: Vec<Thing>,
    pub album: Option<Thing>,
    pub genres: Vec<Thing>,
    pub year: Option<i64>,
    pub track: Option<u32>,
    pub composer: String,
    pub synced: String,
    pub unsynced: String,
    pub picture: Picture,
}

pub fn names(things: &[Thing]) -> Vec<String> {
    things.iter().map(|thing| thing.title.to_string()).collect()
}

impl Tags {
    /// What differs from `before`, by the view's words for it.
    pub fn changed(&self, before: &Self) -> Vec<&'static str> {
        let album = |tags: &Self| tags.album.as_ref().map(|album| album.title.clone());
        let changes = [
            (self.title != before.title, "songTagsEditingPage.songName"),
            (self.year != before.year, "common.releasedYear"),
            (names(&self.artists) != names(&before.artists), "songTagsEditingPage.songArtists"),
            (names(&self.album_artists) != names(&before.album_artists), "common.albumArtists"),
            (album(self) != album(before), "songTagsEditingPage.albumName"),
            (names(&self.genres) != names(&before.genres), "common.genre_other"),
            (self.composer != before.composer, "songTagsEditingPage.composer"),
            (self.track != before.track, "common.albumTrackNo"),
            (self.synced != before.synced, "common.syncedLyrics"),
            (self.unsynced != before.unsynced, "common.unsyncedLyrics"),
            (self.picture != before.picture, "common.artwork"),
        ];
        changes.into_iter().filter_map(|(is_changed, name)| is_changed.then_some(name)).collect()
    }

    /// The lyrics to keep: those with times, if there are both.
    fn lyrics(&self) -> &str {
        if self.synced.trim().is_empty() { &self.unsynced } else { &self.synced }
    }

    /// What is written into the file and the library. The new picture is read here.
    fn edit(&self, before: &Self) -> Result<SongEdit, String> {
        let read = |path: &Path| std::fs::read(path).map(Some).map_err(|error| format!("{}: {error}", path.display()));
        let text = self.lyrics();
        Ok(SongEdit {
            tags: TagEdit {
                title: self.title.trim().to_owned(),
                artists: names(&self.artists),
                album_artists: names(&self.album_artists),
                album: self.album.as_ref().map(|album| album.title.to_string()),
                genres: names(&self.genres),
                year: self.year,
                track_no: self.track,
                composer: Some(self.composer.clone()),
                cover: match &self.picture {
                    Picture::Own | Picture::Removed => None,
                    Picture::File(path) => read(path)?,
                    Picture::Online(online) => read(&online.fetched()?)?,
                },
            },
            removes_pictures: self.picture == Picture::Removed,
            lyrics: match text {
                text if text == before.lyrics() => LyricsEdit::Keep,
                text if text.trim().is_empty() => LyricsEdit::Remove,
                text => LyricsEdit::Save(text.to_owned()),
            },
        })
    }
}

/// A song as its file has it now.
#[derive(Debug, Clone)]
pub struct SongTags {
    pub song_id: String,
    pub path: PathBuf,
    pub cover: Option<PathBuf>,
    pub seconds: f64,
    pub tags: Tags,
}

impl SongTags {
    /// The end of the file's name that tells its format, in small letters.
    pub fn format(&self) -> String {
        self.path.extension().map(|format| format.to_string_lossy().to_ascii_lowercase()).unwrap_or_default()
    }

    pub fn is_editable(&self) -> bool {
        EDITABLE.contains(&self.format().as_str())
    }
}

/// Things with these names: those of the library, or just the names.
pub fn called(reader: &Reader, kind: Kind, names: &[String]) -> Result<Vec<Thing>, String> {
    let known = if names.is_empty() { Vec::new() } else { things::by_ids(reader, kind, names)? };
    let find = |name: &String| known.iter().find(|thing| thing.title == *name).cloned();
    Ok(names.iter().map(|name| find(name).unwrap_or_else(|| Thing::unknown(kind, name.clone()))).collect())
}

/// The song with this id. Its file may be one of several with other tags, and its row another one
/// after the tags changed, so a song read before is read again by its `path`.
pub fn read(reader: &Reader, id: &str, path: Option<PathBuf>) -> Result<Option<SongTags>, String> {
    let song_id = id.split(':').next().unwrap_or(id).to_owned();
    let path = match path {
        Some(path) => path,
        None => match reader.db(|db| rows_for(db, &[id.to_owned()]))?.into_iter().next().and_then(|row| row.path) {
            Some(path) => PathBuf::from(path),
            None => return Ok(None),
        },
    };
    let of_file = read_tags(&path).map_err(|error| error.to_string())?;
    let stored = reader.db(|db| lyrics::stored(db, &song_id))?.map(|(text, _)| text).unwrap_or_default();
    let (synced, unsynced) = if lyrics::is_synced(&stored) { (stored, String::new()) } else { (String::new(), stored) };
    let album = of_file.album.into_iter().collect::<Vec<_>>();
    let tags = Tags {
        title: of_file.title,
        artists: called(reader, Kind::Artists, &of_file.artists)?,
        album_artists: called(reader, Kind::Artists, &of_file.album_artists)?,
        album: called(reader, Kind::Albums, &album)?.into_iter().next(),
        genres: called(reader, Kind::Genres, &of_file.genres)?,
        year: of_file.year,
        track: of_file.track_no,
        composer: of_file.composer.unwrap_or_default(),
        synced,
        unsynced,
        picture: Picture::Own,
    };
    let cover = of_file.cover.map(|cover| cover_hash(&cover.data));
    let cover = reader.cover(cover.as_deref(), CARD_THUMB);
    Ok(Some(SongTags { song_id, path, cover, seconds: of_file.duration_ms as f64 / 1000.0, tags }))
}

/// Writes `tags` into the file of the song and lets the library read it again.
pub fn save(host: &Native, song: &SongTags, tags: &Tags) -> Result<(), String> {
    let edit = tags.edit(&song.tags)?;
    tags_save(host, host.app(), &song.path, &song.song_id, &edit).map_err(|error| error.to_string())
}

/// What the internet says of a song.
#[derive(Debug, Clone)]
pub struct Candidate {
    pub of: SongMetadataResult,
    pub year: Option<i64>,
    /// From the smallest to the largest.
    pub pictures: Vec<Online>,
}

/// What is taken of it; what is left out stays as it is.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Taken {
    pub title: Option<String>,
    pub artists: Vec<String>,
    pub album: Option<String>,
    pub genres: Vec<String>,
    pub year: Option<i64>,
    pub lyrics: Option<String>,
    pub picture: Option<Online>,
}

impl Candidate {
    /// Everything there is, with this picture.
    pub fn all(&self, picture: Option<Online>) -> Taken {
        let some = |text: &Option<String>| text.clone().filter(|text| !text.trim().is_empty());
        Taken {
            title: Some(self.of.title.clone()).filter(|title| !title.trim().is_empty()),
            artists: self.of.artists.clone(),
            album: some(&self.of.album),
            genres: self.of.genres.clone().unwrap_or_default(),
            year: self.year,
            lyrics: some(&self.of.lyrics),
            picture,
        }
    }
}

/// Asks iTunes, Deezer and Last.fm. An error is when none of them answers.
pub fn search_online(host: &Native, title: &str, artists: &[String]) -> Result<Vec<Candidate>, String> {
    let offset = nemora_shell::clock::utc_offset_min() as i32;
    let found = search_song_metadata_results_in_internet_with_tz(
        &NetClient::new(),
        &mut MetadataCache::new(),
        title,
        Some(artists),
        offset,
    )
    .map_err(|error| error.to_string())?;
    let profile = &host.app().profile;
    let candidate = |of: SongMetadataResult| Candidate {
        year: of.released_year.flatten().map(i64::from),
        pictures: pictures(&of.artwork_paths).map(|url| Online::new(profile, url)).collect(),
        of,
    };
    Ok(found.into_iter().map(candidate).collect())
}

/// Those that can be shown, each once.
fn pictures(urls: &[String]) -> impl Iterator<Item = &str> {
    let is_first = |(at, url): &(usize, &String)| !urls[..*at].contains(url);
    urls.iter().enumerate().filter(is_first).map(|(_, url)| url.trim()).filter(|url| !url.is_empty())
}

/// The lyrics LRCLIB has for a song, with the times of the lines or without them.
pub fn lyrics_online(
    title: &str,
    artists: &[String],
    album: Option<&str>,
    seconds: f64,
    is_synced: bool,
) -> Result<Option<String>, String> {
    let found = lyrics::lrclib::fetch(title, &artists.join(", "), album, seconds)?;
    Ok(found.and_then(|text| if is_synced { Some(text).filter(|text| lyrics::is_synced(text)) } else { bare(&text) }))
}

/// The words of lyrics without their times.
fn bare(text: &str) -> Option<String> {
    let lyrics = nemora_app::lyrics::parse_lyrics(text);
    let lines: Vec<String> = lyrics.parsed_lyrics.iter().map(|line| line_of(&line.original_text)).collect();
    (!lines.is_empty()).then(|| lines.join("\n"))
}

fn line_of(text: &nemora_app::lyrics::LyricsLineText) -> String {
    use nemora_app::lyrics::LyricsLineText::{Plain, Words};
    match text {
        Plain(text) => text.trim().to_owned(),
        Words(words) => words.iter().map(|word| word.text.trim()).collect::<Vec<_>>().join(" "),
    }
}

#[cfg(test)]
mod tests {
    use super::{Picture, Tags, bare, pictures};
    use crate::selection::Kind;
    use crate::things::Thing;
    use nemora_shell::tags_cmd::LyricsEdit;
    use std::path::PathBuf;

    fn tags() -> Tags {
        Tags {
            title: "Title".into(),
            artists: vec![Thing::unknown(Kind::Artists, "Ash")],
            unsynced: "one\ntwo".into(),
            ..Tags::default()
        }
    }

    #[test]
    fn what_changed_is_told_by_its_name() {
        let mut edited = tags();
        assert!(edited.changed(&tags()).is_empty());
        edited.artists.push(Thing::unknown(Kind::Artists, "Birch"));
        edited.picture = Picture::Removed;
        assert_eq!(edited.changed(&tags()), ["songTagsEditingPage.songArtists", "common.artwork"]);
    }

    #[test]
    fn lyrics_are_kept_replaced_or_forgotten() {
        let before = tags();
        let lyrics = |edited: &Tags| edited.edit(&before).unwrap().lyrics;
        assert_eq!(lyrics(&before), LyricsEdit::Keep);
        let timed = Tags { synced: "[00:01.00]one".into(), ..tags() };
        assert_eq!(lyrics(&timed), LyricsEdit::Save("[00:01.00]one".into()));
        assert_eq!(lyrics(&Tags { unsynced: " ".into(), ..tags() }), LyricsEdit::Remove);
    }

    #[test]
    fn a_picture_that_cannot_be_read_stops_the_edit() {
        let edited = Tags { picture: Picture::File(PathBuf::from("no/such/picture.png")), ..tags() };
        assert!(edited.edit(&tags()).is_err());
        assert!(Tags { picture: Picture::Removed, ..tags() }.edit(&tags()).unwrap().removes_pictures);
    }

    #[test]
    fn every_picture_is_offered_once() {
        let urls = ["https://a", "", "https://b", "https://a"].map(str::to_owned);
        assert_eq!(pictures(&urls).collect::<Vec<_>>(), ["https://a", "https://b"]);
    }

    #[test]
    fn lyrics_lose_their_times_and_tags() {
        let text = "[ti:Title]\n[00:01.00]one <00:02.00>two\n[00:04.00]three";
        assert_eq!(bare(text).as_deref(), Some("one two\nthree"));
    }
}
