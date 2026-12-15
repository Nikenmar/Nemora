//! What changes the OBS overlay (other/obsWidgetFeed.ts, 3.0.5).
use super::{artist_line, artists, text};
use crate::{json::Json, playback::Playback, sound::SoundBoard};
use nemora_core::color::{AccentId, CoverAccent, Theme, accent_tokens, cover_accent_tokens};
use serde::Serialize;

/// The playing cover takes precedence even when the app uses a preset accent.
#[derive(Clone, Copy)]
pub struct Colours {
    pub preset: AccentId,
    pub applied_cover: Option<CoverAccent>,
    pub playing_cover: Option<CoverAccent>,
}
impl Default for Colours {
    fn default() -> Self {
        Self { preset: AccentId::Blue, applied_cover: None, playing_cover: None }
    }
}

impl Colours {
    fn echo(self) -> String {
        let [r, g, b] = self
            .playing_cover
            .or(self.applied_cover)
            .map_or_else(|| accent_tokens(self.preset, Theme::Dark), |cover| cover_accent_tokens(cover, Theme::Dark))
            .echo;
        format!("{r} {g} {b}")
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct UpNext {
    pub title: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub artist: Option<String>,
    pub extra: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct State {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tag: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub artists: Option<String>,
    pub playing: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub up_next: Option<UpNext>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub art: Option<String>,
    pub accent: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Request {
    Enabled(bool),
    State(State),
}

/// Keeps the last rendered state, including the popup that the player shows.
#[derive(Default)]
pub struct Feed {
    enabled: Option<bool>,
    last: Option<State>,
    up_next: Option<UpNext>,
    requests: Vec<Request>,
}
impl Feed {
    /// The popup owns its schedule. Follow this with update, also when it disappears.
    pub fn report_up_next(&mut self, song: Option<&Json>) {
        self.up_next = song.map(|song| UpNext {
            title: text(song, "title").unwrap_or_default().to_owned(),
            artist: artists(song).first().and_then(|a| text(a, "name")).map(str::to_owned),
            extra: artists(song).len().saturating_sub(1) as u32,
        });
    }

    /// Call at startup and after a change to the model, sound, cover or popup.
    pub fn update(&mut self, playback: &Playback, colours: Colours) {
        let model = playback.model();
        let enabled =
            model.user_data().get("preferences").and_then(|p| p.get("enableObsWidget")).is_some_and(Json::is_truthy);
        let playing = model.player().get("isCurrentSongPlaying").is_some_and(Json::is_truthy);
        self.push(enabled, model.song(), playing, playback.sound(), colours);
    }

    /// Compares the visible parts only. Reopening the server discards its last state.
    pub fn push(&mut self, enabled: bool, song: &Json, playing: bool, sound: &SoundBoard, colours: Colours) {
        if self.enabled != Some(enabled) {
            self.enabled = Some(enabled);
            self.last = None;
            self.requests.push(Request::Enabled(enabled));
        }
        if !enabled {
            return;
        }
        let field = |key| text(song, key).filter(|s| !s.is_empty()).map(str::to_owned);
        let title = field("title");
        let artists = artist_line(song, true);
        let state = State {
            tag: title.as_ref().and_then(|_| sound.tag()),
            title,
            artists: (!artists.is_empty()).then_some(artists),
            playing,
            up_next: self.up_next.clone(),
            art: field("artworkPath"),
            accent: colours.echo(),
        };
        if self.last.as_ref() != Some(&state) {
            self.last = Some(state.clone());
            self.requests.push(Request::State(state));
        }
    }

    /// Drains server switches and state pushes in the order they must be sent.
    pub fn take_requests(&mut self) -> Vec<Request> {
        std::mem::take(&mut self.requests)
    }
}
