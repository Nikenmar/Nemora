//! Smart Shuffle as the application holds it (`other/smartShuffle.ts`, 3.0.5): the model's options
//! from the user's settings, what the user steers this session by, and why a song plays where it
//! does. The weights and the order themselves are the core's (`nemora_core::shuffle`,
//! `nemora_core::mega_order`). [`crate::playback::Playback`] asks for the weights and orders the
//! queue by them.

use std::collections::{BTreeMap, HashMap};

use nemora_core::shuffle::{self, Explanation, Options};

use crate::json::Json;
use crate::model::Model;

/// The intensity when none is saved.
pub const INTENSITY: f64 = 0.6;
/// Comfort leans harder on what the user already loves.
const COMFORT_INTENSITY: f64 = 0.9;
/// Reasons asked for within this many milliseconds go in one request.
const GATHER_FOR: f64 = 30.0;

/// The session's mode; without one the shuffle is the classic one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Comfort,
    Discovery,
    Rediscover,
    /// Energy flow for this session: the order avoids jumps in energy.
    Flow,
}

impl Mode {
    pub const ALL: [Self; 4] = [Self::Comfort, Self::Discovery, Self::Rediscover, Self::Flow];

    pub fn name(self) -> &'static str {
        match self {
            Self::Comfort => "comfort",
            Self::Discovery => "discovery",
            Self::Rediscover => "rediscover",
            Self::Flow => "flow",
        }
    }

    pub fn named(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|mode| mode.name() == name)
    }
}

/// The session filters.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Filter {
    OnlyUnheard,
    OnlyRanked,
    BoostNew,
}

/// The lists of the steering a chip is taken out of.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Steered {
    LessArtists,
    MoreLike,
    NotNow,
}

/// One act of steering.
#[derive(Debug, Clone, PartialEq)]
pub enum Steer {
    LessArtist(String),
    MoreLike {
        song: String,
        title: String,
    },
    /// The song goes to the end of the queue.
    NotNow {
        song: String,
        title: String,
    },
    Filter(Filter, bool),
    Remove(Steered, String),
    Mode(Option<Mode>),
    /// Lean to a tierlist (its id), or to these songs.
    Lens {
        tierlist: Option<String>,
        songs: Vec<String>,
        name: Option<String>,
    },
    /// Radio from a song on the taste map.
    Follow {
        on: bool,
        name: Option<String>,
    },
    Clear,
}

/// What the user steers the shuffle by until the application closes.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Steering {
    pub less_artists: Vec<String>,
    pub more_like: Vec<String>,
    pub not_now: Vec<String>,
    pub only_unheard: bool,
    pub only_ranked: bool,
    pub boost_new: bool,
    pub mode: Option<Mode>,
    /// A tierlist's id.
    pub lens: Option<String>,
    pub lens_songs: Vec<String>,
    pub lens_name: Option<String>,
    pub follow: bool,
    pub follow_name: Option<String>,
    /// The titles the chips show, by song id.
    pub titles: BTreeMap<String, String>,
}

fn add(list: &mut Vec<String>, value: String) {
    if !list.contains(&value) {
        list.push(value);
    }
}

impl Steering {
    pub fn steer(&mut self, act: Steer) {
        match act {
            Steer::LessArtist(artist) => add(&mut self.less_artists, artist),
            Steer::MoreLike { song, title } => {
                self.titles.insert(song.clone(), title);
                add(&mut self.more_like, song);
            }
            Steer::NotNow { song, title } => {
                self.titles.insert(song.clone(), title);
                add(&mut self.not_now, song);
            }
            Steer::Filter(Filter::OnlyUnheard, on) => self.only_unheard = on,
            Steer::Filter(Filter::OnlyRanked, on) => self.only_ranked = on,
            Steer::Filter(Filter::BoostNew, on) => self.boost_new = on,
            Steer::Remove(list, value) => {
                let list = match list {
                    Steered::LessArtists => &mut self.less_artists,
                    Steered::MoreLike => &mut self.more_like,
                    Steered::NotNow => &mut self.not_now,
                };
                list.retain(|v| *v != value);
            }
            Steer::Mode(mode) => self.mode = mode,
            Steer::Lens { tierlist, songs, name } => {
                (self.lens, self.lens_songs, self.lens_name) = (tierlist, songs, name);
            }
            Steer::Follow { on, name } => (self.follow, self.follow_name) = (on, name.filter(|_| on)),
            Steer::Clear => *self = Self::default(),
        }
    }

