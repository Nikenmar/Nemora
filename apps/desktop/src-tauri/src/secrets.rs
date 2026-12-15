//! Tauri bindings for secrets.

#[tauri::command]
#[cfg_attr(test, specta::specta)]
pub fn secrets_scrypt_key(secret: String) -> Result<Vec<u8>, String> {
    nemora_shell::secrets::secrets_scrypt_key(secret)
}
