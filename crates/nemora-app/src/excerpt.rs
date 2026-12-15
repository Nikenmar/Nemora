//! Nonvisual playback rules of EloDuelPrompt and SongGuessrPlayer.
//! The view resolves song ids to paths and submits the effects to the excerpt voice.
//! A Start replaces the old voice. Pause the main song only if requested and still playing.
//! There is deliberately no effect that resumes it.

use crate::guessr::SNIPPETS;

/// A bounded start asks the voice for a snippet with its outer fades. A duel plays dry to EOF.
/// Read the current main volume and mute setting at each start.
#[derive(Debug, Clone, PartialEq)]
pub enum Effect {
    None,
    Stop,
    Start { token: u64, song_id: String, start: f64, length: Option<f64>, pause_main: bool },
    Volume { percent: f64, muted: bool },
}

/// Whether the active preview is loading, playing, or finished.
#[derive(Default, Debug, PartialEq, Eq, Clone, Copy)]
pub enum Phase {
    #[default]
    Idle,
    Preparing,
    Playing,
    Finished,
}

struct Round {
    request: u64,
    song_id: String,
    length: f64,
    offset: Option<f64>,
    pending: bool,
    checked_main: bool,
}

/// One audition slot shared by the two duel sides or by successive plays of a Guessr round.
#[derive(Default)]
pub struct Audition {
    sequence: u64,
    round: Option<Round>,
    active: Option<(u64, String)>,
    phase: Phase,
    position: f64,
}

impl Audition {
    /// Current play state, including a play waiting for analysis.
    pub fn phase(&self) -> Phase {
        self.phase
    }

    /// Audible progress within the unlocked rung, or absolute file seconds for a duel.
    pub fn position(&self) -> f64 {
        self.position
    }

    /// The side which Space should audition next, starting on the left.
    pub fn next_side<'a>(&self, left: &'a str, right: &'a str) -> &'a str {
        if self.active.as_ref().is_some_and(|(_, id)| id == left) { right } else { left }
    }

    /// A second click on the same side stops it. Switching sides starts the new file at 33%.
    pub fn duel(&mut self, id: &str, duration: f64) -> Effect {
        if self.round.is_none() && self.active.as_ref().is_some_and(|(_, song)| song == id) {
            return self.stop();
        }
        self.round = None;
        let start = if duration.is_finite() && duration > 0.0 { duration * 0.33 } else { 0.0 };
        self.start(id.to_owned(), start, None, true)
    }

    fn start(&mut self, song_id: String, start: f64, length: Option<f64>, pause_main: bool) -> Effect {
        self.sequence += 1;
        let token = self.sequence;
        self.active = Some((token, song_id.clone()));
        self.phase = Phase::Preparing;
        self.position = 0.0;
        Effect::Start { token, song_id, start, length, pause_main }
    }

    /// Starts measuring a fresh round. Pass the returned request number back to analysed.
    pub fn begin_round(&mut self, id: &str) -> (u64, Effect) {
        let stop = self.stop();
        self.sequence += 1;
        self.round = Some(Round {
            request: self.sequence,
            song_id: id.to_owned(),
            length: SNIPPETS[0],
            offset: None,
            pending: false,
            checked_main: false,
        });
        (self.sequence, stop)
    }

    /// Completes analysis. Supply the first favourite moment only when the player enabled that option.
    pub fn analysed(&mut self, request: u64, silence: f64, moment_ms: Option<i64>) -> Effect {
        let Some(round) = &mut self.round else { return Effect::None };
        if round.request != request || round.offset.is_some() {
            return Effect::None;
        }
        let offset = silence.max(moment_ms.unwrap_or_default() as f64 / 1000.0);
        // The browser skips seeking when the lead-in would start within 10 ms of the head.
        // Keep its lead-in, even on that path.
        let lead = offset.clamp(0.0, 0.008);
        round.offset = Some(if offset - lead > 0.01 { offset } else { lead });
        if round.pending { self.play() } else { Effect::None }
    }

    /// A press always replays from the start. Presses during analysis coalesce into one pending play.
    pub fn play(&mut self) -> Effect {
        let Some(round) = &mut self.round else { return Effect::None };
        let Some(offset) = round.offset else {
            self.phase = Phase::Preparing;
            round.pending = true;
            return Effect::None;
        };
        round.pending = false;
        let pause_main = !std::mem::replace(&mut round.checked_main, true);
        let id = round.song_id.clone();
        let length = round.length;
        self.start(id, offset, Some(length), pause_main)
    }

    /// A wrong guess or skip changes the rung and cancels a queued play as well as a running one.
    pub fn attempts(&mut self, count: usize) -> Effect {
        let Some(round) = &mut self.round else { return Effect::None };
        let Some(&length) = SNIPPETS.get(count) else { return self.dismiss() };
        if length == round.length {
            return Effect::None;
        }
        round.length = length;
        self.stop()
    }

    /// Guessr follows the main slider during playback. A duel snapshots it at the start.
    pub fn volume(&self, percent: f64, muted: bool) -> Effect {
        if self.active.is_some() && self.round.is_some() { Effect::Volume { percent, muted } } else { Effect::None }
    }

