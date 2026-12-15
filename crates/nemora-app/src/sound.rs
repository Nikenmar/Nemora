//! Slowed and reverb: the sound the panel sets, the sound of a version while it plays and a song's
//! own sound (`other/soundEffects.ts`, `other/songSound.ts` and `other/soundTag.ts` of 3.0.5), and
//! what each is called.

use std::collections::HashMap;

use crate::json::{self, Json, Object};
use crate::player::ReverbSize;

/// How far the speed goes either way, in semitones.
pub const RANGE: f64 = 12.0;
/// The reverb of the "+ Reverb" chip, in a hall.
pub const REVERB_CHIP: f64 = 0.35;

/// How the panel shows the speed.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Unit {
    #[default]
    Semitones,
    Factor,
    Percent,
}

impl Unit {
    fn name(self) -> &'static str {
        match self {
            Unit::Semitones => "st",
            Unit::Factor => "x",
            Unit::Percent => "%",
        }
    }
}

impl ReverbSize {
    pub fn name(self) -> &'static str {
        match self {
            ReverbSize::Room => "room",
            ReverbSize::Hall => "hall",
            ReverbSize::Vast => "vast",
        }
    }

    /// The size of this name; a hall for any other.
    pub fn named(name: &str) -> Self {
        match name {
            "room" => ReverbSize::Room,
            "vast" => ReverbSize::Vast,
            _ => ReverbSize::Hall,
        }
    }
}

/// How a song is played. The speed takes the pitch with it, as a turntable does, unless
/// `keep_pitch` is set; the reverb is added to the dry sound.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Sound {
    pub semitones: f64,
    pub keep_pitch: bool,
    /// 0 (none) to 1.
    pub reverb: f64,
    pub size: ReverbSize,
}

impl Default for Sound {
    fn default() -> Self {
        Self::ORIGINAL
    }
}

/// What the engine is given for a sound.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Applied {
    /// The speed with the pitch going with it.
    pub varispeed: f64,
    /// The speed with the pitch kept; the saved `playback.playbackRate` follows it.
    pub speed: f64,
    pub reverb: f64,
    pub size: ReverbSize,
}

pub fn factor_of(semitones: f64) -> f64 {
    (semitones / 12.0).exp2()
}

pub fn semitones_of(factor: f64) -> f64 {
    12.0 * factor.log2()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Preset {
    UltraSlowed,
    SuperSlowed,
    Slowed,
    Original,
    SpedUp,
    Nightcore,
}

impl Preset {
    pub const ALL: [Preset; 6] =
        [Preset::UltraSlowed, Preset::SuperSlowed, Preset::Slowed, Preset::Original, Preset::SpedUp, Preset::Nightcore];

    pub fn semitones(self) -> f64 {
        match self {
            Preset::UltraSlowed => -6.0,
            Preset::SuperSlowed => -4.0,
            Preset::Slowed => -2.0,
            Preset::Original => 0.0,
            Preset::SpedUp => 2.0,
            Preset::Nightcore => 4.0,
        }
    }

    /// The key of its name.
    pub fn label(self) -> &'static str {
        match self {
            Preset::UltraSlowed => "sound.preset.ultraSlowed",
            Preset::SuperSlowed => "sound.preset.superSlowed",
            Preset::Slowed => "sound.preset.slowed",
            Preset::Original => "sound.preset.original",
            Preset::SpedUp => "sound.preset.spedUp",
            Preset::Nightcore => "sound.preset.nightcore",
        }
    }
}

impl Sound {
    pub const ORIGINAL: Sound = Sound { semitones: 0.0, keep_pitch: false, reverb: 0.0, size: ReverbSize::Hall };

    pub fn is_original(&self) -> bool {
        self.semitones.abs() <= 1e-9 && self.reverb <= 0.0
    }

    pub fn applied(&self) -> Applied {
        let factor = factor_of(self.semitones);
        let (varispeed, speed) = if self.keep_pitch { (1.0, factor) } else { (factor, 1.0) };
        Applied { varispeed, speed, reverb: self.reverb, size: self.size }
    }

    pub fn preset(&self) -> Option<Preset> {
        Preset::ALL.into_iter().find(|preset| (preset.semitones() - self.semitones).abs() < 1e-6)
    }

