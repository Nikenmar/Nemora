//! When to sync, by the clock and by what happens to the library.
//!
//! - A few seconds after the start, and every five minutes it is asked whether there is anything new.
//! - What the user changed by hand (a playlist, a heart, a tier) goes out after a minute of quiet.
//! - What was played goes out when nothing has happened for five minutes, and every fifteen while
//!   the music goes on, so another device is never far behind even if this one is just switched off.
//! - After a failure the pauses grow, up to half an hour.
//!
//! What goes out is always everything the storage has not, so a sync that did not happen is made good
//! by the next.

/// Milliseconds.
const SECOND: i64 = 1000;
const MINUTE: i64 = 60 * SECOND;
const ASK: i64 = 5 * MINUTE;
/// Asked again when the user comes back to the window, unless it was only now.
const LOOK_BACK: i64 = 15 * SECOND;
const QUIET: i64 = MINUTE;
const PAUSE: i64 = 5 * MINUTE;
const LONGEST: i64 = 15 * MINUTE;
const AGAIN: [i64; 5] = [MINUTE, 2 * MINUTE, 5 * MINUTE, 10 * MINUTE, 30 * MINUTE];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Turn {
    Rest,
    /// See what the library has that the storage has not, and tell it with [`Rhythm::counted`].
    Count,
    /// Ask the storage whether it has moved.
    Ask,
    Sync,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Rhythm {
    asked: i64,
    revision: u64,
    /// The first and the last change since everything was last sent.
    since: Option<(i64, i64)>,
    /// Whether the user's own work is among them; `None` until it is counted.
    has_edits: Option<bool>,
    failures: usize,
    /// Not before this.
    again: Option<i64>,
    /// Something only the user can mend.
    is_stuck: bool,
}

impl Rhythm {
    /// A first sync as soon as the start is over, in `settles_in`.
    pub fn new(now: i64, revision: u64, settles_in: i64) -> Self {
        Self {
            asked: now,
            revision,
            since: None,
            has_edits: None,
            failures: 0,
            again: Some(now + settles_in),
            is_stuck: false,
        }
    }

    /// `revision` grows with every change of the library.
    pub fn turn(&mut self, now: i64, revision: u64) -> Turn {
        if revision != self.revision {
            self.revision = revision;
            self.since = Some((self.since.map_or(now, |(first, _)| first), now));
            self.has_edits = None;
        }
        // The clock was set back.
        if now < self.asked || self.since.is_some_and(|(first, _)| now < first) {
            self.asked = now;
            self.since = self.since.map(|_| (now, now));
        }
        if self.is_stuck {
            return Turn::Rest;
        }
        if let Some(again) = self.again {
            return if now >= again || again - now > LONGEST * 2 { Turn::Sync } else { Turn::Rest };
        }
        if let Some((first, last)) = self.since {
            if now - first >= LONGEST || now - last >= PAUSE {
                return Turn::Sync;
            }
            if now - last >= QUIET {
                match self.has_edits {
                    None => return Turn::Count,
                    Some(true) => return Turn::Sync,
                    Some(false) => {}
                }
            }
        }
        if now - self.asked >= ASK { Turn::Ask } else { Turn::Rest }
    }

    /// What was found unsent: nothing, or something with the user's own work in it or not.
    pub fn counted(&mut self, unsent: Option<bool>) {
        self.has_edits = unsent;
        if unsent.is_none() {
            self.since = None;
        }
    }

    /// The storage was asked, and has nothing new.
    pub fn asked(&mut self, now: i64) {
        self.asked = now;
    }

    /// Everything is on both sides; `revision` is the library's before it, so what changed meanwhile
    /// is looked at again.
    pub fn synced(&mut self, now: i64, revision: u64) {
        *self = Self { again: None, asked: now, ..Self::new(now, revision, 0) };
    }

    /// It will pass, or only the user can mend it.
    pub fn failed(&mut self, now: i64, will_pass: bool) {
        self.is_stuck = !will_pass;
        self.again = Some(now + AGAIN[self.failures.min(AGAIN.len() - 1)]);
        self.failures += 1;
    }

    /// The user is back at the window, or the network is.
    pub fn wake(&mut self, now: i64) {
        if self.again.is_some() {
            // Not while everything else starts.
            if self.failures > 0 {
                self.again = Some(now);
            }
        } else if now - self.asked >= LOOK_BACK {
            self.asked = now - ASK;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The turns of so many minutes, a step of five seconds, with the library changing at `changes`
    /// (seconds) and holding edits or not.
    fn turns(minutes: i64, changes: &[i64], has_edits: bool) -> Vec<(i64, Turn)> {
        let mut rhythm = Rhythm::new(0, 0, 5 * SECOND);
        rhythm.synced(0, 0);
        let mut out = Vec::new();
        for now in (0..minutes * 60).step_by(5) {
            let revision = changes.iter().filter(|at| **at <= now).count() as u64;
            let turn = rhythm.turn(now * SECOND, revision);
            match turn {
                Turn::Rest => continue,
                Turn::Count => rhythm.counted((revision > 0).then_some(has_edits)),
                Turn::Ask => rhythm.asked(now * SECOND),
                Turn::Sync => rhythm.synced(now * SECOND, revision),
            }
            out.push((now, turn));
        }
        out
    }

    #[test]
    fn a_quiet_library_is_only_asked_about() {
        assert_eq!(turns(16, &[], false), [(300, Turn::Ask), (600, Turn::Ask), (900, Turn::Ask)]);
    }

    #[test]
    fn an_edit_goes_out_after_a_minute_of_quiet() {
        assert_eq!(turns(3, &[10, 20, 40], true), [(100, Turn::Count), (100 + 5, Turn::Sync)]);
    }

    #[test]
    fn plays_go_out_every_fifteen_minutes_and_after_the_last() {
        let songs: Vec<i64> = (0..11).map(|n| 10 + n * 200).collect();
        let syncs: Vec<i64> =
            turns(50, &songs, false).into_iter().filter(|(_, t)| *t == Turn::Sync).map(|(at, _)| at).collect();
        // The first of them at 10 s, the last at 2010 s.
        assert_eq!(syncs, [910, 1910, 2310]);
    }

    #[test]
    fn it_begins_with_a_sync_and_waits_longer_after_every_failure() {
        let mut rhythm = Rhythm::new(0, 0, 5 * SECOND);
        assert_eq!(rhythm.turn(0, 0), Turn::Rest);
        let mut tries = Vec::new();
        for now in (0..100 * 60).step_by(5) {
            if rhythm.turn(now * SECOND, 0) == Turn::Sync {
                tries.push(now);
                rhythm.failed(now * SECOND, true);
            }
        }
        assert_eq!(tries, [5, 65, 185, 485, 1085, 2885, 4685]);
        rhythm.wake(6000 * SECOND);
        assert_eq!(rhythm.turn(6000 * SECOND, 0), Turn::Sync);
        rhythm.failed(6000 * SECOND, false);
        assert_eq!(rhythm.turn(90_000 * SECOND, 1), Turn::Rest, "the user has to sign in first");
    }

    #[test]
    fn coming_back_asks_at_once_but_not_in_the_middle_of_a_start() {
        let mut rhythm = Rhythm::new(0, 0, 5 * SECOND);
        rhythm.wake(SECOND);
        assert_eq!(rhythm.turn(SECOND, 0), Turn::Rest);
        assert_eq!(rhythm.turn(5 * SECOND, 0), Turn::Sync);
        rhythm.synced(6 * SECOND, 0);
        rhythm.wake(20 * SECOND);
        assert_eq!(rhythm.turn(20 * SECOND, 0), Turn::Rest, "it was asked only now");
        rhythm.wake(21 * SECOND);
        assert_eq!(rhythm.turn(21 * SECOND, 0), Turn::Ask);
    }

    #[test]
    fn a_clock_set_back_does_not_stop_it() {
        let mut rhythm = Rhythm::new(0, 0, 5 * SECOND);
        rhythm.synced(1_000_000 * SECOND, 0);
        assert_eq!(rhythm.turn(0, 0), Turn::Rest);
        assert_eq!(rhythm.turn(ASK, 0), Turn::Ask);
        let mut rhythm = Rhythm::new(1_000_000 * SECOND, 0, 5 * SECOND);
        assert_eq!(rhythm.turn(0, 0), Turn::Sync);
    }
}
