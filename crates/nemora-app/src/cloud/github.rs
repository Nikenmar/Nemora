//! GitHub as Nemora Cloud Sync needs it: signing in with a code, and the repositories the user has
//! opened to Nemora. What goes through git itself is `nemora_core::sync::Git`.
//!
//! Nemora is a GitHub App there. Its client id is no secret, and a sign-in by code needs none, so
//! nothing here has to be hidden from a public source. The app sees only the repositories the user
//! chose for it, and may read and write files in them, nothing else.

use nemora_core::sync::Trouble;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::net::client::encode_form_body;
use crate::net::{HttpRequest, HttpResponse, PrivacyEntry, TransportError};

/// The app "Nemora Cloud Sync" on GitHub, https://github.com/apps/nemora-cloud-sync. Its id is no secret: a
/// sign-in by a code needs nothing else.
const CLIENT: &str = "Iv23liYWEzN42Vk1FGpg";
const APP: &str = "nemora-cloud-sync";
/// What a new repository is called unless the user says otherwise.
const REPOSITORY: &str = "nemora-vault";

type Ask = Box<dyn Fn(&HttpRequest) -> std::result::Result<HttpResponse, TransportError> + Send + Sync>;

pub struct GitHub {
    ask: Ask,
    site: String,
    api: String,
    client: String,
}