    /// The tag beside a title that says how it sounds: `Slowed + Reverb`, `Nightcore`; `None` for
    /// the original.
    pub fn tag(&self) -> Option<String> {
        let reverb = self.reverb > 0.001;
        match speed_tag(self.semitones) {
            Some(speed) if reverb => Some(format!("{speed} + Reverb")),
            Some(speed) => Some(speed.to_owned()),
            None => reverb.then(|| "Reverb".to_owned()),
        }
    }

    /// The effect's name in the panel: the preset's (which `preset_name` translates) or the speed,
    /// and `Reverb` with it. Empty when nothing is on.
    pub fn effect_name(&self, preset_name: impl FnOnce(Preset) -> String) -> String {
        if self.is_original() {
            return String::new();
        }
        let speed = match self.preset() {
            Some(preset) if preset != Preset::Original => preset_name(preset),
            _ if self.semitones.abs() > 1e-9 => speed_label(self.semitones, Unit::Semitones),
            _ => String::new(),
        };
        match (speed.is_empty(), self.reverb > 0.0) {
            (false, true) => format!("{speed} + Reverb"),
            (true, true) => "Reverb".to_owned(),
            _ => speed,
        }
    }

    fn to_json(self) -> Object {
        let mut saved = Object::new();
        saved.insert("semitones", Json::Number(self.semitones));
        saved.insert("keepPitch", Json::Bool(self.keep_pitch));
        saved.insert("reverb", Json::Number(self.reverb));
        saved.insert("size", Json::String(self.size.name().to_owned()));
        saved
    }

    pub(crate) fn from_json(saved: &Json) -> Self {
        let number = |key| saved.get(key).and_then(Json::as_f64);
        Self {
            semitones: number("semitones").unwrap_or(0.0),
            keep_pitch: saved.get("keepPitch").and_then(Json::as_bool).unwrap_or(false),
            reverb: number("reverb").unwrap_or(0.0),
            size: ReverbSize::named(saved.get("size").and_then(Json::as_str).unwrap_or("")),
        }
    }
}

/// How a speed reads in a unit.
pub fn speed_label(semitones: f64, unit: Unit) -> String {
    let factor = factor_of(semitones);
    match unit {
        Unit::Factor => format!("{factor:.3}x"),
        Unit::Percent => format!("{}{:.1} %", if factor >= 1.0 { "+" } else { "" }, (factor - 1.0) * 100.0),
        Unit::Semitones => {
            // To a tenth, halves up, as JavaScript rounds; never a negative zero.
            let rounded = (semitones * 10.0 + 0.5).floor() / 10.0 + 0.0;
            format!("{}{rounded:.1} st", if rounded > 0.0 { "+" } else { "" })
        }
    }
}

/// The names of the speeds by their step, the fast ones and the slow ones.
const SPEEDS: [(f64, &str, &str); 7] = [
    (12.0, "Omega Sped Up", "Omega Slowed"),
    (10.0, "Absolute Sped Up", "Absolute Slowed"),
    (8.0, "Extreme Sped Up", "Extreme Slowed"),
    (6.0, "Ultra Nightcore", "Ultra Slowed"),
    (4.0, "Nightcore", "Super Slowed"),
    (2.0, "Sped Up", "Slowed"),
    (1.0, "Light Sped Up", "Light Slowed"),
];

/// The speed's name: the step it is nearest at or past (half a tone short counts); nothing within
/// half a tone of the original.
pub fn speed_tag(semitones: f64) -> Option<&'static str> {
    let amount = semitones.abs();
    if amount < 0.5 {
        return None;
    }
    let (_, fast, slow) = SPEEDS.iter().find(|(step, ..)| amount + 0.5 >= *step)?;
    Some(if semitones > 0.0 { fast } else { slow })
}

/// Whether a version got this name by itself, rather than from the user.
fn is_automatic(name: &str) -> bool {
    let name = name.trim();
    let speed = name.strip_suffix(" + Reverb").unwrap_or(name);
    name == "Reverb" || speed == "Original" || SPEEDS.iter().any(|(_, fast, slow)| speed == *fast || speed == *slow)
}

/// A version's tag: its sound's, unless the user gave it a name of their own.
pub fn version_tag(name: &str, sound: &Sound) -> String {
    if is_automatic(name) { sound.tag().unwrap_or_else(|| name.to_owned()) } else { name.to_owned() }
}

