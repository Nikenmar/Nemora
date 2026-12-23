//! The artists whose names are in conflict: one name looks like several artists, or several names are
//! one artist's. Both are put right in the tags of the songs' files.

use std::collections::BTreeSet;

use gpui_kit::App;
use nemora_app::json::Json;
use nemora_app::view_state::ViewState;
use nemora_core::library::{self, NameSort};
use nemora_core::search::fold;
use nemora_shell::native::Native;
use nemora_shell::{Host, tags_cmd};

use crate::navigation::Page;
use crate::parts::Parts;
use crate::playlists::notice;
use crate::shelf::Reader;
use crate::words::Words;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// One name of several artists.
    Separate,
    /// Several names of one artist.
    Same,
}

impl Kind {
    /// Where the ignored ones are saved: a slice of the state and a key of it.
    fn place(self) -> (&'static str, Option<&'static str>) {
        match self {
            Kind::Separate => ("ignoredSeparateArtists", None),
            Kind::Same => ("ignoredDuplicates", Some("artists")),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Conflict {
    pub kind: Kind,
    /// The artist it was found at.
    pub name: String,
    /// The artists the name is made of, or all the names of the one artist.
    pub names: Vec<String>,
}

/// The names whose conflicts the user has ignored.
pub struct Ignored {
    separate: Vec<String>,
    /// Without what the spellings differ in: ignored under one of them is ignored under all.
    same: Vec<String>,
}

impl Ignored {
    /// Those ignored of late, which may not be saved yet.
    pub fn of_late(parts: &Parts, cx: &App) -> Self {
        let shelf = parts.shelf.read(cx);
        let [separate, same] = [Kind::Separate, Kind::Same].map(|kind| shelf.ignored(kind.place().0));
        Self { separate, same: same.iter().map(|name| fold::normalize(name)).collect() }
    }

    fn with_saved(mut self, state: &ViewState) -> Self {
        self.separate.extend(ignored_in(state, Kind::Separate.place()));
        self.same.extend(ignored_in(state, Kind::Same.place()).iter().map(|name| fold::normalize(name)));
        self
    }

    fn has(&self, conflict: &Conflict) -> bool {
        match conflict.kind {
            Kind::Separate => self.separate.contains(&conflict.name),
            Kind::Same => self.same.contains(&fold::normalize(&conflict.name)),
        }
    }
}

/// The conflicts of this artist's name.
pub fn of(reader: &Reader, name: &str, ignored: Ignored) -> Result<Vec<Conflict>, String> {
    let (state, same) = reader.db(|db| Ok((nemora_app::store::read(db)?.state, library::spellings(db, name)?)))?;
    let ignored = ignored.with_saved(&state);
    let found = [(Kind::Separate, separated(name)), (Kind::Same, same)];
    let found = found.map(|(kind, names)| Conflict { kind, name: name.to_owned(), names });
    Ok(found.into_iter().filter(|conflict| conflict.names.len() > 1 && !ignored.has(conflict)).collect())
}

/// Every conflict of the library, from A to Z: first the names of one artist, then the names of several.
pub fn all(reader: &Reader, ignored: Ignored) -> Result<Vec<Conflict>, String> {
    let (state, artists) =
        reader.db(|db| Ok((nemora_app::store::read(db)?.state, library::artists(db, NameSort::NameAsc)?)))?;
    let ignored = ignored.with_saved(&state);
    let artists: Vec<String> = artists.into_iter().map(|artist| artist.name).collect();
    let separate = artists.iter().map(|name| (name.clone(), separated(name)));
    let separate = separate.map(|(name, names)| Conflict { kind: Kind::Separate, name, names });
    let separate: Vec<Conflict> = separate.filter(|conflict| conflict.names.len() > 1).collect();
    let same = library::spelled_apart(artists).into_iter();
    let same = same.map(|names| Conflict { kind: Kind::Same, name: names[0].clone(), names });
    Ok(same.chain(separate).filter(|conflict| !ignored.has(conflict)).collect())
}

/// Writes the files: `to` is the name all of them take, or none to separate them. The pages of the
/// artists who are there no more become those of who took their place. `then` hears whether it is done;
/// what went wrong the user is told here.
pub fn resolve(
    conflict: &Conflict,
    to: Option<String>,
    parts: &Parts,
    cx: &App,
    then: impl FnOnce(bool, &Parts, &mut App) + 'static,
) {
    let Conflict { name, names, .. } = conflict.clone();
    let (gone, by) = match &to {
        Some(to) => (names.iter().filter(|name| *name != to).cloned().collect(), Some(to.clone())),
        None => (vec![name.clone()], names.first().cloned()),
    };
    let write = move |host: &Native| match to {
        Some(to) => tags_cmd::artist_resolve_duplicates(host.clone(), host.app(), to, names),
        None => tags_cmd::artist_resolve_separate(host.clone(), host.app(), name, names),
    };
    parts.work("put an artist right", cx, write, move |done, parts, cx| {
        let failed = match &done {
            Ok(answer) if answer["success"] == true => None,
            Ok(answer) => Some(answer["reason"].as_str().unwrap_or_default().to_owned()),
            Err(error) => Some(error.clone()),
        };
        // 3.0.5 said that all was well when a file could not be written.
        if let Some(reason) = &failed {
            let said = format!("{} {reason}", cx.global::<Words>().t("common.somethingWentWrong"));
            parts.tell(notice("ArtistDuplicateSuggestion", said).icon("error"), cx);
        } else if let Some(by) = by {
            let by = Page::Artist { id: by };
            parts.navigation.update(cx, |navigation, cx| {
                for id in gone {
                    navigation.supersede(&Page::Artist { id }, &by, cx);
                }
            });
        }
        then(failed.is_none(), parts, cx);
    });
}

/// Leaves the names as they are and never asks of them again.
pub fn ignore(conflict: &Conflict, parts: &Parts, cx: &mut App) {
    let (slice, key) = conflict.kind.place();
    parts.shelf.update(cx, |shelf, _| shelf.ignore(slice, &conflict.name));
    if let Some(live) = parts.live(cx) {
        live.remember(slice, key, &conflict.name);
    }
}

/// The entries of a list of ignored things: a slice of the state, and a key of it where it has one.
pub fn ignored_in(state: &ViewState, (slice, key): (&str, Option<&str>)) -> Vec<String> {
    let Ok(slice) = state.slice(slice) else { return Vec::new() };
    let list = match key {
        Some(key) => slice.as_object().and_then(|object| object.get(key)),
        None => Some(slice),
    };
    match list {
        Some(Json::Array(items)) => items.iter().filter_map(|item| item.as_str().map(str::to_owned)).collect(),
        _ => Vec::new(),
    }
}

/// The artists a name is made of (`splitFeaturingArtists.ts`), each once.
pub fn separated(name: &str) -> Vec<String> {
    const SIGNS: [&str; 14] =
        [" and ", " Feat. ", " feat. ", " Ft. ", " ft. ", "&", ",", ";", "\u{b7}", " | ", "| ", " / ", "/ ", " \\ "];
    let mut rest = vec![name.to_owned()];
    for sign in SIGNS.iter().chain(&["\\ "]) {
        rest = rest.iter().flat_map(|part| part.split(sign).map(str::to_owned).collect::<Vec<_>>()).collect();
    }
    let mut seen = BTreeSet::new();
    rest.iter()
        .map(|part| part.trim().to_owned())
        .filter(|part| !part.is_empty() && seen.insert(part.clone()))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::separated;

    #[test]
    fn a_name_is_separated_where_3_0_5_did_it() {
        assert_eq!(separated("Ash & Birch, Cedar and Ash"), ["Ash", "Birch", "Cedar"]);
        assert_eq!(separated("Ash feat. Birch / Cedar | Fir"), ["Ash", "Birch", "Cedar", "Fir"]);
        // A part of a word is not a sign.
        assert_eq!(separated("Sandy AC/DC"), ["Sandy AC/DC"]);
        assert_eq!(separated(""), Vec::<String>::new());
    }
}
