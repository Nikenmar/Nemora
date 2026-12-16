//! The agents' door (PLAN/22): a named pipe the MCP server (`nemora-mcp.exe`) talks to while the
//! app runs. One JSON line in, one JSON line out per connection:
//! `{"id":1,"method":"view.play","params":{...},"agent":"claude-code"}` ->
//! `{"id":1,"result":...}` or `{"id":1,"error":"..."}`.
//!
//! - **Local only, this user**: the pipe refuses remote clients and is named after the user.
//! - **The app decides**: every method has an access level, checked here against the user's setting
//!   (`agent.access`: off, read, control - the default -, full); an agent cannot raise it. Reever,
//!   the user's voice launcher, has a level of its own (`agent.access.reever`, see [`is_reever`]).
//! - **The view acts** for what lives there (playback, the queue, pages): the request goes to the
//!   webview as an event, which answers through `agent_reply`.
//! - **A log** (`agent.log`, the latest 200) of what agents changed, shown in Settings.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use nemora_core::db::Db;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::sync::oneshot;

use crate::app::App;
use crate::commands::{Res, fail};

/// Overrides the pipe's name (tests and the stand, which must not take the user's).
pub const PIPE_ENV: &str = "NEMORA_AGENT_PIPE";
const ACCESS_KEY: &str = "agent.access";
/// Reever's own level, apart from the other agents' (nemora-mcp reads it too: `control::access_key`).
const REEVER_ACCESS_KEY: &str = "agent.access.reever";
/// Set the first time Reever knocks: from then on Settings shows its own row.
const REEVER_SEEN_KEY: &str = "agent.reever.seen";
const LOG_KEY: &str = "agent.log";
const LOG_LIMIT: usize = 200;
const VIEW_TIMEOUT: Duration = Duration::from_secs(10);
/// `view.wait_change` may wait this long for the song to change.
const WAIT_LIMIT: Duration = Duration::from_secs(600);

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Level {
    Off,
    Read,
    Control,
    Full,
}

impl Level {
    fn parse(value: &str) -> Option<Self> {
        match value {
            "off" => Some(Self::Off),
            "read" => Some(Self::Read),
            "control" => Some(Self::Control),
            "full" => Some(Self::Full),
            _ => None,
        }
    }

    fn name(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::Read => "read",
            Self::Control => "control",
            Self::Full => "full",
        }
    }
}

/// What a method needs; `None`: no such method.
pub fn level_of(method: &str) -> Option<Level> {
    Some(match method {
        // Answered at any level, `off` included: it is how an agent learns what it may do.
        "app.status" => Level::Off,
        "view.now" | "view.queue" | "view.wait_change" => Level::Read,
        "view.play" | "view.pause" | "view.resume" | "view.next" | "view.previous" | "view.seek" | "view.volume"
        | "view.mute" | "view.repeat" | "view.shuffle" | "view.queue_add" | "view.queue_remove" | "view.queue_move"
        | "view.queue_clear" | "view.open" | "view.notify" => Level::Control,
        other => return crate::agent_library::level_of(other),
    })
}

pub fn pipe_name() -> String {
    match std::env::var(PIPE_ENV) {
        Ok(name) if !name.trim().is_empty() => format!(r"\\.\pipe\{}", name.trim()),
        _ => {
            let user: String = std::env::var("USERNAME")
                .unwrap_or_default()
                .chars()
                .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
                .collect();
            format!(r"\\.\pipe\nemora-agent-{user}")
        }
    }
}

#[derive(Default)]
pub struct Agents {
    next: AtomicU64,
    waiting: Mutex<HashMap<u64, oneshot::Sender<Answer>>>,
}

/// Reever, the user's voice launcher, is checked against a level of its own, so that holding AI
/// agents back (Read, Nothing) does not silence the user's own voice. It is known by the name its
/// MCP client gives (`clientInfo` name `reever` or title `Reever`), which nemora-mcp passes on as
/// the agent. A convenience, not a security boundary: the pipe is local and this user's alone, and
/// any client could call itself Reever.
pub fn is_reever(agent: &str) -> bool {
    agent.trim().eq_ignore_ascii_case("reever")
}