/// The file a song with a sound is saved to: `Title (Name).wav`, without what Windows refuses.
pub fn file_name(title: &str, name: &str) -> String {
    without_refused(&format!("{title} ({name})")) + ".wav"
}

/// A file's name without the signs Windows refuses.
pub fn without_refused(name: &str) -> String {
    name.replace(['\\', '/', ':', '*', '?', '"', '<', '>', '|'], "_")
}

/// Whose sound the panel shows and edits while it is heard instead of the panel's own.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Owner {
    /// A version: a row of its own.
    Version(i64),
    /// The song itself, switched to a sound.
    Song,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Playing {
    pub owner: Owner,
    pub name: String,
    pub sound: Sound,
    /// The panel has changed it since it began; saving it keeps the change.
    pub is_changed: bool,
}

/// A change of some of a sound.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Change {
    pub semitones: Option<f64>,
    pub keep_pitch: Option<bool>,
    pub reverb: Option<f64>,
    pub size: Option<ReverbSize>,
}

impl Change {
    /// `sound` with this changed.
    pub fn over(self, sound: Sound) -> Sound {
        Sound {
            semitones: self.semitones.unwrap_or(sound.semitones),
            keep_pitch: self.keep_pitch.unwrap_or(sound.keep_pitch),
            reverb: self.reverb.unwrap_or(sound.reverb),
            size: self.size.unwrap_or(sound.size),
        }
    }
}

/// The song of a row's id (`<song>`, `<song>:<variant>` or `<song>:v<version>`).
pub fn song_of(view_id: &str) -> &str {
    view_id.split(':').next().unwrap_or(view_id)
}

/// Every sound there is to hear: the panel's, the playing version's and the songs' own.
///
/// After any change the owner gives the engine [`SoundBoard::heard`]`.applied()`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SoundBoard {
    panel: Sound,
    pub unit: Unit,
    playing: Option<Playing>,
    own: HashMap<String, Sound>,
}

impl SoundBoard {
    /// The board at a start: the panel as it was saved (the text of the key `nemora.sound`). With
    /// none saved, a saved playback speed of before the panel becomes Keep pitch at that speed.
    pub fn new(saved: Option<&str>, playback_rate: f64) -> Self {
        let saved = saved.and_then(|text| json::parse(text).ok()).filter(Json::is_truthy);
        let (panel, unit) = match &saved {
            Some(saved) => {
                let unit = match saved.get("unit").and_then(Json::as_str) {
                    Some("x") => Unit::Factor,
                    Some("%") => Unit::Percent,
                    _ => Unit::Semitones,
                };
                (Sound::from_json(saved), unit)
            }
            None if playback_rate > 0.0 && playback_rate != 1.0 => {
                let semitones = semitones_of(playback_rate);
                (Sound { keep_pitch: true, semitones, ..Sound::ORIGINAL }, Unit::default())
            }
            None => (Sound::ORIGINAL, Unit::default()),
        };
        Self { panel, unit, playing: None, own: HashMap::new() }
    }

    /// What is saved under `nemora.sound`, to be written after a change of the panel's own sound.
    pub fn saved_text(&self) -> String {
        let mut saved = self.panel.to_json();
        saved.insert("unit", Json::String(self.unit.name().to_owned()));
        Json::Object(saved).stringify()
    }

    pub fn panel(&self) -> &Sound {
        &self.panel
    }

    pub fn playing(&self) -> Option<&Playing> {
        self.playing.as_ref()
    }

    /// The sound heard now: the playing version's, or else the panel's.
    pub fn heard(&self) -> &Sound {
        self.playing.as_ref().map_or(&self.panel, |playing| &playing.sound)
    }

    /// The tag of what plays now, `None` for the original sound.
    pub fn tag(&self) -> Option<String> {
        match &self.playing {
            Some(playing) if !playing.is_changed && !is_automatic(&playing.name) => Some(playing.name.clone()),
            _ => self.heard().tag(),
        }
    }

    /// The panel sets the sound: the playing version's while one plays, or else its own. Answers
    /// whether it was its own, which is saved.
    pub fn set(&mut self, change: Change) -> bool {
        if let Some(playing) = &mut self.playing {
            playing.sound = change.over(playing.sound);
            playing.is_changed = true;
            return false;
        }
        self.panel = change.over(self.panel);
        true
    }

