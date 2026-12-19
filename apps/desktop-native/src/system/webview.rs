//! The web build's state left in WebView2, carried into the core at the native build's first start
//! (docs/gpui/06-platform-release.md, section 3). Since L1 the web view saves its state in the core
//! too, so this matters to someone who skipped those releases: their settings, queue, sorting and
//! equalizer are only in WebView2's `localStorage`, in a LevelDB database ([`super::leveldb`]).
//! The view's own keys came to the core later: 3.0.0 to 3.0.5 kept the sound, the headphone correction
//! and the resume position only there, and 3.0.6 still keeps Song Guessr so.
//!
//! The state is carried once, while the core has none of it (the own keys each, until the native build
//! has written anything), and as the web view would have made it at its next start (`checkLocalStorage` in `renderer/src/utils/localStorage.ts`): its storage
//! version, the migrations newer than it, then every key the defaults have filled in. The view's own
//! keys the core also keeps (the sound, the headphone correction, the resume position, Song Guessr)
//! come with it. The WebView2 folder is copied first and the copy read, and it is left in place.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};

use nemora_app::json::{self, Json, Object};
use nemora_app::store::{self, LOCAL_KEYS, Stamp, StoredTexts};
use nemora_app::view_state::{SLICES, defaults, fill_slice, slice_defaults};

use super::leveldb;

/// Where Tauri serves the web view from on Windows; `https` when `useHttpsScheme` is on.
const ORIGINS: [&str; 2] = ["http://tauri.localhost", "https://tauri.localhost"];

