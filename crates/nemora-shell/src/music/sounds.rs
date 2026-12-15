//! The sounds that are kept: the headphone correction, a song's own sound in the library and in its
//! files (`other/songSound.ts`), and the versions (`other/versionMenu.tsx`).

use nemora_app::json::Json;
use nemora_app::playback::Playback;
use nemora_app::player::ReverbSize;
use nemora_app::sound::{Correction, FileWrite, Owner, Sound, song_of};
use nemora_app::version_menu::Act;
use nemora_core::song_sound::SongSound;
use nemora_core::versions::Version;
use tokio::runtime::Handle;

use super::Desk;
use crate::Host;
use crate::app::App;
use crate::commands::{Res, fail};
use crate::versions;

/// The key the headphone correction is saved under.
pub(super) const CORRECTION_KEY: &str = "nemora.correction";

impl<H: Host> Desk<H> {
    /// Headphone correction, heard at once and kept.
    pub fn set_correction(&mut self, correction: &Correction) -> Result<(), String> {
        self.save(CORRECTION_KEY, correction.saved_text());
        self.correct(correction)
    }

    pub(super) fn correct(&mut self, correction: &Correction) -> Result<(), String> {
        let profile = correction.heard().map(nemora_audio::parametric::parse).transpose().map_err(fail)?;
        self.player().map(|player| player.set_correction(profile))
    }

    /// Switches a song to a sound, or back to the original with `None`: in the library and, unless
    /// the user switched that off, in the song's files.
    pub fn switch_sound(&mut self, playback: &mut Playback, song: &str, sound: Option<Sound>) {
        playback.switch_sound(song, sound, self);
        let song = song_of(song).to_owned();
        let kept = (song.clone(), sound);
        self.write(move |host, runtime| {
            if let Err(error) = keep(host.app(), runtime, kept, false) {
                log::warn!("the song's sound was not kept in the library: {error}");
            }
        });
        if writes_files(playback) {
            let next = self.files.ask(&song, sound);
            self.write_file(next);
        }
    }

    /// Keeps the panel's change of what plays: in its version, or in the song switched to a sound.
    pub fn keep_sound(&mut self, playback: &mut Playback) {
        let Some(playing) = playback.sound().playing().cloned() else { return };
        let id = match playing.owner {
            Owner::Version(id) => id,
            Owner::Song => {
                let song = playback.model().song_id().to_owned();
                return self.switch_sound(playback, &song, Some(playing.sound));
            }
        };
        let inbox = self.inbox.clone();
        self.write(move |host, runtime| {
            let sound = version(playing.name, &playing.sound);
            match runtime.block_on(versions::version_update(host.clone(), host.app(), id, sound)) {
                Ok(()) => {
                    let _ = inbox.send(super::Message::Act(Box::new(|playback, _| playback.version_saved())));
                }
                Err(error) => log::error!("the version was not saved: {error}"),
            }
        });
    }

    /// Does what an item of the versions' menu does to the row `song`; what needs the window is
    /// handed back.
    pub fn do_version(&mut self, playback: &mut Playback, song: &str, act: Act) -> Option<Act> {
        match act {
            Act::Switch(sound) => self.switch_sound(playback, song, sound),
            Act::Make { name, sound } => {
                let song = song.to_owned();
                self.write(move |host, runtime| {
                    let work = versions::version_create(host.clone(), host.app(), song, version(name, &sound));
                    if let Err(error) = runtime.block_on(work) {
                        log::error!("the version was not made: {error}");
                    }
                });
            }
            Act::Remove(id) => {
                playback.version_removed(id);
                self.write(move |host, runtime| {
                    let work = versions::version_remove(host.clone(), host.app(), id);
                    if let Err(error) = runtime.block_on(work) {
                        log::error!("the version was not removed: {error}");
                    }
                });
            }
            act => return Some(act),
        }
        None
    }

    fn write_file(&self, next: Option<FileWrite>) {
        let Some(write) = next else { return };
        self.read(move |host, runtime| {
            let refused = keep(host.app(), runtime, write, true);
            let done = refused.as_ref().is_ok_and(Vec::is_empty);
            if let Err(error) = refused {
                log::warn!("the song's file was not written: {error}");
            }
            Box::new(move |_, desk| {
                let next = desk.files.finished(done);
                desk.write_file(next);
            })
        });
    }

    /// The files that another program held are tried again.
    pub(super) fn retry_files(&mut self, playback: &Playback) {
        let next = self.files.retry(writes_files(playback));
        self.write_file(next);
    }
}

/// Keeps a song's sound, with `in_files` in its files too; answers those that refused.
fn keep(app: &App, runtime: &Handle, (song, sound): FileWrite, in_files: bool) -> Res<Vec<String>> {
    let sound = sound.map(|sound| SongSound {
        semitones: sound.semitones,
        keep_pitch: sound.keep_pitch,
        reverb: sound.reverb,
        size: sound.size.name().to_owned(),
    });
    runtime.block_on(crate::sounds::song_sound_set(app, song, sound, in_files)).map(|saved| saved.failed)
}

fn writes_files(playback: &Playback) -> bool {
    let preferences = playback.model().local_storage().get("preferences");
    !preferences.and_then(|p| p.get("isSoundInFileDisabled")).is_some_and(Json::is_truthy)
}

pub(super) fn from_core(sound: &SongSound) -> Sound {
    Sound {
        semitones: sound.semitones,
        keep_pitch: sound.keep_pitch,
        reverb: sound.reverb,
        size: ReverbSize::named(&sound.size),
    }
}

/// A sound as a version is kept, not yet of any song.
pub fn version(name: String, sound: &Sound) -> Version {
    Version {
        id: 0,
        song_id: String::new(),
        name,
        semitones: sound.semitones,
        keep_pitch: sound.keep_pitch,
        reverb: sound.reverb,
        size: sound.size.name().to_owned(),
    }
}
