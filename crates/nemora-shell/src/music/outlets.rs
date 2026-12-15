//! What other programs see of the player: the AI agents, the OBS widget, Discord, Windows' media
//! controls and the taskbar (`nemora_app::outside` decides what each is told and when).
//!
//! The widget and Discord are served from here. What has to be done on the window's own thread, or
//! shown in the window, is handed to it as an [`Errand`].

use std::collections::HashMap;
use std::sync::mpsc::{Sender, channel};

use image::ImageReader;
use nemora_app::json::Json;
use nemora_app::outside::agents::{Agents, Notice, Page, Request as FromAgent};
use nemora_app::outside::discord::{Labels, Presence};
use nemora_app::outside::media_controls::{self, Fallbacks, NowPlaying};
use nemora_app::outside::taskbar::{Request as ToTaskbar, Taskbar};
use nemora_app::outside::widget::{Colours, Feed};
use nemora_app::outside::{discord, widget};
use nemora_app::playback::{Outside, Playback, Request};
use nemora_core::color::{AccentId, CoverAccent, DEFAULT_ACCENT, cover_tone_of_image};
use nemora_i18n::Catalog;
use nemora_i18n::bundled::pick_language;
use serde::Deserialize;
use serde_json::Value;
use tokio::sync::oneshot;

use crate::agent::{Answer, ViewRequest};
use crate::view::local_path_from_asset_url;

/// Discord's application id, built in as the web view's is; without it Discord is told nothing.
const DISCORD_CLIENT_ID: Option<&str> = option_env!("MAIN_VITE_DISCORD_CLIENT_ID");

/// Something the window has to do.
#[derive(Debug, Clone, PartialEq)]
pub enum Errand {
    /// What Windows' media controls show (`crate::smtc`); `None` clears them.
    Media(Option<NowPlaying>),
    /// The buttons over the taskbar (`crate::taskbar`), or the window's title.
    Taskbar(ToTaskbar),
    /// An agent opens a page.
    Open(Page),
    /// What an agent has done, said to the user.
    Notice(Notice),
}

/// What is served away from the player's thread: Discord may take two seconds to let go.
enum Parcel {
    Widget(widget::Request),
    Discord(discord::Request),
}

fn deliver(parcel: Parcel) {
    match parcel {
        Parcel::Widget(request) => {
            if let Err(error) = crate::widget_server::apply(request) {
                log::warn!("the OBS widget: {error}");
            }
        }
        // Told to a Discord that is not running is no news.
        Parcel::Discord(request) => {
            if DISCORD_CLIENT_ID.is_some()
                && let Err(error) = crate::discord::apply(DISCORD_CLIENT_ID, request)
            {
                log::debug!("Discord: {error}");
            }
        }
    }
}

/// The words the others are given where a song has none, in the language of the application.
struct Words {
    saved: Option<String>,
    labels: Labels,
    fallbacks: Fallbacks,
}

impl Words {
    fn new(saved: Option<&str>) -> Self {
        let texts = Catalog::bundled(pick_language(saved, &crate::system::languages()));
        Self {
            saved: saved.map(str::to_owned),
            labels: Labels::from_catalog(&texts),
            fallbacks: Fallbacks::from_catalog(&texts),
        }
    }
}

pub(super) struct Outlets {
    agents: Agents,
    waiting: HashMap<u64, oneshot::Sender<Answer>>,
    presence: Presence,
    widget: Feed,
    taskbar: Taskbar,
    words: Words,
    /// The cover whose colour was asked for last, by its address.
    cover: Option<String>,
    cover_accent: Option<CoverAccent>,
    parcels: Sender<Parcel>,
}

impl Outlets {
    pub(super) fn new(playback: &Playback) -> Result<Self, String> {
        let (parcels, outgoing) = channel();
        std::thread::Builder::new()
            .name("nemora-outside".into())
            .spawn(move || outgoing.into_iter().for_each(deliver))
            .map_err(|error| error.to_string())?;
        Ok(Self {
            agents: Agents::default(),
            waiting: HashMap::new(),
            presence: Presence::default(),
            widget: Feed::default(),
            taskbar: Taskbar::new(false),
            words: Words::new(language(playback)),
            cover: None,
            cover_accent: None,
            parcels,
        })
    }

    /// Starts what an agent asks of the player; the answer goes out of [`Outlets::follow`].
    pub(super) fn ask(
        &mut self,
        request: ViewRequest,
        reply: oneshot::Sender<Answer>,
        playback: &mut Playback,
        out: &mut impl Outside,
    ) {
        self.waiting.insert(request.id, reply);
        self.agents.ask(request.id, &request.method, &request.params, &request.agent, playback, out);
    }

    /// Shows or renews the taskbar's buttons, drawn for a dark or a light taskbar.
    pub(super) fn set_system_dark(&mut self, is_dark: bool) {
        self.taskbar.set_system_dark_mode(is_dark);
    }

