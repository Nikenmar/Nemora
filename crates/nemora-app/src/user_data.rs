//! The view's `UserData`: one JSON object assembled from the settings tables.
//!
//! Language, theme and preferences are shared settings (they may sync later); everything else is
//! this installation's own. Music folders are not stored here at all: they are the core's folder
//! list, which the scan owns, and the shell adds them (`apps/desktop/src-tauri/src/user_data.rs`).

use nemora_core::db::Db;
use nemora_core::playlists::{set_shared_setting, shared_setting};
use nemora_core::settings;
use serde_json::{Value, json};

const SHARED_KEYS: &[&str] = &["language", "theme", "preferences"];

/// What a profile that has never stored a value reads, as in 1.1.9.
fn defaults() -> Value {
    json!({
        "language": "system",
        "theme": { "isDarkMode": true, "useSystemTheme": false },
        "musicFolders": [],
        "preferences": {
            "autoLaunchApp": false,
            "isMiniPlayerAlwaysOnTop": false,
            "hideWindowOnClose": false,
            "openWindowAsHiddenOnSystemStart": false,
            "openWindowMaximizedOnStart": false,
            "saveLyricsInLrcFilesForSupportedSongs": false,
            "enableDiscordRPC": true,
            "enableObsWidget": false,
            "saveVerboseLogs": false
        },
        "windowPositions": {},
        "windowDiamensions": {},
        "windowState": "normal",
        "recentSearches": []
    })
}

/// Stored values over the defaults; objects merge one level deep so a preference added in a later
/// version reads its default in an older profile. `musicFolders` is left empty: the shell fills it.
pub fn get(db: &Db) -> nemora_core::Result<Value> {
    let mut out = defaults();
    let map = out.as_object_mut().expect("defaults are an object");
    let mut stored: Vec<(String, Value)> = Vec::new();
    for key in SHARED_KEYS {
        if let Some(value) = shared_setting(db, key)? {
            stored.push(((*key).to_owned(), value));
        }
    }
    // The imported 1.x folder tree is history only; queue and import keys are not the view's.
    stored.extend(settings::all_device(db)?.into_iter().filter(|(k, _)| {
        k != "musicFolders"
            && !k.starts_with("queue.")
            && !k.starts_with("import.")
            && !k.starts_with("rediscover.")
            && !k.starts_with(crate::net::spotify_page::KEPT_UNDER)
    }));
    for (key, value) in stored {
        match (map.get_mut(&key), value) {
            (Some(Value::Object(base)), Value::Object(over)) => base.extend(over),
            (_, value) => {
                map.insert(key, value);
            }
        }
    }
    Ok(out)
}

/// Whether the view starts dark: the stored `theme.isDarkMode`, which the shell keeps in step with
/// Windows while the theme follows the system (`platform/api/theme.ts`).
pub fn is_dark(db: &Db) -> nemora_core::Result<bool> {
    Ok(get(db)?["theme"]["isDarkMode"].as_bool().unwrap_or(true))
}

/// Local-only UI keys proven independent of every library order and derived cache
/// (`orders`, `search`, `albums_index`, `shuffle`, `guessr`).
pub fn is_quiet_key(key: &str) -> bool {
    matches!(key, "recentSearches" | "windowPositions" | "windowDiamensions" | "windowState")
}

/// Replaces one top-level key. Music folders change through their own commands.
pub fn set(db: &Db, key: &str, value: &Value) -> nemora_core::Result<()> {
    match key {
        "musicFolders" => Ok(()),
        _ if SHARED_KEYS.contains(&key) => set_shared_setting(db, key, value),
        _ => settings::set_device(db, key, value),
    }
}

/// Replaces one preference. All of them are stored, the defaults too, as the view does.
pub fn set_preference(db: &Db, key: &str, value: Value) -> nemora_core::Result<()> {
    let mut preferences = get(db)?["preferences"].take();
    if let Some(preferences) = preferences.as_object_mut() {
        preferences.insert(key.to_owned(), value);
    }
    set(db, "preferences", &preferences)
}

/// The playlists pinned to the sidebar, in the order they were pinned. Of this desktop alone; the
/// ones pinned on every device are `nemora_core::playlists::pinned`.
pub fn pinned_playlists(db: &Db) -> nemora_core::Result<Vec<String>> {
    Ok(serde_json::from_value(get(db)?["preferences"]["pinnedPlaylists"].take()).unwrap_or_default())
}