    /// What the core's weights are steered by; `None` when nothing steers them. The session filters
    /// count only while they are switched on in the settings.
    pub fn for_core(&self, model: &Model) -> Option<shuffle::Steering> {
        let filters = preference(model, "isSessionFiltersEnabled");
        let steering = shuffle::Steering {
            less_artists: self.less_artists.clone(),
            more_like: self.more_like.clone(),
            only_unheard: filters && self.only_unheard,
            only_ranked: filters && self.only_ranked,
            boost_new: filters && self.boost_new,
            // Flow works in the ordering only; the core has nothing to do for it.
            mode: self.mode.filter(|mode| *mode != Mode::Flow).map(|mode| mode.name().to_owned()),
            lens: self.lens.clone(),
            lens_songs: self.lens_songs.clone(),
        };
        (!steering.is_empty()).then_some(steering)
    }

    /// The intensity Smart Shuffle runs at now.
    pub fn intensity(&self, model: &Model) -> f64 {
        if self.mode == Some(Mode::Comfort) {
            return COMFORT_INTENSITY;
        }
        let saved = model.local_storage().get("preferences").and_then(|p| p.get("tierShuffleIntensity"));
        saved.and_then(Json::as_f64).unwrap_or(INTENSITY)
    }

    /// The model's options from the user's settings; the nudge has no setting.
    pub fn options(&self, model: &Model) -> Options {
        let is = |key| preference(model, key);
        Options {
            nudge: true,
            skip_aware: !is("isSkipAwareDisabled"),
            learn: !is("isListeningLearningDisabled"),
            adaptive: !is("isAdaptiveShuffleDisabled"),
            implicit_duels: !is("isImplicitDuelsDisabled"),
            freshness_by_days: !is("isFreshnessByDaysDisabled"),
            fair_rotation: !is("isFairRotationDisabled"),
            forgotten_favourites: !is("isForgottenFavouritesDisabled"),
            artist_fatigue: is("isArtistFatigueEnabled"),
            night: is("isNightShuffleEnabled"),
            follow_map: is("isFollowTasteMapEnabled") || self.follow,
            energy_flow: is("isEnergyFlowEnabled") || self.mode == Some(Mode::Flow),
        }
    }
}

fn preference(model: &Model, key: &str) -> bool {
    model.local_storage().get("preferences").and_then(|p| p.get(key)).is_some_and(Json::is_truthy)
}

/// What is known of a song's place in the order.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Explained<'a> {
    /// Asked for; ask again after the answer.
    Pending,
    /// The core says nothing of this song.
    Unknown,
    Known(&'a Explanation),
}

/// Songs to ask the core about in one request.
#[derive(Debug, Clone, PartialEq)]
pub struct Question {
    pub songs: Vec<String>,
    /// How many times the weights had changed.
    weights: u64,
}

/// The explanations read so far. Those asked for together go in one request; all of them are
/// forgotten when the weights change.
#[derive(Debug, Clone, Default)]
pub struct Explanations {
    /// `None` inside: asked for and not answered.
    songs: HashMap<String, Option<Option<Explanation>>>,
    gathered: Vec<String>,
    due: Option<f64>,
    weights: u64,
}

impl Explanations {
    /// Why `song` plays where it does; asks for it when it is not known yet.
    pub fn of(&mut self, song: &str, now: f64) -> Explained<'_> {
        if !self.songs.contains_key(song) {
            self.songs.insert(song.to_owned(), None);
            self.gathered.push(song.to_owned());
            self.due.get_or_insert(now + GATHER_FOR);
        }
        match &self.songs[song] {
            None => Explained::Pending,
            Some(None) => Explained::Unknown,
            Some(Some(explanation)) => Explained::Known(explanation),
        }
    }

    pub fn wakes_at(&self) -> Option<f64> {
        self.due
    }

    /// What to ask the core now, if the time has come.
    pub fn wake(&mut self, now: f64) -> Option<Question> {
        self.due.filter(|due| *due <= now)?;
        self.due = None;
        Some(Question { songs: std::mem::take(&mut self.gathered), weights: self.weights })
    }

    /// The core's answer; nothing when it failed. One under older weights is dropped.
    pub fn answered(&mut self, question: Question, explanations: Vec<Explanation>) {
        if question.weights != self.weights {
            return;
        }
        let mut known: HashMap<String, Explanation> =
            explanations.into_iter().map(|explanation| (explanation.song_id.clone(), explanation)).collect();
        for song in question.songs {
            let explanation = known.remove(&song);
            self.songs.insert(song, Some(explanation));
        }
    }

    /// The weights have changed.
    pub fn forget(&mut self) {
        self.weights += 1;
        // What is gathered is asked under the new weights; what is being answered is dropped.
        self.songs.retain(|song, _| self.gathered.contains(song));
    }
}

