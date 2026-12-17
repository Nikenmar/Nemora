//! The statistics as their page shows them (`StatsPage.tsx`, `Insights.tsx`).

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use gpui_kit::{App, SharedString};
use nemora_app::events::Batch;
use nemora_app::guessr as game;
use nemora_core::elo::{self, Winner};
use nemora_core::insights::{self, Insight};
use nemora_core::library::SongRow;
use nemora_core::recap::{Period, Slide, recap};
use nemora_core::stats::{Dashboard, Range, SongEntry, dashboard};
use nemora_core::time::now_ms;
use nemora_shell::Host;
use nemora_shell::clock::{local_day, utc_offset_min};
use nemora_shell::commands::{rows_for, stats_export};
use nemora_shell::native::Native;

use crate::guessr;
use crate::parts::Parts;
use crate::playlists::notice;
use crate::shelf::Reader;
use crate::songs::ROW_THUMB;
use crate::sound_file::with_extension;
use crate::words::Words;

/// How many of the best rated songs and of the last duels are shown.
const DUELS: usize = 10;

pub struct Stats {
    pub figures: Dashboard,
    pub songs: Vec<Song>,
    pub skipped: Vec<Song>,
    /// Every duel there was, and the best songs by them with the last ones played.
    pub duels: usize,
    pub rated: Vec<Rated>,
    pub latest: Vec<Duel>,
    pub game: game::Stats,
}

pub struct Song {
    pub id: String,
    pub title: SharedString,
    pub artists: SharedString,
    pub cover: Option<PathBuf>,
    pub plays: i64,
    pub skips: i64,
}

pub struct Rated {
    pub song: Song,
    pub rating: i64,
    pub wins: i64,
    pub losses: i64,
    pub draws: i64,
    pub games: i64,
    /// Its rating is still settling.
    pub is_provisional: bool,
}

pub struct Duel {
    pub at_ms: i64,
    pub sides: [Side; 2],
}

pub struct Side {
    pub title: SharedString,
    /// It won or the duel was a draw.
    pub is_up: bool,
    /// What the duel gave its rating or took.
    pub change: i64,
}

/// The sentences that read the history, with the titles of the songs they name.
#[derive(Default)]
pub struct Insights {
    pub told: Vec<Insight>,
    pub titles: HashMap<String, SharedString>,
}

impl Stats {
    /// Whether there is anything to show. A year chosen by the user is shown even when it is empty.
    pub fn has_data(&self) -> bool {
        !self.figures.available_years.is_empty()
            || self.duels > 0
            || self.game.games_played() > 0
            || matches!(self.figures.range, Range::Year(_))
    }
}

/// Whether the statistics may be other than they were.
pub fn is_changed(batch: &Batch) -> bool {
    batch.song_listening
        || batch.blacklist
        || batch.playlist_favorites
        || batch.has("eloDuels")
        || ["songs", "songs/newSong", "songs/deletedSong"].iter().any(|kind| batch.has(kind))
}