    /// The playback speed of the settings page was changed: what is heard follows it as Keep pitch
    /// at that speed. Answers as [`SoundBoard::set`]; nothing changes when it is heard already.
    pub fn set_playback_rate(&mut self, rate: f64) -> bool {
        let rate = if rate > 0.0 { rate } else { 1.0 };
        if (rate - self.heard().applied().speed).abs() < 1e-9 {
            return false;
        }
        self.set(Change { semitones: Some(semitones_of(rate)), keep_pitch: Some(true), ..Change::default() })
    }

    /// Another song plays: with the sound of its version if it is one, with the one it was
    /// switched to, or with the panel's.
    pub fn song_started(&mut self, view_id: &str, version: Option<(i64, &str, Sound)>) {
        self.playing = match version {
            Some((id, name, sound)) => {
                Some(Playing { owner: Owner::Version(id), name: name.to_owned(), sound, is_changed: false })
            }
            None => self.own_of(view_id).map(|sound| Playing {
                owner: Owner::Song,
                name: own_name(sound),
                sound: *sound,
                is_changed: false,
            }),
        };
    }

    /// The panel's sound is heard again: what played is gone.
    pub fn nothing_plays(&mut self) {
        self.playing = None;
    }

    /// The change of the playing version has been saved.
    pub fn playing_saved(&mut self) {
        if let Some(playing) = &mut self.playing {
            playing.is_changed = false;
        }
    }

    // ----- a song's own sound --------------------------------------------------------------------

    /// The sound the song was switched to.
    pub fn own_of(&self, view_id: &str) -> Option<&Sound> {
        self.own.get(song_of(view_id))
    }

    /// The library's sounds, read at a start.
    pub fn set_all_own(&mut self, own: HashMap<String, Sound>) {
        self.own = own;
    }

    /// Switches the song to a sound, or back to the original with `None`. `playing` is the row that
    /// plays when it is not a version: the sound is heard at once if it is the same song.
    pub fn switch(&mut self, view_id: &str, sound: Option<Sound>, playing: Option<&str>) {
        let song = song_of(view_id);
        match sound {
            Some(sound) => drop(self.own.insert(song.to_owned(), sound)),
            None => drop(self.own.remove(song)),
        }
        if playing.is_some_and(|row| song_of(row) == song) {
            self.song_started(view_id, None);
        }
    }
}

/// A switched song's name is its sound's tag.
pub fn own_name(sound: &Sound) -> String {
    sound.tag().unwrap_or_else(|| "Original".to_owned())
}

/// The sounds on their way into the songs' files, one file at a time: quick presses never meet on
/// one file, and the last of them stays. A file another program holds is tried again at the next
/// song and as the application quits.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct FileWrites {
    waiting: Vec<(String, Option<Sound>)>,
    refused: Vec<(String, Option<Sound>)>,
    writing: Option<(String, Option<Sound>)>,
}

fn put(list: &mut Vec<(String, Option<Sound>)>, song: String, sound: Option<Sound>) {
    match list.iter_mut().find(|(s, _)| *s == song) {
        Some((_, waiting)) => *waiting = sound,
        None => list.push((song, sound)),
    }
}

/// A file to write now: the song and its sound, `None` to remove it.
pub type FileWrite = (String, Option<Sound>);

impl FileWrites {
    pub fn new() -> Self {
        Self::default()
    }

    /// A song's sound was chosen. Answers the write to begin, if none is under way.
    pub fn ask(&mut self, song: &str, sound: Option<Sound>) -> Option<FileWrite> {
        self.refused.retain(|(refused, _)| refused != song);
        put(&mut self.waiting, song.to_owned(), sound);
        self.begin()
    }

    /// The write under way has ended. Answers the next one.
    pub fn finished(&mut self, done: bool) -> Option<FileWrite> {
        if let Some((song, sound)) = self.writing.take()
            && !done
            && !self.waiting.iter().any(|(waiting, _)| *waiting == song)
        {
            put(&mut self.refused, song, sound);
        }
        self.begin()
    }