/// One of the web view's migrations of its storage: the version it brings it to, what it changes.
type Migration = (&'static str, fn(&mut Object));

/// The web view's migrations (`localStorageMigrations.ts`), in their order.
const MIGRATIONS: [Migration; 2] = [("2.4.2-stable", reset_equalizer), ("3.4.5-CMR-Fork", forget_predictive_search)];

/// The web build's `localStorage` database: `%LOCALAPPDATA%\com.cmrdevs.nemora\EBWebView\Default\
/// Local Storage\leveldb`, where Tauri keeps WebView2's data for the identifier.
pub fn folder() -> Option<PathBuf> {
    let local = std::env::var_os("LOCALAPPDATA")?;
    Some(PathBuf::from(local).join(r"com.cmrdevs.nemora\EBWebView\Default\Local Storage\leveldb"))
}

/// Carries the web view's state from the database in `leveldb` into the profile: all of it while the
/// core holds none, else the own keys it lacks, until the native build has written there itself.
/// Returns how many texts were written; `None` when there was nothing to carry.
pub fn carry_over(profile: &Path, leveldb: &Path) -> Result<Option<usize>, String> {
    if !leveldb.join("CURRENT").is_file() {
        return Ok(None);
    }
    let app = nemora_shell::app::App::open(profile).map_err(|error| format!("open the profile: {error}"))?;
    let stored = store::read_texts(&app.read()).map_err(|error| format!("read the view's state: {error}"))?;
    let is_saved = !stored.slices.is_empty();
    if is_saved && stored.written_by.as_deref() == Some(store::NATIVE) {
        return Ok(None);
    }
    let storage = local_storage(&read_copy(leveldb)?);
    let found = if is_saved { own_keys_lacked(&storage, &stored) } else { carried(&storage) };
    let Some(texts) = found else { return Ok(None) };
    let stamp = Stamp { now: nemora_core::time::now_ms() as f64, lib_rev: app.revision(), by: store::NATIVE };
    app.write_quiet(|db| store::write(db, &texts, stamp))
        .map_err(|error| format!("write the view's state: {error}"))?;
    Ok(Some(texts.len()))
}

/// The database read from a copy of its folder, so the web build's own files are only ever read
/// whole, never opened as a database.
fn read_copy(leveldb: &Path) -> Result<BTreeMap<Vec<u8>, Vec<u8>>, String> {
    let copy = std::env::temp_dir().join(format!("nemora-webview-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&copy);
    std::fs::create_dir_all(&copy).map_err(|error| format!("make {}: {error}", copy.display()))?;
    let copied = (|| {
        for entry in std::fs::read_dir(leveldb).map_err(|error| format!("list {}: {error}", leveldb.display()))? {
            let entry = entry.map_err(|error| error.to_string())?;
            let name = entry.file_name();
            if name == "LOCK" || !entry.file_type().is_ok_and(|kind| kind.is_file()) {
                continue;
            }
            std::fs::copy(entry.path(), copy.join(&name))
                .map_err(|error| format!("copy {}: {error}", name.to_string_lossy()))?;
        }
        leveldb::read(&copy)
    })();
    let _ = std::fs::remove_dir_all(&copy);
    copied
}

/// The app's `localStorage`, key to text, from the database's entries. Chromium keys an entry
/// `_<origin>\0` and the key, and stores key and value each after a byte naming its encoding.
pub fn local_storage(entries: &BTreeMap<Vec<u8>, Vec<u8>>) -> HashMap<String, String> {
    for origin in ORIGINS {
        let prefix = format!("_{origin}\0").into_bytes();
        let found: HashMap<String, String> = entries
            .range(prefix.clone()..)
            .take_while(|(key, _)| key.starts_with(&prefix))
            .filter_map(|(key, value)| Some((decoded(&key[prefix.len()..])?, decoded(value)?)))
            .collect();
        if !found.is_empty() {
            return found;
        }
    }
    HashMap::new()
}

/// Chromium's storage encoding: `0` and UTF-16 little-endian, or `1` and Latin-1.
fn decoded(bytes: &[u8]) -> Option<String> {
    match bytes.split_first()? {
        (0, utf16) if utf16.len() % 2 == 0 => String::from_utf16(
            &utf16.as_chunks::<2>().0.iter().map(|pair| u16::from_le_bytes(*pair)).collect::<Vec<_>>(),
        )
        .ok(),
        (1, latin1) => Some(latin1.iter().copied().map(char::from).collect()),
        _ => None,
    }
}

/// The texts the core keeps, as the web view would have made them at its next start: each slice,
/// and each of the view's own keys it had. `None` when the web view would have started from the
/// defaults: no storage, or no version beside it (`repairInvalidLocalStorage`).
pub fn carried(storage: &HashMap<String, String>) -> Option<HashMap<String, String>> {
    let mut version = storage.get("version")?.clone();
    let Ok(Json::Object(mut saved)) = json::parse(storage.get("localStorage")?) else { return None };
    for (migration, run) in MIGRATIONS {
        if !is_latest_version(migration, &version) {
            run(&mut saved);
            version = migration.to_owned();
        }
    }
    let mut texts = HashMap::new();
    for name in SLICES {
        // A slice the view could not read (a primitive where an object belongs) starts from its
        // defaults, as the core reads one.
        let fresh = slice_defaults(name).ok()?;
        let value = saved.get(name).and_then(|value| fill_slice(name, value).ok()).unwrap_or_else(|| fresh.clone());
        texts.insert(name.to_owned(), value.stringify());
    }
    for key in LOCAL_KEYS {
        if let Some(text) = storage.get(key) {
            texts.insert(key.to_owned(), text.clone());
        }
    }
    Some(texts)
}

/// The view's own keys that the core does not have yet, beside the slices a web release saved there.
fn own_keys_lacked(storage: &HashMap<String, String>, stored: &StoredTexts) -> Option<HashMap<String, String>> {
    let lacked: HashMap<_, _> = LOCAL_KEYS
        .into_iter()
        .filter(|key| !stored.local.contains_key(*key))
        .filter_map(|key| Some((key.to_owned(), storage.get(key)?.clone())))
        .collect();
    (!lacked.is_empty()).then_some(lacked)
}

fn reset_equalizer(saved: &mut Object) {
    if let Some(preset) = defaults().get("equalizerPreset") {
        saved.insert("equalizerPreset", preset.clone());
    }
}

fn forget_predictive_search(saved: &mut Object) {
    if let Some(Json::Object(preferences)) = saved.get("preferences") {
        let mut preferences = preferences.clone();
        if preferences.remove("isPredictiveSearchEnabled").is_some() {
            saved.insert("preferences", Json::Object(preferences));
        }
    }
}

/// `isLatestVersion(latest, current)` of the web view: whether `current` is at least `latest`.
/// Its parts are compared as text, as the view compares them, and versions of different pre-release
/// names count as up to date, so a `-stable` storage never runs a `-CMR-Fork` migration.
fn is_latest_version(latest: &str, current: &str) -> bool {
    let (Some((latest, latest_pre)), Some((current, current_pre))) = (version_parts(latest), version_parts(current))
    else {
        return false;
    };
    if latest_pre == current_pre {
        for (l, c) in latest.iter().zip(current) {
            if *l > c {
                return false;
            }
            if *l < c {
                return true;
            }
        }
        return true;
    }
    !(latest_pre.is_none() && current_pre.is_some())
}

/// Major, minor and patch, and the pre-release, of a version as the view's `semVerRegex` reads it.
fn version_parts(version: &str) -> Option<([&str; 3], Option<&str>)> {
    let version = version.strip_prefix('v').unwrap_or(version);
    let (version, build) = match version.split_once('+') {
        Some((version, build)) => (version, Some(build)),
        None => (version, None),
    };
    let is_word =
        |part: &str| !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'-');
    let is_number = |part: &str| {
        part == "0" || (!part.starts_with('0') && !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_digit()))
    };
    if build.is_some_and(|build| !build.split('.').all(is_word)) {
        return None;
    }
    let (core, pre) = match version.split_once('-') {
        Some((core, pre)) => (core, Some(pre)),
        None => (version, None),
    };
    let is_identifier =
        |part: &str| is_number(part) || (is_word(part) && !part.bytes().all(|byte| byte.is_ascii_digit()));
    if pre.is_some_and(|pre| !pre.split('.').all(is_identifier)) {
        return None;
    }
    let mut numbers = core.split('.');
    let parts = [numbers.next()?, numbers.next()?, numbers.next()?];
    (numbers.next().is_none() && parts.iter().all(|part| is_number(part))).then_some((parts, pre))
}

#[cfg(test)]
mod tests {
    use std::collections::{BTreeMap, HashMap};

    use nemora_app::json::{self, Json};
    use nemora_app::view_state::defaults;

    use nemora_app::store::StoredTexts;

    use super::{carried, is_latest_version, local_storage, own_keys_lacked};

    fn key(origin: &str, name: &str) -> Vec<u8> {
        let mut key = format!("_{origin}\0").into_bytes();
        key.push(1);
        key.extend_from_slice(name.as_bytes());
        key
    }

    fn latin1(text: &str) -> Vec<u8> {
        let mut value = vec![1];
        value.extend(text.chars().map(|c| c as u8));
        value
    }

    fn utf16(text: &str) -> Vec<u8> {
        let mut value = vec![0];
        value.extend(text.encode_utf16().flat_map(u16::to_le_bytes));
        value
    }

    #[test]
    fn the_apps_own_keys_in_either_encoding() {
        let entries: BTreeMap<Vec<u8>, Vec<u8>> = [
            (key("http://tauri.localhost", "version"), latin1("3.0.5-stable")),
            (key("http://tauri.localhost", "nemora.sound"), utf16("{\"name\":\"Пианино\"}")),
            (key("http://another.site", "version"), latin1("9.9.9")),
            (b"META:http://tauri.localhost".to_vec(), vec![8, 1]),
            (b"VERSION".to_vec(), b"1".to_vec()),
        ]
        .into_iter()
        .collect();
        let storage = local_storage(&entries);
        assert_eq!(storage.len(), 2);
        assert_eq!(storage["version"], "3.0.5-stable");
        assert_eq!(storage["nemora.sound"], "{\"name\":\"Пианино\"}");
    }

    #[test]
    fn versions_compared_as_the_web_view_compares_them() {
        assert!(is_latest_version("2.4.2-stable", "3.0.5-stable"));
        assert!(is_latest_version("2.4.2-stable", "2.4.2-stable"));
        assert!(!is_latest_version("2.4.2-stable", "2.4.1-stable"));
        // Parts are text: "10" sorts before "9".
        assert!(!is_latest_version("9.0.0-stable", "10.0.0-stable"));
        // A different pre-release name is up to date; none against one is not.
        assert!(is_latest_version("3.4.5-CMR-Fork", "3.0.5-stable"));
        assert!(is_latest_version("2.4.2-stable", "1.0.0"));
        assert!(!is_latest_version("2.4.2", "3.0.0-stable"));
        assert!(!is_latest_version("2.4.2-stable", "not a version"));
        assert!(is_latest_version("v1.2.3-beta.1+build.5", "1.2.4-beta.1"));
    }

    fn storage(version: Option<&str>, saved: &str) -> HashMap<String, String> {
        let mut storage = HashMap::from([("localStorage".to_owned(), saved.to_owned())]);
        if let Some(version) = version {
            storage.insert("version".to_owned(), version.to_owned());
        }
        storage
    }

    /// 3.0.5 saved its slices in the core, the sound and the rest of its own keys only in the view.
    #[test]
    fn the_own_keys_that_an_earlier_release_left_in_the_view() {
        let mut kept = storage(Some("3.0.5-stable"), "{}");
        kept.insert("nemora.sound".to_owned(), "{\"semitones\":-2}".to_owned());
        kept.insert("nemora.correction".to_owned(), "{\"model\":\"old\"}".to_owned());
        let mut stored = StoredTexts::default();
        stored.local.insert("nemora.correction".to_owned(), "{\"model\":\"new\"}".to_owned());
        let lacked = own_keys_lacked(&kept, &stored).unwrap();
        assert_eq!(lacked, HashMap::from([("nemora.sound".to_owned(), "{\"semitones\":-2}".to_owned())]));

        stored.local.extend(lacked);
        assert_eq!(own_keys_lacked(&kept, &stored), None);
    }

    fn slice(texts: &HashMap<String, String>, name: &str) -> Json {
        json::parse(&texts[name]).unwrap()
    }

    #[test]
    fn the_state_as_the_web_view_would_start_with_it() {
        let saved = r#"{"preferences":{"isReducedMotion":true,"isPredictiveSearchEnabled":true},"equalizerPreset":{"thirtyTwoHertzFilter":4},"sortingStates":{"songsPage":"dateAddedAscending"},"duels":"none"}"#;
        let mut kept = storage(Some("3.0.5-stable"), saved);
        kept.insert("nemora.sound".to_owned(), "{\"semitones\":-2}".to_owned());
        kept.insert("someoneElses".to_owned(), "1".to_owned());
        let texts = carried(&kept).unwrap();
        assert_eq!(texts.len(), 11, "ten slices and the sound");
        assert_eq!(texts["nemora.sound"], "{\"semitones\":-2}");
        let preferences = slice(&texts, "preferences");
        assert_eq!(preferences.get("isReducedMotion"), Some(&Json::Bool(true)));
        // The CMR-Fork migration is not one a `-stable` storage runs.
        assert_eq!(preferences.get("isPredictiveSearchEnabled"), Some(&Json::Bool(true)));
        assert_eq!(preferences.get("defaultPageOnStartUp").map(Json::stringify).as_deref(), Some("\"Home\""));
        assert_eq!(
            slice(&texts, "equalizerPreset").get("thirtyTwoHertzFilter").map(Json::stringify).as_deref(),
            Some("4")
        );
        assert_eq!(
            slice(&texts, "sortingStates").get("songsPage").map(Json::stringify).as_deref(),
            Some("\"dateAddedAscending\"")
        );
        assert_eq!(slice(&texts, "sortingStates").get("albumsPage").map(Json::stringify).as_deref(), Some("\"aToZ\""));
        assert_eq!(texts["queue"], defaults().get("queue").unwrap().stringify());
        assert_eq!(
            texts["duels"],
            defaults().get("duels").unwrap().stringify(),
            "an unreadable slice starts from its defaults"
        );

        // An older storage gets the flat equalizer its migration gives.
        let texts = carried(&storage(Some("2.4.0-stable"), saved)).unwrap();
        assert_eq!(texts["equalizerPreset"], defaults().get("equalizerPreset").unwrap().stringify());
        // A CMR-Fork storage from before 3.4.5 loses the predictive search flag.
        let texts = carried(&storage(Some("3.4.0-CMR-Fork"), saved)).unwrap();
        assert_eq!(slice(&texts, "preferences").get("isPredictiveSearchEnabled"), None);
        // Without a version the web view starts from the defaults: nothing to carry.
        assert_eq!(carried(&storage(None, saved)), None);
        assert_eq!(carried(&storage(Some("3.0.5-stable"), "[]")), None);
    }
}