pub fn stats(reader: &Reader, range: Range) -> Result<Stats, String> {
    let (mut figures, standings, recent, duels) = reader.db(|db| {
        let (standings, _) = elo::standings(db, DUELS, 0)?;
        Ok((dashboard(db, range, &local_day())?, standings, elo::recent_duels(db, DUELS)?, elo::total_duels(db)?))
    })?;
    let mut wanted: Vec<String> = standings.iter().map(|standing| standing.song_id.clone()).collect();
    wanted.extend(recent.iter().flat_map(|duel| [duel.a.clone(), duel.b.clone()]));
    let rows: HashMap<String, SongRow> =
        reader.db(|db| rows_for(db, &wanted))?.into_iter().map(|row| (row.song_id.clone(), row)).collect();

    let counted = |song: SongEntry| Song {
        id: song.song_id,
        title: song.title.into(),
        artists: song.artists.join(", ").into(),
        cover: reader.cover(song.cover_hash.as_deref(), ROW_THUMB),
        plays: song.plays,
        skips: song.skips,
    };
    let rated = standings.into_iter().filter_map(|standing| {
        let row = rows.get(&standing.song_id)?;
        let song = Song {
            title: row.title.clone().into(),
            artists: row.artists.join(", ").into(),
            cover: reader.cover(row.cover_hash.as_deref(), ROW_THUMB),
            plays: 0,
            skips: 0,
            id: standing.song_id,
        };
        Some(Rated {
            song,
            rating: round(standing.effective),
            wins: standing.rating.wins,
            losses: standing.rating.losses,
            draws: standing.rating.draws,
            games: standing.rating.games,
            is_provisional: standing.provisional,
        })
    });
    let latest = recent.into_iter().map(|duel| {
        let side = |song: &str, winner: Winner, change: f64| Side {
            title: rows.get(song).map(|row| row.title.clone().into()).unwrap_or_default(),
            is_up: duel.winner == winner || duel.winner == Winner::Draw,
            change: round(change),
        };
        let sides = [side(&duel.a, Winner::A, duel.delta_a), side(&duel.b, Winner::B, duel.delta_b)];
        Duel { at_ms: duel.at, sides }
    });
    Ok(Stats {
        songs: std::mem::take(&mut figures.top_songs).into_iter().map(counted).collect(),
        skipped: std::mem::take(&mut figures.most_skipped).into_iter().map(counted).collect(),
        rated: rated.collect(),
        latest: latest.collect(),
        duels: duels as usize,
        game: guessr::saved(reader)?.stats,
        figures,
    })
}

/// `Math.round`.
fn round(value: f64) -> i64 {
    (value + 0.5).floor() as i64
}

pub fn insights(reader: &Reader) -> Result<Insights, String> {
    let map = nemora_shell::tastemap::saved(reader.profile());
    let told = insights::all(&reader.db(|db| insights::stored(db, map.as_ref(), now_ms()))?);
    let named: Vec<String> = told.iter().flat_map(named_in).cloned().collect();
    let rows = reader.db(|db| rows_for(db, &named))?;
    Ok(Insights { told, titles: rows.into_iter().map(|row| (row.song_id, row.title.into())).collect() })
}

/// The songs an insight calls by name.
pub fn named_in(insight: &Insight) -> &[String] {
    match insight {
        Insight::OutOfRotation { songs, .. } | Insight::Rising { songs, .. } => &songs[..songs.len().min(3)],
        _ => &[],
    }
}

/// Asks where and writes the statistics of this install, for another one to read in.
pub fn export(parts: &Parts, cx: &mut App) {
    let name = format!("Nemora Stats Export - {}.json", local_day());
    let asked = cx.prompt_for_new_path(Path::new(""), Some(&name));
    let parts = parts.clone();
    cx.spawn(async move |cx| {
        let Ok(Ok(Some(file))) = asked.await else { return };
        cx.update(|cx| export_to(with_extension(file, "json"), &parts, cx));
    })
    .detach();
}

pub fn export_to(file: PathBuf, parts: &Parts, cx: &mut App) {
    let part = parts.deck.read(cx).bar().settings.number("tierShuffleIntensity");
    let export = move |host: &Native| stats_export(host.app(), file.to_string_lossy().into_owned(), part, now_ms());
    parts.work("export statistics", cx, export, |done, parts, cx| {
        let words = cx.global::<Words>();
        let said = match done {
            Ok(_) => notice("statsExportSuccess", words.t("statsPage.exportSuccess")).icon("download"),
            Err(_) => notice("statsExportFailed", words.t("statsPage.exportFailed")).icon("error"),
        };
        parts.tell(said, cx);
    });
}

/// What a year was like, slide by slide.
pub fn year(reader: &Reader, year: i64) -> Result<Vec<Slide>, String> {
    reader.db(|db| recap(db, Period::Year { year }, utc_offset_min()))
}