    /// The OBS widget shows what comes next at the moments the window does.
    pub(super) fn set_up_next(&mut self, song: Option<&Json>) {
        self.widget.report_up_next(song);
    }

    /// The colour of a cover asked for by [`Outlets::cover_to_read`]; a later one may have been
    /// asked for since.
    pub(super) fn cover_read(&mut self, cover: &str, accent: Option<CoverAccent>) {
        if self.cover.as_deref() == Some(cover) {
            self.cover_accent = accent;
        }
    }

    /// The playing cover, once, if the widget needs its colour. The colour of the one before stays
    /// until then.
    pub(super) fn cover_to_read(&mut self, playback: &Playback) -> Option<String> {
        if !preference(playback, "enableObsWidget") {
            return None;
        }
        let cover = playback.model().song().get("artworkPath").and_then(Json::as_str).filter(|cover| !cover.is_empty());
        if self.cover.as_deref() == cover {
            return None;
        }
        self.cover = cover.map(str::to_owned);
        if cover.is_none() {
            self.cover_accent = None;
        }
        self.cover.clone()
    }

    pub(super) fn wakes_at(&self) -> Option<f64> {
        self.agents.wakes_at().into_iter().chain(self.presence.wakes_at()).min_by(f64::total_cmp)
    }

    /// Tells everybody what this step has changed; `requests` are the player's own of it.
    pub(super) fn follow(
        &mut self,
        playback: &Playback,
        requests: &[Request],
        now: f64,
        wall_clock: i64,
    ) -> Vec<Errand> {
        let language = language(playback);
        if self.words.saved.as_deref() != language {
            self.words = Words::new(language);
        }

        self.presence.wake(now);
        self.presence.update(playback, requests, now, wall_clock, &self.words.labels);
        self.widget.update(playback, self.colours(playback));
        let parcels = self.presence.take_requests().into_iter().map(Parcel::Discord);
        for parcel in parcels.chain(self.widget.take_requests().into_iter().map(Parcel::Widget)) {
            let _ = self.parcels.send(parcel);
        }

        self.agents.on_step(playback, now);
        self.agents.wake(playback, now);
        for answer in self.agents.take_answers() {
            if let Some(reply) = self.waiting.remove(&answer.id) {
                let _ = reply.send(answer.result);
            }
        }

        self.taskbar.update(playback, requests);
        let media = media_controls::updates(playback, requests, now, &self.words.fallbacks);
        let agents = self.agents.take_requests().into_iter().map(|request| match request {
            FromAgent::Open(page) => Errand::Open(page),
            FromAgent::Notify(notice) => Errand::Notice(notice),
        });
        let taskbar = self.taskbar.take_requests().into_iter().map(Errand::Taskbar);
        // Several of one step say the same.
        media.into_iter().next_back().map(Errand::Media).into_iter().chain(taskbar).chain(agents).collect()
    }

    fn colours(&self, playback: &Playback) -> Colours {
        let preferences = playback.model().local_storage().get("preferences");
        let read = |key| preferences.and_then(|preferences| preferences.get(key));
        let preset = read("accentColor").and_then(Json::as_str).map(|id| AccentId::deserialize(Value::from(id)));
        Colours {
            preset: preset.and_then(Result::ok).unwrap_or(DEFAULT_ACCENT),
            applied_cover: self.cover_accent.filter(|_| read("isAccentFromCover").is_some_and(Json::is_truthy)),
            playing_cover: self.cover_accent,
        }
    }
}

fn language(playback: &Playback) -> Option<&str> {
    playback.model().user_data().get("language").and_then(Json::as_str)
}

fn preference(playback: &Playback, key: &str) -> bool {
    let preferences = playback.model().user_data().get("preferences");
    preferences.and_then(|preferences| preferences.get(key)).is_some_and(Json::is_truthy)
}

/// The accent a cover gives, read from its file.
pub(super) fn accent_of(cover: &str) -> Option<CoverAccent> {
    let path = local_path_from_asset_url(cover.split(['?', '#']).next().unwrap_or(cover))?;
    let image = ImageReader::open(path).ok()?.with_guessed_format().ok()?.decode().ok()?;
    cover_tone_of_image(&image).map(|tone| tone.accent)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cover_gives_its_accent() {
        let file = std::env::temp_dir().join(format!("nemora accent {}.png", std::process::id()));
        image::RgbImage::from_pixel(40, 40, image::Rgb([200, 30, 40])).save(&file).unwrap();
        let address = format!("{}?v=3", crate::view::asset_url(&file));
        let accent = accent_of(&address).unwrap();
        assert!(accent.vividness > 0.5 && (10.0..40.0).contains(&accent.hue), "{accent:?}");
        let _ = std::fs::remove_file(&file);
        assert!(accent_of(&address).is_none(), "a cover that is gone");
        assert!(accent_of("default_song_cover.webp").is_none(), "a picture of the view's own");
    }
}