    /// Tries the refused files again; `write_files` is the setting, and without it they are let go.
    pub fn retry(&mut self, write_files: bool) -> Option<FileWrite> {
        for (song, sound) in std::mem::take(&mut self.refused) {
            if write_files && !self.waiting.iter().any(|(waiting, _)| *waiting == song) {
                self.waiting.push((song, sound));
            }
        }
        self.begin()
    }

    /// Whether every file has been written or has refused.
    pub fn is_idle(&self) -> bool {
        self.writing.is_none() && self.waiting.is_empty()
    }

    fn begin(&mut self) -> Option<FileWrite> {
        if self.writing.is_some() || self.waiting.is_empty() {
            return None;
        }
        self.writing = Some(self.waiting.remove(0));
        self.writing.clone()
    }
}

/// Headphone correction (`other/headphoneCorrection.ts`): the profile is kept as its text, under
/// the key `nemora.correction`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Correction {
    pub is_on: bool,
    /// The headphones, and who measured them.
    pub name: String,
    pub source: String,
    pub profile: String,
}

impl Correction {
    pub fn from_saved(saved: Option<&str>) -> Self {
        let saved = saved.and_then(|text| json::parse(text).ok()).unwrap_or(Json::Null);
        let text = |key| saved.get(key).and_then(Json::as_str).map(str::to_owned);
        let Some(profile) = text("text") else { return Self::default() };
        Self {
            is_on: saved.get("isOn").and_then(Json::as_bool).unwrap_or(false),
            name: text("name").unwrap_or_default(),
            source: text("source").unwrap_or_default(),
            profile,
        }
    }

    pub fn saved_text(&self) -> String {
        let mut saved = Object::new();
        saved.insert("isOn", Json::Bool(self.is_on));
        for (key, value) in [("name", &self.name), ("source", &self.source), ("text", &self.profile)] {
            saved.insert(key, Json::String(value.clone()));
        }
        Json::Object(saved).stringify()
    }

    /// The profile the engine is given; `None` turns the correction off.
    pub fn heard(&self) -> Option<&str> {
        Some(self.profile.as_str()).filter(|profile| self.is_on && !profile.is_empty())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(semitones: f64) -> Option<Sound> {
        Some(Sound { semitones, ..Sound::ORIGINAL })
    }

    #[test]
    fn files_are_written_one_at_a_time_and_the_last_press_stays() {
        let mut writes = FileWrites::new();
        assert_eq!(writes.ask("a", at(-2.0)), Some(("a".into(), at(-2.0))));
        assert_eq!(writes.ask("b", at(1.0)), None);
        assert_eq!(writes.ask("a", at(-4.0)), None);
        assert_eq!(writes.ask("a", None), None);
        assert_eq!(writes.finished(true), Some(("b".into(), at(1.0))));
        assert_eq!(writes.finished(true), Some(("a".into(), None)));
        assert_eq!(writes.finished(true), None);
        assert!(writes.is_idle());
    }

    #[test]
    fn a_refused_file_is_tried_again_unless_a_newer_press_replaced_it() {
        let mut writes = FileWrites::new();
        writes.ask("a", at(-2.0));
        assert_eq!(writes.finished(false), None);
        assert_eq!(writes.retry(true), Some(("a".into(), at(-2.0))));
        writes.ask("a", at(3.0));
        // The refusal of the old sound does not come back after the new one.
        assert_eq!(writes.finished(false), Some(("a".into(), at(3.0))));
        assert_eq!(writes.finished(true), None);
        assert_eq!(writes.retry(true), None);

        writes.ask("a", at(1.0));
        writes.finished(false);
        assert_eq!(writes.retry(false), None);
        assert_eq!(writes.retry(true), None);
    }

    #[test]
    fn a_correction_is_heard_only_when_it_is_on_and_has_a_profile() {
        let off = Correction::from_saved(None);
        assert_eq!(off, Correction::default());
        assert_eq!(Correction::from_saved(Some("{\"isOn\":true}")), off);
        let text = r#"{"isOn":true,"name":"HD 600","source":"oratory1990","text":"Preamp: -6 dB"}"#;
        let on = Correction::from_saved(Some(text));
        assert_eq!(on.heard(), Some("Preamp: -6 dB"));
        assert_eq!(on.saved_text(), text);
        assert_eq!(Correction { is_on: false, ..on }.heard(), None);
    }
}