fn level_at(db: &Db, key: &str) -> Option<Level> {
    nemora_core::settings::device(db, key).ok().flatten().and_then(|v| v.as_str().and_then(Level::parse))
}

/// What the user lets agents do.
pub fn access(app: &App) -> Level {
    level_at(&app.read(), ACCESS_KEY).unwrap_or(Level::Control)
}

/// What the user lets this agent do: Reever's own level, or the one for every agent.
pub fn access_for(app: &App, agent: &str) -> Level {
    if is_reever(agent) { level_at(&app.read(), REEVER_ACCESS_KEY).unwrap_or(Level::Control) } else { access(app) }
}

fn mark_reever_seen(app: &App) {
    if nemora_core::settings::device(&app.read(), REEVER_SEEN_KEY).ok().flatten().is_none() {
        let _ = app.write_quiet(|db| nemora_core::settings::set_device(db, REEVER_SEEN_KEY, &Value::Bool(true)));
    }
}

/// Reever's level for Settings, once Reever has knocked or the user has set one; `None` keeps its
/// row hidden from everyone who does not use it.
fn reever_setting(db: &Db) -> Option<Level> {
    let seen = nemora_core::settings::device(db, REEVER_SEEN_KEY).ok().flatten().is_some();
    let set = level_at(db, REEVER_ACCESS_KEY);
    if seen || set.is_some() { Some(set.unwrap_or(Level::Control)) } else { None }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct LogEntry {
    /// Milliseconds since the epoch.
    pub at: f64,
    pub agent: String,
    pub method: String,
    /// What it did, in a few words.
    pub detail: String,
}

fn log(app: &App, agent: &str, method: &str, params: &Value) {
    let detail = summary(method, params);
    let entry = LogEntry { at: now_ms() as f64, agent: agent.to_owned(), method: method.to_owned(), detail };
    let _ = app.write_quiet(|db| {
        let mut list: Vec<LogEntry> = nemora_core::settings::device(db, LOG_KEY)?
            .and_then(|v| serde_json::from_value(v).ok())
            .unwrap_or_default();
        list.push(entry);
        if list.len() > LOG_LIMIT {
            let extra = list.len() - LOG_LIMIT;
            list.drain(..extra);
        }
        nemora_core::settings::set_device(db, LOG_KEY, &serde_json::to_value(&list).unwrap_or(Value::Null))
    });
}

/// A line for the log: the method's arguments, short.
fn summary(method: &str, params: &Value) -> String {
    let text = params.to_string();
    let text =
        if text.chars().count() > 160 { format!("{}…", text.chars().take(160).collect::<String>()) } else { text };
    match text.as_str() {
        "null" | "{}" => method.to_owned(),
        _ => format!("{method} {text}"),
    }
}

fn now_ms() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64)
}

/// One JSON line sent by the MCP client.
#[derive(Debug, Deserialize)]
pub struct Request {
    #[serde(default)]
    pub id: Value,
    pub method: String,
    #[serde(default)]
    pub params: Value,
    #[serde(default)]
    pub agent: Option<String>,
}

/// The result or error returned to an agent by the view or the library.
pub type Answer = Result<Value, String>;

/// One JSON line returned over the pipe, including the request id.
pub type Reply = Value;

/// One `view.<method>` request handed to a native window without a web view.
#[derive(Debug, Clone)]
pub struct ViewRequest {
    pub id: u64,
    /// Method name without the `view.` prefix (for example `"now"`, `"play"`, `"wait_change"`).
    pub method: String,
    pub params: Value,
    pub agent: String,
}

/// Starts one `view.*` request in a native window and sends the answer on the oneshot channel.
pub type ViewHandler = Arc<dyn Fn(ViewRequest, oneshot::Sender<Answer>) + Send + Sync>;

/// Returns the pipe server to spawn. A stand or bench run opens it only under its own name (`NEMORA_AGENT_PIPE`).
pub fn server(handle: impl crate::Host) -> Option<impl Future<Output = ()> + Send + 'static> {
    server_inner(handle, None)
}