/// Pins a playlist after the others, or unpins it; the list as it is then.
pub fn toggle_pinned_playlist(db: &Db, playlist: &str) -> nemora_core::Result<Vec<String>> {
    let mut pinned = pinned_playlists(db)?;
    if pinned.iter().any(|id| id == playlist) {
        pinned.retain(|id| id != playlist);
    } else {
        pinned.push(playlist.to_owned());
    }
    set_preference(db, "pinnedPlaylists", json!(pinned))?;
    Ok(pinned)
}

/// The most searches that are kept.
const RECENT_SEARCHES: usize = 11;

/// What was searched for, the latest first.
pub fn recent_searches(db: &Db) -> nemora_core::Result<Vec<String>> {
    let kept = settings::device(db, "recentSearches")?;
    Ok(kept.and_then(|kept| serde_json::from_value(kept).ok()).unwrap_or_default())
}

/// Puts a search before the others; a blank one is not kept.
pub fn remember_search(db: &Db, search: &str) -> nemora_core::Result<()> {
    if search.trim().is_empty() {
        return Ok(());
    }
    let mut recent = recent_searches(db)?;
    recent.retain(|kept| kept != search);
    recent.insert(0, search.to_owned());
    recent.truncate(RECENT_SEARCHES);
    set_quiet_if_changed(db, "recentSearches", &json!(recent)).map(|_| ())
}

/// Forgets this search, or all of them.
pub fn forget_search(db: &Db, search: Option<&str>) -> nemora_core::Result<()> {
    let mut recent = recent_searches(db)?;
    recent.retain(|kept| search.is_some_and(|search| kept != search));
    set_quiet_if_changed(db, "recentSearches", &json!(recent)).map(|_| ())
}

/// Writes a quiet local key only if its stored value actually differs from `value`.
pub fn set_quiet_if_changed(db: &Db, key: &str, value: &Value) -> nemora_core::Result<bool> {
    let default_map = defaults();
    let current = settings::device(db, key)?.or_else(|| default_map.get(key).cloned());
    if current.as_ref() == Some(value) {
        return Ok(false);
    }
    settings::set_device(db, key, value)?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_latest_searches_are_kept_once_each() {
        let db = Db::open_in_memory().unwrap();
        remember_search(&db, "  ").unwrap();
        assert!(recent_searches(&db).unwrap().is_empty());
        for at in 0..12 {
            remember_search(&db, &format!("song {at}")).unwrap();
        }
        remember_search(&db, "song 5").unwrap();
        let recent = recent_searches(&db).unwrap();
        assert_eq!((recent.len(), recent[0].as_str(), recent[1].as_str()), (11, "song 5", "song 11"));
        assert!(!recent.contains(&"song 0".to_owned()));
        forget_search(&db, Some("song 11")).unwrap();
        assert_eq!(recent_searches(&db).unwrap()[..2], ["song 5", "song 10"]);
        forget_search(&db, None).unwrap();
        assert!(recent_searches(&db).unwrap().is_empty());
    }

    #[test]
    fn playlists_are_pinned_in_order_and_unpinned() {
        let db = Db::open_in_memory().unwrap();
        assert!(pinned_playlists(&db).unwrap().is_empty());
        set_preference(&db, "enableObsWidget", json!(true)).unwrap();
        toggle_pinned_playlist(&db, "b").unwrap();
        assert_eq!(toggle_pinned_playlist(&db, "a").unwrap(), ["b", "a"]);
        assert_eq!(toggle_pinned_playlist(&db, "b").unwrap(), ["a"]);
        assert_eq!(pinned_playlists(&db).unwrap(), ["a"]);
        assert_eq!(get(&db).unwrap()["preferences"]["enableObsWidget"], json!(true));
    }

    #[test]
    fn stored_values_merge_over_the_defaults_one_level_deep() {
        let db = Db::open_in_memory().unwrap();
        assert!(is_dark(&db).unwrap());
        set(&db, "theme", &json!({ "isDarkMode": false, "useSystemTheme": true })).unwrap();
        set(&db, "preferences", &json!({ "enableObsWidget": true })).unwrap();
        set(&db, "windowState", &json!("maximized")).unwrap();
        let data = get(&db).unwrap();
        assert!(!is_dark(&db).unwrap());
        assert_eq!(data["preferences"]["enableObsWidget"], json!(true));
        assert_eq!(data["preferences"]["enableDiscordRPC"], json!(true));
        assert_eq!(data["windowState"], json!("maximized"));
        assert_eq!(data["language"], json!("system"));
    }

    #[test]
    fn a_quiet_key_is_written_only_when_it_changes() {
        let db = Db::open_in_memory().unwrap();
        assert!(!set_quiet_if_changed(&db, "windowState", &json!("normal")).unwrap());
        assert!(set_quiet_if_changed(&db, "windowState", &json!("maximized")).unwrap());
    }
}
