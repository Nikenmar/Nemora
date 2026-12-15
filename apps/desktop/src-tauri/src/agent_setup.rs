//! Tauri bindings for agent setup.

use nemora_shell::agent_setup::{AgentTarget, SetupDone};
use nemora_shell::commands::Res;

#[tauri::command]
#[cfg_attr(test, specta::specta)]
pub fn agent_targets() -> Res<Vec<AgentTarget>> {
    nemora_shell::agent_setup::agent_targets()
}

#[tauri::command]
#[cfg_attr(test, specta::specta)]
pub async fn agent_setup(target: String) -> Res<SetupDone> {
    nemora_shell::agent_setup::agent_setup(target).await
}
