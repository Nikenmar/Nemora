//! Shared HTTP transport, `ureq` client, and privacy/offline gate for `nemora_app::net`.
//!
//! Every network module splits into three layers:
//! 1. pure request building (`HttpRequest`, tagging its [`PrivacyEntry`]),
//! 2. pure response parsing (`HttpResponse` -> typed output),
//! 3. sending through [`NetClient`], which enforces the privacy and online gate before invoking
//!    [`HttpTransport`].

use std::fmt;
use std::time::Duration;

use thiserror::Error;
use url::Url;

use super::build_env::{BuildEnv, CompileTimeBuildEnv};
use super::is_online::{OnlineCheck, SystemOnlineCheck};
use super::similarity::is_js_whitespace;

/// User-Agent sent by [`UreqTransport`], matching `nemora-core` (`lyrics.rs`, `autoeq.rs`,
/// `spotify.rs`).
pub const USER_AGENT: &str = concat!("Nemora ", env!("CARGO_PKG_VERSION"), " (https://github.com/Nikenmar/Nemora)");

/// As `nemora-core`'s Spotify import, the longest wait for a page.
const REQUEST_TIMEOUT: Duration = Duration::from_secs(15);

/// The largest picture taken from the network, in bytes.
const MAX_PICTURE: u64 = 8 << 20;

/// Entries listed under "Sent over the internet" in Settings > About > Privacy
/// (`apps/desktop/src/renderer/src/components/SettingsPage/PrivacyPrompt.tsx`, `ONLINE`).
///
/// Every request constructed by `nemora_app::net` carries its entry so the privacy gate and
/// callers can account for every outbound call against the Settings disclosure.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PrivacyEntry {
    /// `privacySettings.online.updates` — GitHub release check.
    Updates,
    /// `privacySettings.online.lyrics` — LRCLIB lookup.
    Lyrics,
    /// `privacySettings.online.pages` — Last.fm for album, artist and song pages.
    Pages,
    /// `privacySettings.online.artistPictures` — Spotify (through art-getter) and Deezer for the
    /// pictures of the library's artists.
    ArtistPictures,
    /// `privacySettings.online.tagSearch` — iTunes, Deezer, Last.fm and Spotify art-getter tag
    /// editor search.
    TagSearch,
    /// `privacySettings.online.translation` — Google Translate for lyrics lines.
    Translation,
    /// `privacySettings.online.autoEq` — AutoEQ index and profiles on GitHub.
    AutoEq,
    /// `privacySettings.online.agents` — AI agents' own provider.
    Agents,
    /// `privacySettings.online.spotify` — Spotify public playlist embed import.
    Spotify,
    /// `privacySettings.online.discord` — Deezer and iTunes for the cover in the Discord status.
    Discord,
    /// `privacySettings.online.sync` — GitHub, for Nemora Cloud Sync.
    Sync,
}

impl PrivacyEntry {
    /// All entries in the exact order shown by `PrivacyPrompt.tsx`.
    pub const ALL: [Self; 11] = [
        Self::Updates,
        Self::Lyrics,
        Self::Pages,
        Self::ArtistPictures,
        Self::TagSearch,
        Self::Translation,
        Self::AutoEq,
        Self::Agents,
        Self::Spotify,
        Self::Discord,
        Self::Sync,
    ];

    /// The `privacySettings.online.<key>` identifier in `PrivacyPrompt.tsx` and the locale files.
    pub const fn key(self) -> &'static str {
        match self {
            Self::Updates => "updates",
            Self::Lyrics => "lyrics",
            Self::Pages => "pages",
            Self::ArtistPictures => "artistPictures",
            Self::TagSearch => "tagSearch",
            Self::Translation => "translation",
            Self::AutoEq => "autoEq",
            Self::Agents => "agents",
            Self::Spotify => "spotify",
            Self::Discord => "discord",
            Self::Sync => "sync",
        }
    }

    /// Parses a `privacySettings.online.<key>` identifier.
    pub fn from_key(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|entry| entry.key() == key)
    }

    const fn index(self) -> usize {
        match self {
            Self::Updates => 0,
            Self::Lyrics => 1,
            Self::Pages => 2,
            Self::ArtistPictures => 3,
            Self::TagSearch => 4,
            Self::Translation => 5,
            Self::AutoEq => 6,
            Self::Agents => 7,
            Self::Spotify => 8,
            Self::Discord => 9,
            Self::Sync => 10,
        }
    }
}

