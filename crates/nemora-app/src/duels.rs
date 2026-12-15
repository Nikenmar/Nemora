//! The duels the user has earned (`utils/duelTickets.ts`, `utils/duelQueue.ts`,
//! `hooks/useDuelInvite.tsx`, 3.0.5): full listens earn a ticket, a ticket names one song of a duel,
//! and its opponent is found when the duel opens. All of it is kept in the saved slice `duels`.
//!
//! The songs are chosen by the core; what to ask it is returned here, and its answer is given back.

use std::collections::HashSet;

use crate::json::{Json, Object};
use crate::model::Model;

/// The most duels that wait for the user.
pub const MAX_TICKETS: usize = 30;

/// A duel earned: one of its songs, and when, in milliseconds since 1970 (0: in a version that did
/// not say).
#[derive(Debug, Clone, PartialEq)]
pub struct Ticket {
    pub song: String,
    pub earned_at: f64,
}

impl Ticket {
    fn to_json(&self) -> Json {
        let fields = [("anchorSongId", Json::String(self.song.clone())), ("earnedAt", Json::Number(self.earned_at))];
        Json::Object(fields.into_iter().map(|(key, value)| (key.to_owned(), value)).collect())
    }
}

/// A song heard to its end since the last ticket; the core picks the next ticket's song of them.
#[derive(Debug, Clone, PartialEq)]
pub struct Candidate {
    pub song: String,
    pub listened_at: f64,
}

fn saved<'a>(model: &'a Model, key: &str) -> Option<&'a Json> {
    model.local_storage().get("duels").and_then(|duels| duels.get(key))
}

fn list<'a>(model: &'a Model, key: &str) -> &'a [Json] {
    saved(model, key).and_then(Json::as_array).unwrap_or(&[])
}

/// A song and a finite time under these keys.
fn song_at(entry: &Json, song: &str, time: &str) -> Option<(String, f64)> {
    let time = entry.get(time)?.as_f64().filter(|time| time.is_finite())?;
    Some((entry.get(song)?.as_str()?.to_owned(), time))
}

/// One ticket per song, the first [`MAX_TICKETS`].
fn normalized(tickets: impl IntoIterator<Item = Ticket>) -> Vec<Ticket> {
    let mut seen = HashSet::new();
    let is_new = |ticket: &Ticket| !ticket.song.is_empty() && seen.insert(ticket.song.clone());
    tickets.into_iter().filter(is_new).take(MAX_TICKETS).collect()
}

/// The tickets saved. Older versions kept whole pairs: their first songs become tickets, for good
/// once the tickets are saved again ([`Invites::start`]).
pub fn tickets(model: &Model) -> Vec<Ticket> {
    let kept = list(model, "pendingDuelTickets")
        .iter()
        .filter_map(|entry| song_at(entry, "anchorSongId", "earnedAt"))
        .map(|(song, earned_at)| Ticket { song, earned_at });
    let from_pairs = list(model, "pendingDuelPairs")
        .iter()
        .filter_map(|pair| pair.as_array().filter(|pair| pair.len() == 2)?[0].as_str())
        .map(|song| Ticket { song: song.to_owned(), earned_at: 0.0 });
    normalized(kept.chain(from_pairs))
}

/// Saves the tickets, and their number for the badge.
fn set_tickets(model: &mut Model, tickets: impl IntoIterator<Item = Ticket>) {
    let tickets = normalized(tickets);
    model.save("duels", "pendingDuelTickets", Json::Array(tickets.iter().map(Ticket::to_json).collect()));
    model.save("duels", "pendingDuelPairs", Json::Array(Vec::new()));
    model.save("duels", "pendingDuels", Json::Number(tickets.len() as f64));
}

/// The duel of this ticket's song is played or skipped. Only the first ticket is used up: a duel the
/// user started by hand must not eat one earned meanwhile.
pub fn use_up(model: &mut Model, song: &str) {
    let mut tickets = tickets(model);
    if tickets.first().is_some_and(|first| first.song == song) {
        tickets.remove(0);
        set_tickets(model, tickets);
    }
}

/// The search for the first earned duel that can still be played: the core is asked for an opponent
/// of [`Search::song`], ticket after ticket.
#[derive(Debug, Clone, PartialEq)]
pub struct Search {
    /// The tickets not asked about yet, the one asked about first.
    tickets: Vec<Ticket>,
    /// The songs that turned out to have no duel.
    gone: Vec<String>,
}

