//! What the settings page changes, and the jobs it starts and watches.

use std::sync::Arc;

use gpui_kit::{App, AppContext, Task};
use nemora_app::json::{self, Json};
use nemora_app::model::{Action, ActionKind};
use nemora_app::sound::Correction;
use nemora_shell::Host;
use nemora_shell::commands::{user_data_get, user_data_set};
use nemora_shell::energy::{EnergyStatus, energy_analysis};
use nemora_shell::lyrics_library::{LyricsLibraryStatus, lyrics_library};
use serde_json::Value;

use super::Live;

impl Live {
    /// Keeps settings of `localStorage.preferences`; after those Smart Shuffle goes by, it orders anew
    /// what has not played.
    pub fn prefer_all(&self, settings: Vec<(&'static str, bool)>, reorders: bool) {
        self.music.act(move |playback, desk| {
            playback.with_model(
                |model| settings.into_iter().for_each(|(key, is_on)| model.save("preferences", key, Json::Bool(is_on))),
                desk,
            );
            if reorders {
                playback.smart_settings_changed(desk);
            }
        });
    }

    /// The gain of every band of the equalizer, in decibels.
    pub fn set_equalizer(&self, gains: [f64; 10]) {
        self.music.act(move |playback, desk| playback.set_equalizer(&gains, desk));
    }

    /// Keeps the headphone correction and puts it on, or takes it off.
    pub fn set_correction(&self, correction: Correction) {
        self.music.act(move |_, desk| {
            if let Err(error) = desk.set_correction(&correction) {
                log::warn!("the headphone correction: {error}");
            }
        });
    }

    /// Whether a preference of the user data is on.
    pub fn is_preferred(&self, key: &str) -> bool {
        user_data_get(self.host.app()).is_ok_and(|data| data["preferences"][key].as_bool() == Some(true))
    }

    /// Keeps one preference of the user data.
    pub fn prefer_for_user(&self, key: &str, value: Value) {
        self.keep_in("preferences", key, value);
        self.tell_user_data();
    }

    /// Keeps the language the user chose; `system` follows Windows.
    pub fn choose_language(&self, language: &str) {
        if let Err(error) = user_data_set(self.host.app(), "language".to_owned(), language.into()) {
            log::warn!("keep the language: {error}");
        }
        self.tell_user_data();
    }

    /// The player goes by the user data too: whether Discord and OBS are told of the song.
    fn tell_user_data(&self) {
        let data = match user_data_get(self.host.app()) {
            Ok(data) => json::parse(&data.to_string()).expect("JSON"),
            Err(error) => return log::warn!("read the user data: {error}"),
        };
        self.music.act(move |playback, desk| {
            let changed =
                playback.with_model(|model| model.apply(&Action::new(ActionKind::UserDataChange, data)), desk);
            if let Err(error) = changed {
                log::warn!("the player's user data: {error}");
            }
        });
    }

    /// Starts or stops measuring the energy of the songs, and tells how far it got.
    pub fn energy(&self, start: Option<bool>, cx: &App) -> Task<Result<EnergyStatus, String>> {
        let (host, job) = (self.host.clone(), Arc::clone(&self.energy));
        cx.background_spawn(async move { energy_analysis(host.clone(), host.app(), &job, start).await })
    }

    /// Starts or stops finding lyrics for the whole library, and tells how far it got.
    pub fn lyrics_library(&self, start: Option<bool>, cx: &App) -> Task<Result<LyricsLibraryStatus, String>> {
        let (host, job) = (self.host.clone(), Arc::clone(&self.lyrics_job));
        let start = start.filter(|is_start| !(*is_start && self.is_offline));
        cx.background_spawn(async move { lyrics_library(host.clone(), host.app(), &job, start).await })
    }

    /// The jobs the user has on go on where they stopped.
    pub fn go_on_with_jobs(&self, cx: &App) {
        let settings = self.bar().settings;
        if settings.is_on("isEnergyFlowEnabled") {
            self.energy(Some(true), cx).detach();
        }
        if settings.is_on("isLyricsLibraryEnabled") {
            self.lyrics_library(Some(true), cx).detach();
        }
    }
}