impl fmt::Display for PrivacyEntry {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.key())
    }
}

/// Policy controlling which [`PrivacyEntry`] categories are allowed to reach the network.
///
/// In Nemora 3.0.5 neither `UserData.preferences` nor `LocalStorage.preferences` has a switch
/// that disables internet calls (`PrivacyPrompt.tsx` is a disclosure of what each feature sends),
/// so [`PrivacyPolicy::allow_all`] (also [`PrivacyPolicy::default`] and
/// [`PrivacyPolicy::from_user_data`]) permits all entries. Callers and tests can forbid either
/// all requests or individual entries and the gate in [`NetClient`] refuses them before calling
/// the transport.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PrivacyPolicy {
    allow_network: bool,
    allowed_entries: [bool; 11],
}

impl Default for PrivacyPolicy {
    fn default() -> Self {
        Self::allow_all()
    }
}

impl PrivacyPolicy {
    /// Allows all [`PrivacyEntry`] categories, matching Nemora 3.0.5's current preferences.
    pub const fn allow_all() -> Self {
        Self { allow_network: true, allowed_entries: [true; 11] }
    }

    /// Refuses every outbound network request regardless of category.
    pub const fn deny_all() -> Self {
        Self { allow_network: false, allowed_entries: [false; 11] }
    }

    /// Derives the policy from `UserData` JSON (`nemora_app::user_data`).
    ///
    /// Nemora 3.0.5 stores no network-blocking preference in `UserData`, so every category stays
    /// allowed until a future privacy toggle is added there.
    pub fn from_user_data(_user_data: &serde_json::Value) -> Self {
        Self::allow_all()
    }

    /// Enables or disables one [`PrivacyEntry`] category and returns the updated policy.
    pub const fn with_entry(mut self, entry: PrivacyEntry, allowed: bool) -> Self {
        self.allowed_entries[entry.index()] = allowed;
        self
    }

    /// Returns whether requests accounted under `entry` may be sent.
    pub const fn allows(&self, entry: PrivacyEntry) -> bool {
        self.allow_network && self.allowed_entries[entry.index()]
    }
}

/// HTTP method used by `nemora_app::net` requests.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HttpMethod {
    Get,
    Post,
}

impl HttpMethod {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Get => "GET",
            Self::Post => "POST",
        }
    }
}

/// Pure description of an outbound HTTP request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HttpRequest {
    pub method: HttpMethod,
    pub url: String,
    pub headers: Vec<(String, String)>,
    pub body: Option<String>,
    /// The entry in Settings > About > Privacy accounting for this request.
    pub privacy: PrivacyEntry,
}

impl HttpRequest {
    /// Builds a `GET` request with no extra headers or body.
    pub fn get(url: impl Into<String>, privacy: PrivacyEntry) -> Self {
        Self { method: HttpMethod::Get, url: url.into(), headers: Vec::new(), body: None, privacy }
    }

    /// Builds a `POST` request with headers and UTF-8 body text.
    pub fn post(
        url: impl Into<String>,
        headers: Vec<(String, String)>,
        body: impl Into<String>,
        privacy: PrivacyEntry,
    ) -> Self {
        Self { method: HttpMethod::Post, url: url.into(), headers, body: Some(body.into()), privacy }
    }
}

/// HTTP response returned by an [`HttpTransport`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HttpResponse {
    pub status: u16,
    pub status_text: String,
    pub body: String,
}

