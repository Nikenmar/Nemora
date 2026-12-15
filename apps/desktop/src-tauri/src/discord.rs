//! Tauri bindings for discord.

use nemora_shell::discord::DiscordActivity;

#[tauri::command]
#[cfg_attr(test, specta::specta)]
pub async fn discord_connect(client_id: String) -> Result<(), String> {
    nemora_shell::discord::discord_connect(client_id).await
}

#[tauri::command]
#[cfg_attr(test, specta::specta)]
pub async fn discord_set_activity(activity: DiscordActivity) -> Result<(), String> {
    nemora_shell::discord::discord_set_activity(activity).await
}

#[tauri::command]
#[cfg_attr(test, specta::specta)]
pub async fn discord_disconnect() -> Result<(), String> {
    nemora_shell::discord::discord_disconnect().await
}
