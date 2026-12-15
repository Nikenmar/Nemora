//! Tauri bindings for i18n.

use nemora_shell::i18n::I18nArg;

#[tauri::command]
#[cfg_attr(test, specta::specta)]
pub fn i18n_t(
    language: String,
    key: String,
    args: Vec<(String, I18nArg)>,
    date_formats: Vec<(String, String)>,
) -> Result<String, String> {
    nemora_shell::i18n::i18n_t(language, key, args, date_formats)
}