/// A part of an explanation as a sentence for the user (`smartShuffle.reasons.<name>`).
#[derive(Debug, Clone, PartialEq)]
pub enum ReasonKind {
    Tier { tier: String, tierlist: String },
    Artist,
    Duels { percent: i64 },
    Listens { count: i64 },
    NotHeard { weeks: i64 },
    NeverHeard,
    Skipped,
    Recent,
    Nudged,
    OwnPicks { count: i64 },
    Replays,
    Scrubbed,
    Rotation,
    Fatigue,
    Exploring,
    Forgotten,
    Night,
    Plain,
}

impl ReasonKind {
    /// The key under `smartShuffle.reasons`.
    pub fn name(&self) -> &'static str {
        match self {
            Self::Tier { .. } => "tier",
            Self::Artist => "artist",
            Self::Duels { .. } => "duels",
            Self::Listens { .. } => "listens",
            Self::NotHeard { .. } => "notHeard",
            Self::NeverHeard => "neverHeard",
            Self::Skipped => "skipped",
            Self::Recent => "recent",
            Self::Nudged => "nudged",
            Self::OwnPicks { .. } => "ownPicks",
            Self::Replays => "replays",
            Self::Scrubbed => "scrubbed",
            Self::Rotation => "rotation",
            Self::Fatigue => "fatigue",
            Self::Exploring => "exploring",
            Self::Forgotten => "forgotten",
            Self::Night => "night",
            Self::Plain => "plain",
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Reason {
    pub kind: ReasonKind,
    /// The part's share of the score, so "S tier" outranks a slight listening lead.
    pub strength: f64,
}

/// Whole days from the start of `day` (`YYYY-MM-DD`, read as UTC) to `now`, milliseconds since 1970.
fn days_since(day: &str, now: i64) -> Option<i64> {
    let mut parts = day.split('-').map(|part| part.parse::<i64>().ok());
    let (Some(Some(y)), Some(Some(m)), Some(Some(d))) = (parts.next(), parts.next(), parts.next()) else { return None };
    // Howard Hinnant's count of days since 1970-01-01.
    let (y, m) = if m <= 2 { (y - 1, m + 9) } else { (y, m - 3) };
    let era = y.div_euclid(400);
    let in_era = y.rem_euclid(400);
    let days = era * 146_097 + in_era * 365 + in_era / 4 - in_era / 100 + (153 * m + 2) / 5 + d - 1 - 719_468;
    Some((now - days * 86_400_000).div_euclid(86_400_000))
}

/// The parts of an explanation that say something, strongest first.
pub fn reasons_of(e: &Explanation, now: i64) -> Vec<Reason> {
    let mut reasons = Vec::new();
    let mut add = |kind, strength| reasons.push(Reason { kind, strength });
    let (tier_share, artist_share) = if e.elo.is_none() { (0.5, 0.4) } else { (0.45, 0.35) };
    if e.skip < 1.0 {
        add(ReasonKind::Skipped, 2.0);
    }
    if let Some(tier) = e.tier_name.clone().filter(|name| e.tier > 0.0 && !name.is_empty()) {
        add(ReasonKind::Tier { tier, tierlist: e.tierlist.clone().unwrap_or_default() }, tier_share * e.tier);
    }
    if e.artist >= 0.35 {
        add(ReasonKind::Artist, artist_share * e.artist);
    }
    if let Some(above) = e.elo_percentile.filter(|above| *above >= 0.8) {
        let percent = (((1.0 - above) * 100.0 + 0.5).floor() as i64).max(1);
        add(ReasonKind::Duels { percent }, 0.1 * e.elo.unwrap_or(0.0) + 0.05);
    }
    if e.full_listens > 0 && e.listens >= 0.3 {
        add(ReasonKind::Listens { count: e.full_listens }, 0.1 * e.listens);
    }
    match e.last_day.as_deref().filter(|day| !day.is_empty()) {
        Some(day) => {
            if let Some(days) = days_since(day, now).filter(|days| *days >= 28) {
                add(ReasonKind::NotHeard { weeks: days / 7 }, 0.12);
            }
        }
        None => add(ReasonKind::NeverHeard, 0.08),
    }
    if e.freshness < 0.75 {
        add(ReasonKind::Recent, 1.5);
    }
    if e.nudge > 0.0 {
        add(ReasonKind::Nudged, 0.11);
    }
    // The model gave a little-known song a chance this time.
    if e.confidence.is_some_and(|confidence| confidence < 0.5) && e.explored > 0.05 {
        add(ReasonKind::Exploring, 0.15);
    }
    if e.memory > 1.1 {
        add(ReasonKind::Forgotten, 0.35);
    }
    if e.night > 1.1 {
        add(ReasonKind::Night, 0.18);
    }
    if e.rotation >= 1.3 {
        add(ReasonKind::Rotation, 0.2);
    }
    if e.fatigue < 0.8 {
        add(ReasonKind::Fatigue, 1.1);
    }
    if let Some(engagement) = e.engagement {
        if e.replays >= 2 {
            add(ReasonKind::Replays, 0.3);
        } else if e.own_picks >= 2 {
            add(ReasonKind::OwnPicks { count: e.own_picks }, 0.25);
        }
        if e.scrub_skips >= 2 && engagement < 0.5 {
            add(ReasonKind::Scrubbed, 1.2);
        }
    }
    reasons.sort_by(|a, b| b.strength.total_cmp(&a.strength));
    reasons
}

/// The one reason a row of the queue shows.
pub fn main_reason(e: &Explanation, now: i64) -> Reason {
    reasons_of(e, now).into_iter().next().unwrap_or(Reason { kind: ReasonKind::Plain, strength: 0.0 })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn explanation(song: &str) -> Explanation {
        let json = serde_json::json!({
            "songId": song, "tier": 0.0, "tierlist": null, "tierName": null, "artist": 0.0, "elo": null,
            "eloPercentile": null, "listens": 0.0, "fullListens": 0, "lastDay": null, "freshness": 1.0, "skip": 1.0,
            "nudge": 0.0, "rotation": 1.0, "fatigue": 1.0, "memory": 1.0, "night": 1.0, "confidence": null,
            "explored": 0.0, "engagement": null, "ownPicks": 0, "replays": 0, "scrubSkips": 0, "weight": 1.0
        });
        serde_json::from_value(json).unwrap()
    }

    #[test]
    fn without_settings_the_shuffle_runs_at_its_own_intensity() {
        let model = Model::new(Json::Object(crate::json::Object::new()));
        assert_eq!(Steering::default().intensity(&model), 0.6);
    }

    #[test]
    fn rows_shown_together_ask_once() {
        let mut explanations = Explanations::default();
        assert_eq!(explanations.of("a", 100.0), Explained::Pending);
        assert_eq!(explanations.of("b", 120.0), Explained::Pending);
        assert_eq!(explanations.of("a", 125.0), Explained::Pending);
        assert_eq!(explanations.wake(129.0), None);
        let question = explanations.wake(130.0).unwrap();
        assert_eq!(question.songs, ["a", "b"]);
        explanations.answered(question, vec![explanation("a")]);
        assert_eq!(explanations.of("a", 200.0), Explained::Known(&explanation("a")));
        assert_eq!(explanations.of("b", 200.0), Explained::Unknown);
        assert_eq!(explanations.wakes_at(), None);
    }

    #[test]
    fn an_answer_under_older_weights_is_dropped() {
        let mut explanations = Explanations::default();
        explanations.of("a", 0.0);
        let question = explanations.wake(30.0).unwrap();
        explanations.of("b", 40.0);
        explanations.forget();
        // Both go in the request that was being gathered.
        assert_eq!(explanations.of("a", 50.0), Explained::Pending);
        assert_eq!(explanations.wake(70.0).unwrap().songs, ["b", "a"]);
        explanations.answered(question, vec![explanation("a")]);
        assert_eq!(explanations.of("a", 80.0), Explained::Pending);
    }
}