/// What the search comes to.
#[derive(Debug, Clone, PartialEq)]
pub enum Found<P> {
    Duel(P),
    /// The song has no duel any more (it is gone, say): on to the next ticket.
    Next(Search),
    /// No earned duel: the user gets one of any songs.
    Nothing,
}

impl Search {
    pub fn begin(model: &mut Model) -> Option<Self> {
        let tickets = tickets(model);
        if tickets.is_empty() {
            set_tickets(model, []);
            return None;
        }
        Some(Self { tickets, gone: Vec::new() })
    }

    /// The song that needs an opponent.
    pub fn song(&self) -> &str {
        &self.tickets[0].song
    }

    /// The core's answer. When it has failed, the tickets stay for another time. At the end of the
    /// search only those without a duel go: one earned or used up meanwhile is as it was saved.
    pub fn answered<P>(mut self, pair: Result<Option<P>, String>, model: &mut Model) -> Found<P> {
        if matches!(pair, Ok(None)) {
            self.gone.push(self.tickets.remove(0).song);
            if !self.tickets.is_empty() {
                return Found::Next(self);
            }
        }
        let mut tickets = tickets(model);
        tickets.retain(|ticket| !self.gone.contains(&ticket.song));
        set_tickets(model, tickets);
        pair.ok().flatten().map_or(Found::Nothing, Found::Duel)
    }
}

/// What the core picks the next ticket's song by; answered by [`Invites::picked`].
#[derive(Debug, Clone, PartialEq)]
pub struct Pick {
    pub candidates: Vec<Candidate>,
    /// Songs that have a ticket already.
    pub taken: Vec<String>,
}

/// Earns the tickets.
#[derive(Debug, Clone, Default)]
pub struct Invites {
    is_picking: bool,
}

impl Invites {
    /// At the start of the application: the saved tickets are put in order.
    pub fn start(&mut self, model: &mut Model) {
        let tickets = tickets(model);
        set_tickets(model, tickets);
    }

    /// `song` was heard to its end at `now`, milliseconds since 1970.
    pub fn full_listen(&mut self, song: &str, now: i64, model: &mut Model) -> Option<Pick> {
        if song.is_empty() || !model.local_storage().get("duels").is_some_and(Json::is_truthy) {
            return None;
        }
        // Full listens for a ticket.
        let needed = match saved(model, "frequency").and_then(Json::as_str) {
            Some("off") => return None,
            Some("rare") => 10.0,
            Some("frequent") => 2.0,
            _ => 5.0,
        };
        let listens = saved(model, "listensSinceInvite").and_then(Json::as_f64).unwrap_or(0.0) + 1.0;
        let mut candidates: Vec<Candidate> = list(model, "duelAnchorCandidates")
            .iter()
            .filter_map(|entry| song_at(entry, "songId", "listenedAt"))
            .filter(|(candidate, _)| candidate != song)
            .map(|(song, listened_at)| Candidate { song, listened_at })
            .collect();
        candidates.push(Candidate { song: song.to_owned(), listened_at: now as f64 });
        Self::count(model, listens, &candidates);
        if listens < needed || self.is_picking {
            return None;
        }
        let tickets = tickets(model);
        if tickets.len() >= MAX_TICKETS {
            Self::count(model, 0.0, &[]);
            return None;
        }
        self.is_picking = true;
        Some(Pick { candidates, taken: tickets.into_iter().map(|ticket| ticket.song).collect() })
    }

    /// The song the core has picked, if any; with `None` too when it has failed.
    pub fn picked(&mut self, song: Option<&str>, now: i64, model: &mut Model) {
        if let Some(song) = song.filter(|song| !song.is_empty()) {
            let mut tickets = tickets(model);
            if tickets.iter().all(|ticket| ticket.song != song) {
                tickets.push(Ticket { song: song.to_owned(), earned_at: now as f64 });
                set_tickets(model, tickets);
            }
        }
        self.is_picking = false;
        Self::count(model, 0.0, &[]);
    }

    fn count(model: &mut Model, listens: f64, candidates: &[Candidate]) {
        let to_json = |candidate: &Candidate| {
            let mut entry = Object::new();
            entry.insert("songId", Json::String(candidate.song.clone()));
            entry.insert("listenedAt", Json::Number(candidate.listened_at));
            Json::Object(entry)
        };
        model.save("duels", "listensSinceInvite", Json::Number(listens));
        model.save("duels", "duelAnchorCandidates", Json::Array(candidates.iter().map(to_json).collect()));
    }
}