impl HttpResponse {
    /// Mirrors Fetch API's `response.ok` (`200 <= status <= 299`).
    pub const fn is_ok(&self) -> bool {
        self.status >= 200 && self.status < 300
    }
}

/// Failure executing or gating an HTTP request.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum TransportError {
    #[error("NO_NETWORK_CONNECTION")]
    Offline,
    #[error("network request blocked by privacy settings: {0}")]
    ForbiddenByPrivacy(PrivacyEntry),
    #[error("HTTP transport error: {0}")]
    Http(String),
}

/// Minimal transport seam so tests run against saved responses with no live network.
pub trait HttpTransport {
    fn send(&self, request: &HttpRequest) -> Result<HttpResponse, TransportError>;
}

/// Production HTTP transport backed by `ureq`.
///
/// 4xx/5xx responses are returned as [`HttpResponse`] for each module's parser to handle, as
/// `fetch` does. Nothing is sent twice.
#[derive(Clone)]
pub struct UreqTransport {
    agent: ureq::Agent,
}

impl Default for UreqTransport {
    fn default() -> Self {
        Self::new()
    }
}

impl UreqTransport {
    /// A request gives up after [`REQUEST_TIMEOUT`]: here it holds a thread, unlike a `fetch`.
    pub fn new() -> Self {
        let config = ureq::Agent::config_builder().http_status_as_error(false).user_agent(USER_AGENT);
        let agent = config.timeout_global(Some(REQUEST_TIMEOUT)).build().into();
        Self { agent }
    }
}

impl HttpTransport for UreqTransport {
    fn send(&self, request: &HttpRequest) -> Result<HttpResponse, TransportError> {
        let mut response = match request.method {
            HttpMethod::Get => {
                let mut req = self.agent.get(&request.url);
                for (name, value) in &request.headers {
                    req = req.header(name, value);
                }
                req.call().map_err(|e| TransportError::Http(e.to_string()))?
            }
            HttpMethod::Post => {
                let mut req = self.agent.post(&request.url);
                for (name, value) in &request.headers {
                    req = req.header(name, value);
                }
                let body = request.body.as_deref().unwrap_or("");
                req.send(body).map_err(|e| TransportError::Http(e.to_string()))?
            }
        };

        let status = response.status();
        let code = status.as_u16();
        let status_text = status.canonical_reason().unwrap_or("").to_owned();
        let body = response.body_mut().read_to_string().map_err(|e| TransportError::Http(e.to_string()))?;
        Ok(HttpResponse { status: code, status_text, body })
    }
}

/// Gated network client combining an [`HttpTransport`], [`OnlineCheck`], [`BuildEnv`] and
/// [`PrivacyPolicy`].
pub struct NetClient<T = UreqTransport, O = SystemOnlineCheck, E = CompileTimeBuildEnv> {
    transport: T,
    online: O,
    env: E,
    privacy: PrivacyPolicy,
}

impl Default for NetClient<UreqTransport, SystemOnlineCheck, CompileTimeBuildEnv> {
    fn default() -> Self {
        Self::new()
    }
}

impl NetClient<UreqTransport, SystemOnlineCheck, CompileTimeBuildEnv> {
    /// Creates a production client using `ureq`, the OS online check, compile-time build env,
    /// and the default 3.0.5 privacy policy.
    pub fn new() -> Self {
        Self {
            transport: UreqTransport::new(),
            online: SystemOnlineCheck,
            env: CompileTimeBuildEnv,
            privacy: PrivacyPolicy::allow_all(),
        }
    }
}

impl<T, O, E> NetClient<T, O, E> {
    /// Creates a client from explicit transport, online check, build env and privacy policy.
    pub fn with_parts(transport: T, online: O, env: E, privacy: PrivacyPolicy) -> Self {
        Self { transport, online, env, privacy }
    }

    pub fn transport(&self) -> &T {
        &self.transport
    }

    pub fn privacy(&self) -> &PrivacyPolicy {
        &self.privacy
    }

    pub fn set_privacy(&mut self, privacy: PrivacyPolicy) {
        self.privacy = privacy;
    }
}