/// Returns the pipe server for a window without a web view, answering `view.*` requests through `view`.
pub fn server_with(
    handle: impl crate::Host,
    view: impl Fn(ViewRequest, oneshot::Sender<Answer>) + Send + Sync + 'static,
) -> Option<impl Future<Output = ()> + Send + 'static> {
    server_inner(handle, Some(Arc::new(view)))
}

fn server_inner(
    handle: impl crate::Host,
    view: Option<ViewHandler>,
) -> Option<impl Future<Output = ()> + Send + 'static> {
    if crate::bench::dir().is_some() && std::env::var_os(PIPE_ENV).is_none() {
        return None;
    }
    Some(async move {
        if let Err(error) = serve(handle, view).await {
            log::warn!("the agents' pipe is closed: {error}");
        }
    })
}

/// The agents' door of a window without a web view, on a thread of its own. It closes when this is
/// dropped.
pub struct Door {
    close: Option<oneshot::Sender<()>>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl Door {
    /// `view` answers what is asked of the player and the window. `None` without a door
    /// ([`server`] says when).
    pub fn open(
        host: impl crate::Host,
        view: impl Fn(ViewRequest, oneshot::Sender<Answer>) + Send + Sync + 'static,
    ) -> Res<Option<Self>> {
        let Some(server) = server_with(host, view) else { return Ok(None) };
        let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build().map_err(|e| e.to_string())?;
        let (close, closed) = oneshot::channel();
        let serve = move || {
            runtime.block_on(async {
                tokio::select! {
                    () = server => {}
                    _ = closed => {}
                }
            });
        };
        let thread =
            std::thread::Builder::new().name("nemora-agents".into()).spawn(serve).map_err(|e| e.to_string())?;
        Ok(Some(Self { close: Some(close), thread: Some(thread) }))
    }
}

impl Drop for Door {
    fn drop(&mut self) {
        drop(self.close.take());
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

#[cfg(windows)]
async fn serve(handle: impl crate::Host, view: Option<ViewHandler>) -> std::io::Result<()> {
    use tokio::net::windows::named_pipe::ServerOptions;
    let name = pipe_name();
    // The first instance: another program holding the name is never served in its place.
    let mut server = ServerOptions::new().first_pipe_instance(true).reject_remote_clients(true).create(&name)?;
    loop {
        server.connect().await?;
        let client = server;
        server = ServerOptions::new().reject_remote_clients(true).create(&name)?;
        let handle = handle.clone();
        let view = view.clone();
        tokio::spawn(async move {
            let (read, mut write) = tokio::io::split(client);
            let mut line = String::new();
            if BufReader::new(read).read_line(&mut line).await.unwrap_or(0) == 0 {
                return;
            }
            let reply: Reply = match serde_json::from_str::<Request>(&line) {
                Ok(request) => {
                    let id = request.id.clone();
                    match dispatch(&handle, request, view.as_ref()).await {
                        Ok(result) => json!({ "id": id, "result": result }),
                        Err(error) => json!({ "id": id, "error": error }),
                    }
                }
                Err(error) => json!({ "id": Value::Null, "error": format!("not a request: {error}") }),
            };
            let _ = write.write_all(format!("{reply}\n").as_bytes()).await;
            let _ = write.flush().await;
        });
    }
}

#[cfg(not(windows))]
async fn serve(_handle: impl crate::Host, _view: Option<ViewHandler>) -> std::io::Result<()> {
    Ok(())
}

/// Runs one agent request using `view` to answer `view.*` methods instead of emitting to a web view.
pub async fn dispatch_with(handle: &impl crate::Host, request: Request, view: &ViewHandler) -> Answer {
    dispatch(handle, request, Some(view)).await
}

async fn dispatch(handle: &impl crate::Host, request: Request, view: Option<&ViewHandler>) -> Answer {
    let app = handle.app();
    let need = level_of(&request.method).ok_or_else(|| format!("Nemora knows no method `{}`.", request.method))?;
    let agent = request.agent.clone().unwrap_or_else(|| "an agent".to_owned());
    let reever = is_reever(&agent);
    if reever {
        mark_reever_seen(app);
    }
    let allowed = access_for(app, &agent);
    if allowed < need {
        let (who, place) =
            if reever { ("Reever", "Settings, AI agents, Reever") } else { ("agents", "Settings, AI agents") };
        return Err(match allowed {
            Level::Off => format!("The user has turned {who} off in Nemora ({place})."),
            _ => format!(
                "Nemora lets {who} {} only; this needs `{}`. The user can change it in {place}.",
                allowed.name(),
                need.name()
            ),
        });
    }
    let result = match request.method.as_str() {
        "app.status" => Ok(json!({ "version": env!("CARGO_PKG_VERSION"), "access": allowed.name() })),
        method if method.starts_with("view.") => {
            let short = &method["view.".len()..];
            match view {
                Some(handler) => ask_handler(handle, handler, short, &request.params, &agent).await,
                None => ask_view(handle, short, &request.params, &agent).await,
            }
        }
        method if method.starts_with("library.") || method.starts_with("files.") => {
            crate::agent_library::run(handle, method, &request.params, allowed).await
        }
        other => Err(format!("`{other}` is not served yet.")),
    }?;
    // A dry run changes nothing; a write that went through is logged whatever its method's level.
    let wrote = result.get("dryRun") == Some(&Value::Bool(false));
    if need >= Level::Control || wrote {
        log(app, &agent, &request.method, &request.params);
    }
    Ok(result)
}

fn view_timeout(method: &str, params: &Value) -> Duration {
    if method == "wait_change" {
        let asked = params.get("timeoutSeconds").and_then(Value::as_f64).unwrap_or(120.0).clamp(1.0, 600.0);
        Duration::from_secs_f64(asked + 5.0).min(WAIT_LIMIT)
    } else {
        VIEW_TIMEOUT
    }
}

/// Asks a native view handler, applying the same request ids and timeouts as [`ask_view`].
async fn ask_handler(
    handle: &impl crate::Host,
    handler: &ViewHandler,
    method: &str,
    params: &Value,
    agent: &str,
) -> Answer {
    let id = handle.agents().next.fetch_add(1, Ordering::Relaxed) + 1;
    let (tx, rx) = oneshot::channel();
    let timeout = view_timeout(method, params);
    handler(ViewRequest { id, method: method.to_owned(), params: params.clone(), agent: agent.to_owned() }, tx);
    match tokio::time::timeout(timeout, rx).await {
        Ok(Ok(result)) => result,
        Ok(Err(_)) => Err("Nemora's window closed before it answered.".to_owned()),
        Err(_) => Err("Nemora's window did not answer in time.".to_owned()),
    }
}

/// Asks the view, which owns playback, the queue and the pages.
async fn ask_view(handle: &impl crate::Host, method: &str, params: &Value, agent: &str) -> Answer {
    let agents = handle.agents();
    let id = agents.next.fetch_add(1, Ordering::Relaxed) + 1;
    let (tx, rx) = oneshot::channel();
    agents.waiting.lock().unwrap_or_else(|e| e.into_inner()).insert(id, tx);
    let timeout = view_timeout(method, params);
    handle.emit(
        "nemora://agent-request",
        json!({ "requestId": id, "method": method, "params": params, "agent": agent }),
    )?;
    let answer = tokio::time::timeout(timeout, rx).await;
    agents.waiting.lock().unwrap_or_else(|e| e.into_inner()).remove(&id);
    match answer {
        Ok(Ok(result)) => result,
        Ok(Err(_)) => Err("Nemora's window closed before it answered.".to_owned()),
        Err(_) => Err("Nemora's window did not answer in time.".to_owned()),
    }
}

/// The view's answer to an agent's request.
pub fn agent_reply(agents: &Agents, request_id: f64, result: Option<Value>, error: Option<String>) -> Res<()> {
    let sender = agents.waiting.lock().unwrap_or_else(|e| e.into_inner()).remove(&(request_id as u64));
    if let Some(sender) = sender {
        let _ = sender.send(match error {
            Some(error) => Err(error),
            None => Ok(result.unwrap_or(Value::Null)),
        });
    }
    Ok(())
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct AgentSettings {
    /// off, read, control or full.
    pub access: String,
    /// Reever's own level (off, read, control or full) once Reever has used Nemora; `None` hides
    /// its row.
    pub reever: Option<String>,
    /// `nemora-mcp.exe` beside the app, when it is there.
    pub mcp_path: Option<String>,
    pub pipe: String,
    /// What agents did, newest first.
    pub log: Vec<LogEntry>,
}

pub fn mcp_path() -> Option<std::path::PathBuf> {
    // The installer puts it beside nemora.exe; a development build finds the one cargo built there.
    let path = std::env::current_exe().ok()?.parent()?.join("nemora-mcp.exe");
    path.exists().then_some(path)
}

pub fn agent_settings(app: &App) -> Res<AgentSettings> {
    settings_of(&app.read())
}

/// The same of any profile that can be read.
pub fn settings_of(db: &Db) -> Res<AgentSettings> {
    let mut log: Vec<LogEntry> = nemora_core::settings::device(db, LOG_KEY)
        .map_err(fail)?
        .and_then(|v| serde_json::from_value(v).ok())
        .unwrap_or_default();
    log.reverse();
    Ok(AgentSettings {
        access: level_at(db, ACCESS_KEY).unwrap_or(Level::Control).name().to_owned(),
        reever: reever_setting(db).map(|level| level.name().to_owned()),
        mcp_path: mcp_path().map(|p| p.display().to_string()),
        pipe: pipe_name(),
        log,
    })
}

pub fn agent_set_access(app: &App, access: String) -> Res<()> {
    let level = Level::parse(&access).ok_or_else(|| fail("access is off, read, control or full"))?;
    app.write_quiet(|db| nemora_core::settings::set_device(db, ACCESS_KEY, &Value::from(level.name()))).map_err(fail)
}

pub fn agent_set_reever_access(app: &App, access: String) -> Res<()> {
    let level = Level::parse(&access).ok_or_else(|| fail("access is off, read, control or full"))?;
    app.write_quiet(|db| nemora_core::settings::set_device(db, REEVER_ACCESS_KEY, &Value::from(level.name())))
        .map_err(fail)
}

pub fn agent_log_clear(app: &App) -> Res<()> {
    app.write_quiet(|db| nemora_core::settings::set_device(db, LOG_KEY, &json!([]))).map_err(fail)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn levels_order_and_every_method_has_one() {
        assert!(Level::Off < Level::Read && Level::Read < Level::Control && Level::Control < Level::Full);
        assert_eq!(level_of("app.status"), Some(Level::Off), "an agent turned off still learns that it is");
        assert_eq!(level_of("view.now"), Some(Level::Read));
        assert_eq!(level_of("view.play"), Some(Level::Control));
        assert_eq!(level_of("delete.everything"), None);
        for name in ["off", "read", "control", "full"] {
            assert_eq!(Level::parse(name).map(Level::name), Some(name));
        }
    }

    #[test]
    fn reever_is_known_by_its_client_name() {
        for name in ["Reever", "reever", " REEVER "] {
            assert!(is_reever(name), "{name}");
        }
        for name in ["Claude Code", "an agent", "reever-39", "Reever Agent", ""] {
            assert!(!is_reever(name), "{name}");
        }
    }

    #[test]
    fn reever_has_a_level_of_its_own() {
        let dir = std::env::temp_dir().join(format!("nemora-agent-levels-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let app = App::open(&dir).unwrap();
        let set = |key: &str, level: &str| {
            app.write_quiet(|db| nemora_core::settings::set_device(db, key, &Value::from(level))).unwrap();
        };

        assert_eq!(access_for(&app, "Claude Code"), Level::Control);
        assert_eq!(access_for(&app, "Reever"), Level::Control);
        assert_eq!(reever_setting(&app.read()), None, "no row for Reever until it knocks");

        // Agents held back: Reever keeps its default.
        set(ACCESS_KEY, "read");
        assert_eq!(access_for(&app, "Claude Code"), Level::Read);
        assert_eq!(access_for(&app, "Reever"), Level::Control);
        set(ACCESS_KEY, "off");
        assert_eq!(access_for(&app, "reever"), Level::Control);

        mark_reever_seen(&app);
        mark_reever_seen(&app);
        assert_eq!(reever_setting(&app.read()), Some(Level::Control));

        // And the other way round: Reever turned off, agents untouched.
        set(ACCESS_KEY, "full");
        set(REEVER_ACCESS_KEY, "off");
        assert_eq!(access_for(&app, "Reever"), Level::Off);
        assert_eq!(access_for(&app, "Claude Code"), Level::Full);
        assert_eq!(access(&app), Level::Full);
        assert_eq!(reever_setting(&app.read()), Some(Level::Off));

        drop(app);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_log_line_is_short() {
        let long = json!({ "songIds": vec!["abcdefghijklmnopqrstuvwxyz"; 20] });
        assert!(summary("view.play", &long).chars().count() < 200);
        assert_eq!(summary("view.pause", &json!({})), "view.pause");
    }

    #[test]
    fn dispatch_with_routes_view_methods_to_native_handler_with_access_and_logging() {
        let dir = std::env::temp_dir().join(format!("nemora-agent-native-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let host = crate::native::Native::new(App::open(&dir).unwrap(), |_, _| {});
        let runtime = tokio::runtime::Builder::new_current_thread().enable_time().build().unwrap();

        let seen: Arc<Mutex<Vec<ViewRequest>>> = Arc::new(Mutex::new(Vec::new()));
        let seen_clone = Arc::clone(&seen);
        let handler: ViewHandler = Arc::new(move |req, reply| {
            seen_clone.lock().unwrap().push(req.clone());
            let answer = match req.method.as_str() {
                "now" => Ok(json!({ "songId": null, "playing": false })),
                "open" => Ok(json!({ "opened": "Settings" })),
                "drop" => return,
                other => Err(format!("the view knows no {other}")),
            };
            let _ = reply.send(answer);
        });

        let now = runtime
            .block_on(dispatch_with(
                &host,
                Request {
                    id: json!(1),
                    method: "view.now".to_owned(),
                    params: json!({}),
                    agent: Some("Bot".to_owned()),
                },
                &handler,
            ))
            .unwrap();
        assert_eq!(now, json!({ "songId": null, "playing": false }));

        let opened = runtime
            .block_on(dispatch_with(
                &host,
                Request {
                    id: json!(2),
                    method: "view.open".to_owned(),
                    params: json!({ "page": "settings" }),
                    agent: Some("Bot".to_owned()),
                },
                &handler,
            ))
            .unwrap();
        assert_eq!(opened, json!({ "opened": "Settings" }));

        // Control call is logged; read call is not.
        let settings = agent_settings(crate::Host::app(&host)).unwrap();
        assert_eq!(settings.log.len(), 1);
        assert_eq!(settings.log[0].method, "view.open");
        assert_eq!(settings.log[0].agent, "Bot");

        // Turning access to `read` blocks `view.open` before calling the native handler.
        agent_set_access(crate::Host::app(&host), "read".to_owned()).unwrap();
        let blocked = runtime
            .block_on(dispatch_with(
                &host,
                Request {
                    id: json!(3),
                    method: "view.open".to_owned(),
                    params: json!({ "page": "home" }),
                    agent: Some("Bot".to_owned()),
                },
                &handler,
            ))
            .unwrap_err();
        assert!(blocked.contains("read only"), "{blocked}");

        let calls = seen.lock().unwrap();
        assert_eq!(calls.len(), 2);
        assert_eq!(calls[0].method, "now");
        assert_eq!(calls[1].method, "open");
        assert!(calls[1].id > calls[0].id);
        drop(calls);

        // Dropping the reply sender reports window closed.
        let closing: ViewHandler = Arc::new(|_req, _reply| {});
        let closed = runtime
            .block_on(dispatch_with(
                &host,
                Request { id: json!(4), method: "view.now".to_owned(), params: json!({}), agent: None },
                &closing,
            ))
            .unwrap_err();
        assert_eq!(closed, "Nemora's window closed before it answered.");

        drop(host);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
