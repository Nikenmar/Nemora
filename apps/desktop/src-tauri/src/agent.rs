//! Tauri bindings for agent.

use nemora_shell::agent::{AgentSettings, Agents};
use nemora_shell::app::App;
use nemora_shell::commands::Res;
use serde_json::Value;
use tauri::State;

#[tauri::command]
#[cfg_attr(test, specta::specta)]
pub fn agent_reply(
    agents: State<'_, Agents>,
    request_id: f64,
    result: Option<Value>,
    error: Option<String>,
) -> Res<()> {
    nemora_shell::agent::agent_reply(agents.inner(), request_id, result, error)
}

#[tauri::command]
#[cfg_attr(test, specta::specta)]
pub fn agent_settings(app: State<'_, App>) -> Res<AgentSettings> {
    nemora_shell::agent::agent_settings(app.inner())
}

#[tauri::command]
#[cfg_attr(test, specta::specta)]
pub fn agent_set_access(app: State<'_, App>, access: String) -> Res<()> {
    nemora_shell::agent::agent_set_access(app.inner(), access)
}

#[tauri::command]
#[cfg_attr(test, specta::specta)]
pub fn agent_set_reever_access(app: State<'_, App>, access: String) -> Res<()> {
    nemora_shell::agent::agent_set_reever_access(app.inner(), access)
}

#[tauri::command]
#[cfg_attr(test, specta::specta)]
pub fn agent_log_clear(app: State<'_, App>) -> Res<()> {
    nemora_shell::agent::agent_log_clear(app.inner())
}