    /// Updates the bar from the voice's file time. The lead-in and release do not move it.
    pub fn progress(&mut self, token: u64, seconds: f64) {
        if self.active.as_ref().is_some_and(|(t, _)| *t == token) {
            self.phase = Phase::Playing;
            self.position = match &self.round {
                Some(round) => (seconds - round.offset.unwrap_or_default()).clamp(0.0, round.length),
                None => seconds,
            };
        }
    }

    /// Natural completion fills a rung. A failure or stop resets it. Replaced plays cannot end a replay.
    pub fn ended(&mut self, token: u64, failed: bool) {
        if !self.active.as_ref().is_some_and(|(t, _)| *t == token) {
            return;
        }
        self.active = None;
        if let Some(round) = &self.round
            && !failed
        {
            self.phase = Phase::Finished;
            self.position = round.length;
        } else {
            self.phase = Phase::Idle;
            self.position = 0.0;
        }
    }

    /// Minimize, vote, skip a duel, change pair, switch tournament view or receive a stop signal.
    pub fn stop(&mut self) -> Effect {
        if let Some(round) = &mut self.round {
            round.pending = false;
        }
        self.position = 0.0;
        self.phase = Phase::Idle;
        if self.active.take().is_some() { Effect::Stop } else { Effect::None }
    }

    /// Close the game or reveal the result. Late analysis can no longer start playback.
    pub fn dismiss(&mut self) -> Effect {
        self.round = None;
        self.stop()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn duel_switches_replace_and_a_same_side_click_stops() {
        let mut a = Audition::default();
        assert_eq!(a.next_side("a", "b"), "a");
        let Effect::Start { token: first, start, length: None, pause_main: true, .. } = a.duel("a", 100.0) else {
            panic!()
        };
        assert_eq!(start, 33.0);
        assert_eq!(a.next_side("a", "b"), "b");
        let Effect::Start { token: second, start, .. } = a.duel("b", f64::NAN) else { panic!() };
        assert_eq!(start, 0.0);
        a.ended(first, true);
        a.progress(first, 99.0);
        assert_eq!(a.phase(), Phase::Preparing);
        a.progress(second, 0.1);
        assert_eq!(a.phase(), Phase::Playing);
        assert_eq!(a.volume(10.0, true), Effect::None);
        assert_eq!(a.duel("b", 80.0), Effect::Stop);
        assert_eq!(a.stop(), Effect::None);
        a.duel("a", 30.0);
        assert_eq!(a.stop(), Effect::Stop);
    }

    #[test]
    fn pending_plays_belong_to_one_round_and_one_rung() {
        let mut a = Audition::default();
        let (old, _) = a.begin_round("first");
        assert_eq!(a.play(), Effect::None);
        let (request, _) = a.begin_round("second");
        a.play();
        a.play();
        assert_eq!(a.analysed(old, 2.0, None), Effect::None);
        assert_eq!(a.phase(), Phase::Preparing);
        a.attempts(1);
        assert_eq!(a.analysed(request, 1.0, Some(4100)), Effect::None);
        let Effect::Start { token, start, length: Some(0.5), pause_main: true, .. } = a.play() else { panic!() };
        assert_eq!(start, 4.1);
        a.progress(token, 4.092);
        assert_eq!(a.position(), 0.0);
        a.progress(token, 4.615);
        assert_eq!(a.position(), 0.5);
        assert_eq!(a.volume(12.0, true), Effect::Volume { percent: 12.0, muted: true });
        let Effect::Start { token: replay, pause_main: false, .. } = a.play() else { panic!() };
        a.ended(token, false);
        assert_eq!(a.phase(), Phase::Preparing);
        a.ended(replay, false);
        assert_eq!(a.phase(), Phase::Finished);
        assert_eq!(a.position(), 0.5);
        a.play();
        assert_eq!(a.attempts(2), Effect::Stop);
        assert_eq!(a.position(), 0.0);
        assert!(matches!(a.play(), Effect::Start { length: Some(1.0), pause_main: false, .. }));
        assert_eq!(a.attempts(6), Effect::Stop);
        assert_eq!(a.play(), Effect::None);
    }

    #[test]
    fn analysis_releases_one_press_and_obeys_the_seek_threshold() {
        for (offset, expected) in [(0.004, 0.004), (0.012, 0.008), (0.019, 0.019), (2.0, 2.0)] {
            let mut a = Audition::default();
            let (request, _) = a.begin_round("s");
            a.play();
            a.play();
            let Effect::Start { token, start, length: Some(0.1), .. } = a.analysed(request, offset, Some(1)) else {
                panic!()
            };
            assert_eq!(start, expected);
            assert_eq!(a.analysed(request, 0.0, None), Effect::None);
            a.ended(token, true);
            assert_eq!(a.phase(), Phase::Idle);
            a.begin_round("s");
            a.play();
            a.dismiss();
            assert_eq!(a.analysed(request + 2, 3.0, None), Effect::None);
        }
    }
}