impl<T, O: OnlineCheck, E> NetClient<T, O, E> {
    /// Reports whether the configured [`OnlineCheck`] considers the app connected.
    pub fn is_online(&self) -> bool {
        self.online.is_online()
    }

    /// Checks whether `entry` is allowed by privacy settings and the app is online.
    pub fn check_gate(&self, entry: PrivacyEntry) -> Result<(), TransportError> {
        if !self.privacy.allows(entry) {
            return Err(TransportError::ForbiddenByPrivacy(entry));
        }
        if !self.online.is_online() {
            return Err(TransportError::Offline);
        }
        Ok(())
    }
}

impl<T, O, E: BuildEnv> NetClient<T, O, E> {
    /// Reads a build-time variable from the configured [`BuildEnv`].
    pub fn env(&self, name: &str) -> Option<&str> {
        self.env.get(name)
    }
}

impl<T: HttpTransport, O: OnlineCheck, E> NetClient<T, O, E> {
    /// Enforces the privacy and online gate, then forwards `request` to the underlying transport.
    pub fn send(&self, request: &HttpRequest) -> Result<HttpResponse, TransportError> {
        self.check_gate(request.privacy)?;
        self.transport.send(request)
    }
}

impl<O: OnlineCheck, E> NetClient<UreqTransport, O, E> {
    /// The bytes of the picture at `url`, as an `<img>` of the view loads it: past the same gate, only
    /// over https, and no more than [`MAX_PICTURE`] of them.
    pub fn picture(&self, url: &str, privacy: PrivacyEntry) -> Result<Vec<u8>, TransportError> {
        self.check_gate(privacy)?;
        let failed = |error: ureq::Error| TransportError::Http(error.to_string());
        let request = self.transport.agent.get(url).config().https_only(true).http_status_as_error(true).build();
        let mut response = request.call().map_err(failed)?;
        response.body_mut().with_config().limit(MAX_PICTURE).read_to_vec().map_err(failed)
    }
}

/// `String.prototype.trim()` using ECMAScript whitespace rules.
pub(crate) fn js_trim(s: &str) -> &str {
    s.trim_matches(is_js_whitespace)
}

/// ECMAScript `encodeURIComponent`: leaves `A-Z a-z 0-9 - _ . ! ~ * ' ( )` unencoded and
/// percent-encodes all other UTF-8 bytes with uppercase hex digits.
pub(crate) fn encode_uri_component(input: &str) -> String {
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    let mut out = String::with_capacity(input.len());
    for byte in input.bytes() {
        let unescaped = byte.is_ascii_alphanumeric()
            || matches!(byte, b'-' | b'_' | b'.' | b'!' | b'~' | b'*' | b'\'' | b'(' | b')');
        if unescaped {
            out.push(byte as char);
        } else {
            out.push('%');
            out.push(HEX[(byte >> 4) as usize] as char);
            out.push(HEX[(byte & 0x0f) as usize] as char);
        }
    }
    out
}

/// Builds a URL using WHATWG `URL` + `URLSearchParams` semantics (`application/x-www-form-urlencoded`).
pub(crate) fn build_url_with_query(base: &str, path: Option<&str>, params: &[(&str, &str)]) -> String {
    let mut url = Url::parse(base).expect("hard-coded base URL is valid");
    if let Some(p) = path {
        url = url.join(p).expect("hard-coded path joins cleanly onto base URL");
    }
    if !params.is_empty() {
        let mut pairs = url.query_pairs_mut();
        for (k, v) in params {
            pairs.append_pair(k, v);
        }
    }
    url.into()
}

/// Serializes form parameters as `new URLSearchParams(params).toString()`.
pub(crate) fn encode_form_body(params: &[(&str, &str)]) -> String {
    let mut serializer = url::form_urlencoded::Serializer::new(String::new());
    for (k, v) in params {
        serializer.append_pair(k, v);
    }
    serializer.finish()
}
