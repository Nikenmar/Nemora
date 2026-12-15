use super::{RoundResult, Stats};
use crate::json::{self, Json, Object};

/// Artist and album are session-only selections and never enter the saved pool.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Pool {
    #[default]
    Library,
    Playlist,
    Genre,
    Unsure,
}

impl Pool {
    /// The key used by both the view and Smart Shuffle.
    pub fn key(self) -> &'static str {
        match self {
            Self::Library => "library",
            Self::Playlist => "playlist",
            Self::Genre => "genre",
            Self::Unsure => "unsure",
        }
    }
}

/// The contents of a version-one save. Missing optional properties stay absent.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct State {
    pub stats: Stats,
    pub pool_type: Pool,
    pub recent_song_ids: Vec<String>,
    pub pool_id: Option<String>,
    pub from_moment: Option<bool>,
}

impl State {
    /// Reads a localStorage value. An unreadable save starts an empty history.
    pub fn load(text: &str) -> Self {
        let Ok(value) = json::parse(text) else { return Self::default() };
        if value.get("version") != Some(&Json::Number(1.0)) {
            return Self::default();
        }
        let Some(stats) = value.get("stats").and_then(Stats::load) else { return Self::default() };
        Self {
            stats,
            pool_type: match value.get("poolType").and_then(Json::as_str) {
                Some("playlist") => Pool::Playlist,
                Some("genre") => Pool::Genre,
                Some("unsure") => Pool::Unsure,
                _ => Pool::Library,
            },
            recent_song_ids: value
                .get("recentSongIds")
                .and_then(Json::as_array)
                .unwrap_or_default()
                .iter()
                .filter_map(Json::as_str)
                .filter(|s| !s.is_empty())
                .map(str::to_owned)
                .collect(),
            pool_id: value.get("poolId").and_then(Json::as_str).filter(|id| !id.is_empty()).map(str::to_owned),
            from_moment: value.get("fromMoment").and_then(Json::as_bool).filter(|b| *b),
        }
    }

    /// Writes the exact text expected by the web view.
    pub fn save(&self) -> String {
        let mut out = Object::new();
        out.insert("version", Json::Number(1.0));
        out.insert("stats", self.stats.json().clone());
        out.insert("poolType", Json::String(self.pool_type.key().to_owned()));
        out.insert("recentSongIds", Json::Array(self.recent_song_ids.iter().cloned().map(Json::String).collect()));
        if let Some(id) = &self.pool_id {
            out.insert("poolId", Json::String(id.clone()));
        }
        if let Some(value) = self.from_moment {
            out.insert("fromMoment", Json::Bool(value));
        }
        Json::Object(out).stringify()
    }

    /// Moves this id alone to the front, retaining up to 50 ids unless a cap is supplied.
    pub fn push_recent_song_id(&mut self, id: &str, cap: Option<f64>) {
        let limit = cap.filter(|n| n.is_finite()).unwrap_or(50.0).floor() as usize;
        self.recent_song_ids.retain(|other| other != id);
        self.recent_song_ids.insert(0, id.to_owned());
        self.recent_song_ids.truncate(limit);
    }

    /// Updates the local history first, so a failed Smart Shuffle write cannot erase a win.
    pub fn finish_round(&mut self, db: &nemora_core::db::Db, result: &RoundResult) -> nemora_core::Result<()> {
        self.stats.apply(result);
        let Some(answer) = &result.answer else { return Ok(()) };
        self.push_recent_song_id(&answer.song_id, None);
        let song = crate::songs::parse_view_id(&answer.song_id).0;
        let attempts = result.winning_index().map(|i| i as u8 + 1);
        nemora_core::guessr::record_round(db, song, attempts, false, Some(self.pool_type.key()))
    }
}