/// What the user types on GitHub, and what Nemora asks with meanwhile.
#[derive(Debug, Clone, PartialEq)]
pub struct Code {
    device: String,
    pub user: String,
    pub page: String,
    pub seconds: i64,
    pub interval: i64,
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct Token {
    pub access: String,
    /// Gives the next token, once.
    pub renewal: Option<String>,
    /// When it ends, in milliseconds since the epoch; `None` for one that does not.
    pub until: Option<i64>,
}

/// It never gets into a log.
impl std::fmt::Debug for Token {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Token").field("until", &self.until).finish_non_exhaustive()
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Answer {
    /// The user has not said yet; ask again after so many seconds.
    NotYet(i64),
    Yes(Token),
    No,
    TooLate,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Repository {
    /// `<owner>/<name>`.
    pub name: String,
    /// Where git finds it.
    pub url: String,
    pub is_private: bool,
}

type Result<T> = std::result::Result<T, Trouble>;

impl GitHub {
    pub fn new(
        ask: impl Fn(&HttpRequest) -> std::result::Result<HttpResponse, TransportError> + Send + Sync + 'static,
    ) -> Self {
        Self {
            ask: Box::new(ask),
            site: "https://github.com".into(),
            api: "https://api.github.com".into(),
            client: CLIENT.into(),
        }
    }

    /// Another server in GitHub's place, for trials: `<address>` answers for the site and `<address>/api`
    /// for its API.
    pub fn at(mut self, address: &str) -> Self {
        self.site = address.to_owned();
        self.api = format!("{address}/api");
        self.client = "trial".into();
        self
    }

    /// Whether this build can sign in at all.
    pub fn is_known(&self) -> bool {
        !self.client.is_empty()
    }

    /// Where a repository is made, private and with its name filled in.
    pub fn new_repository(&self) -> String {
        let about = "Nemora Cloud Sync";
        let query = encode_form_body(&[("name", REPOSITORY), ("description", about), ("visibility", "private")]);
        format!("{}/new?{query}", self.site)
    }

    /// Where the user opens a repository to Nemora.
    pub fn give_access(&self) -> String {
        format!("{}/apps/{APP}/installations/new", self.site)
    }

    pub fn code(&self) -> Result<Code> {
        let said = self.sign("login/device/code", &[])?;
        let text = |key: &str| said[key].as_str().map(str::to_owned).ok_or_else(|| odd(&said));
        // It is opened in the browser.
        let page = text("verification_uri")?;
        if !self.is_here(&page) && !page.starts_with("https://github.com/") {
            return Err(Trouble::Odd("the page for the code is somewhere else".into()));
        }
        Ok(Code {
            device: text("device_code")?,
            user: text("user_code")?,
            page,
            seconds: said["expires_in"].as_i64().unwrap_or(900),
            interval: said["interval"].as_i64().unwrap_or(5),
        })
    }

    /// Whether the user has typed the code.
    pub fn answer(&self, code: &Code, now: i64) -> Result<Answer> {
        let grant = ("grant_type", "urn:ietf:params:oauth:grant-type:device_code");
        let said = self.sign("login/oauth/access_token", &[("device_code", &code.device), grant])?;
        match said["error"].as_str() {
            None => token(&said, now).map(Answer::Yes).ok_or_else(|| odd(&said)),
            Some("authorization_pending") => Ok(Answer::NotYet(code.interval)),
            Some("slow_down") => Ok(Answer::NotYet(said["interval"].as_i64().unwrap_or(code.interval + 5))),
            Some("expired_token") => Ok(Answer::TooLate),
            Some("access_denied") => Ok(Answer::No),
            Some(_) => Err(odd(&said)),
        }
    }

    /// A new token for one that ends; the old one and its renewal are good for nothing afterwards.
    pub fn renew(&self, renewal: &str, now: i64) -> Result<Token> {
        let grant = ("grant_type", "refresh_token");
        let said = self.sign("login/oauth/access_token", &[grant, ("refresh_token", renewal)])?;
        match said["error"].as_str() {
            None => token(&said, now).ok_or_else(|| odd(&said)),
            Some(_) => Err(Trouble::SignIn),
        }
    }

    /// The name of whoever signed in.
    pub fn login(&self, token: &str) -> Result<String> {
        let said = self.read("user", token)?;
        said["login"].as_str().map(str::to_owned).ok_or_else(|| odd(&said))
    }

    /// The repositories Nemora may write to: one with the name it proposes, then the others.
    pub fn repositories(&self, token: &str) -> Result<Vec<Repository>> {
        let mut found = Vec::new();
        for installation in self.all("user/installations", "installations", token)? {
            let Some(id) = installation["id"].as_i64() else { continue };
            let path = format!("user/installations/{id}/repositories");
            for one in self.all(&path, "repositories", token)? {
                let can_write = one["permissions"]["push"].as_bool().unwrap_or(true) && one["archived"] != true;
                if let (true, Some(name), Some(url)) = (can_write, one["full_name"].as_str(), one["clone_url"].as_str())
                    // The token goes there.
                    && self.is_here(url)
                {
                    let is_private = one["private"].as_bool().unwrap_or(false);
                    found.push(Repository { name: name.into(), url: url.into(), is_private });
                }
            }
        }
        let is_ours = |r: &Repository| r.name.ends_with(&format!("/{REPOSITORY}"));
        found.sort_by_cached_key(|r| (!is_ours(r), r.name.to_lowercase()));
        found.dedup();
        Ok(found)
    }

    /// Whether an address that was told is GitHub's own.
    fn is_here(&self, url: &str) -> bool {
        url.strip_prefix(&self.site).is_some_and(|path| path.starts_with('/'))
    }

    /// Every page of a list.
    fn all(&self, path: &str, list: &str, token: &str) -> Result<Vec<Value>> {
        const PAGE: usize = 100;
        let mut all = Vec::new();
        for page in 1..=20 {
            let mut said = self.read(&format!("{path}?per_page={PAGE}&page={page}"), token)?;
            let Value::Array(some) = said[list].take() else { return Err(odd(&said)) };
            let is_last = some.len() < PAGE;
            all.extend(some);
            if is_last {
                break;
            }
        }
        Ok(all)
    }

    fn sign(&self, path: &str, with: &[(&str, &str)]) -> Result<Value> {
        let fields: Vec<_> = std::iter::once(("client_id", self.client.as_str())).chain(with.iter().copied()).collect();
        let headers = vec![
            ("Accept".to_owned(), "application/json".to_owned()),
            ("Content-Type".to_owned(), "application/x-www-form-urlencoded".to_owned()),
        ];
        let url = format!("{}/{path}", self.site);
        self.send(&HttpRequest::post(url, headers, encode_form_body(&fields), PrivacyEntry::Sync))
    }

    fn read(&self, path: &str, token: &str) -> Result<Value> {
        let mut request = HttpRequest::get(format!("{}/{path}", self.api), PrivacyEntry::Sync);
        request.headers = vec![
            ("Accept".to_owned(), "application/vnd.github+json".to_owned()),
            ("X-GitHub-Api-Version".to_owned(), "2022-11-28".to_owned()),
            ("Authorization".to_owned(), format!("Bearer {token}")),
        ];
        self.send(&request)
    }

    fn send(&self, request: &HttpRequest) -> Result<Value> {
        let answer = (self.ask)(request).map_err(|error| match error {
            TransportError::Offline => Trouble::Away(String::new()),
            error => Trouble::Away(error.to_string()),
        })?;
        let said = || format!("{} {}", answer.status, answer.body.chars().take(200).collect::<String>());
        match answer.status {
            // What it said is not repeated: it may be a token in a form nobody asked for.
            200..=299 => serde_json::from_str(&answer.body).map_err(|_| Trouble::Odd("not JSON".into())),
            401 => Err(Trouble::SignIn),
            // Too many questions; GitHub says so with 403 as well.
            403 if answer.body.contains("rate limit") => Err(Trouble::Away(said())),
            403 | 404 => Err(Trouble::NoAccess(said())),
            408 | 429 | 500.. => Err(Trouble::Away(said())),
            _ => Err(Trouble::Odd(said())),
        }
    }
}

fn token(said: &Value, now: i64) -> Option<Token> {
    Some(Token {
        access: said["access_token"].as_str()?.to_owned(),
        renewal: said["refresh_token"].as_str().map(str::to_owned),
        until: said["expires_in"].as_i64().map(|seconds| now + seconds * 1000),
    })
}

/// An answer that cannot be used: only what GitHub calls the error, never a token.
fn odd(said: &Value) -> Trouble {
    let error = said["error_description"].as_str().or(said["error"].as_str()).unwrap_or("an answer without its parts");
    Trouble::Odd(error.to_owned())
}
