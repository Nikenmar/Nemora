//! Nemora Cloud Sync on the desktop: `nemora_app::cloud` at home in the open profile.

use std::path::{Path, PathBuf};

use nemora_app::cloud::github::GitHub;
use nemora_app::cloud::{Cloud, Home};
use nemora_app::net::NetClient;
use nemora_core::covers::CoverStore;
use nemora_core::db::Db;
use nemora_core::settings;
use nemora_core::sync::music::{Coming, Folder, PlainFolder};
use nemora_core::sync::{Device, Report, SyncError};
use serde_json::Value;

use crate::Host;
use crate::commands::notify;

/// Told whenever [`Cloud::status`] is another one.
pub const TOLD: &str = "nemora://cloud";
/// `settings_device` key of the sign-in, sealed for this Windows user and this profile.
const SECRET: &str = "cloud.signIn";
/// The address of a GitHub made up for trials, in builds that are not for users.
#[cfg(debug_assertions)]
const TRIAL: &str = "NEMORA_SYNC_GITHUB";

/// Syncs the profile from now on, if the user has asked for it, and waits to be asked if not.
pub fn start(host: impl Host) -> Result<Cloud, String> {
    let net = NetClient::new();
    let github = GitHub::new(move |request| net.send(request));
    #[cfg(debug_assertions)]
    let github = match std::env::var(TRIAL) {
        Ok(address) => github.at(&address),
        Err(_) => github,
    };
    Cloud::start(Desktop(host), github).map_err(|error| format!("the thread of Cloud Sync: {error}"))
}

struct Desktop<H>(H);

impl<H: Host> Desktop<H> {
    /// What the sign-in is sealed with besides the Windows user: a copy of the profile somewhere else
    /// does not begin to sync by itself.
    fn place(&self) -> Vec<u8> {
        self.0.app().profile.to_string_lossy().to_lowercase().into_bytes()
    }
}

impl<H: Host> Home for Desktop<H> {
    fn library(&self, work: &mut dyn FnMut(&mut Db) -> Result<(), SyncError>) -> Result<(), SyncError> {
        self.0.app().lend(work)
    }

    fn covers(&self) -> CoverStore {
        CoverStore::new(self.0.app().profile.join("covers"))
    }

    fn revision(&self) -> u64 {
        self.0.app().revision()
    }

    fn back_up(&self) -> Result<(), String> {
        let app = self.0.app();
        nemora_app::cloud::back_up(&app.read(), &app.profile)
    }

    fn secret(&self) -> Option<String> {
        let kept = settings::device(&self.0.app().read(), SECRET).ok()??;
        match open(&unhex(kept.as_str()?)?, &self.place()) {
            Ok(secret) => String::from_utf8(secret).ok(),
            Err(error) => {
                log::warn!("cloud sync: the sign-in is of another user or profile: {error}");
                None
            }
        }
    }

    fn keep_secret(&self, secret: Option<&str>) -> Result<(), String> {
        let sealed = match secret {
            Some(secret) => Value::from(hex(&seal(secret.as_bytes(), &self.place())?)),
            None => Value::Null,
        };
        let kept = self.0.app().write_quiet(|db| settings::set_device(db, SECRET, &sealed));
        kept.map_err(|error| error.to_string())
    }

    fn device(&self) -> Device {
        let name = std::env::var("COMPUTERNAME").ok().filter(|name| !name.is_empty());
        Device { name: name.unwrap_or_else(|| "PC".into()), kind: "desktop" }
    }

    fn told(&self) {
        let _ = self.0.emit(TOLD, ());
    }

    fn came(&self, report: &Report) {
        notify(&self.0, &kinds(report));
    }

    /// Into the recycle bin; the library sees by itself that they are gone. One that is open somewhere
    /// goes another time.
    fn delete_files(&self, files: &[PathBuf]) {
        for file in files {
            if let Err(error) = crate::shellops::trash_item(file.to_string_lossy().into_owned()) {
                log::warn!("cloud sync: {} was deleted elsewhere and is still here: {error}", file.display());
            }
        }
    }

    /// A folder the library looks into, so what comes is seen by itself ([`crate::watch`]).
    fn music_folder(&self, chosen: Option<&Path>) -> Option<(PathBuf, Box<dyn Folder>)> {
        let folders = settings::music_folders(&self.0.app().read()).unwrap_or_default();
        let paths: Vec<PathBuf> = folders.into_iter().map(|folder| folder.path).collect();
        let found = paths.iter().find(|path| Some(path.as_path()) == chosen).or(paths.first())?.clone();
        Some((found.clone(), Box::new(OnDisk(PlainFolder::new(found)))))
    }
}

/// A folder that knows how much room there is.
struct OnDisk(PlainFolder);

impl Folder for OnDisk {
    fn begin(&self, path: &str, size: u64) -> std::io::Result<Box<dyn Coming>> {
        self.0.begin(path, size)
    }

    fn has(&self, path: &str, song: &str) -> bool {
        self.0.has(path, song)
    }

    fn room(&self) -> Option<u64> {
        // Nobody can say what a network folder has left: it is found out on the way.
        let (free, all) = crate::appdata::disk(self.0.root());
        (all > 0).then_some(free)
    }
}

/// What the pages are to read again after a sync.
fn kinds(report: &Report) -> Vec<&'static str> {
    let mut kinds = Vec::new();
    for kind in report.came.keys() {
        kinds.extend_from_slice(match kind.as_str() {
            "doc" => &["playlists", "tierlists", "artists/likes"][..],
            "heart" => &["songs/likes", "playlists/favorites"],
            "hidden" => &["blacklist", "blacklist/songBlacklist", "songs"],
            "play" | "day" => {
                &["songs/listeningData", "playlists/history", "playlists/rediscover", "userData/recentlyPlayedSongs"]
            }
            "lyrics" => &["songs/lyrics"],
            // Nothing on the pages tells of them.
            "file" | "have" => &[],
            _ => &["songs"],
        });
    }
    kinds.sort_unstable();
    kinds.dedup();
    kinds
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn unhex(text: &str) -> Option<Vec<u8>> {
    let byte = |pair: &[u8]| u8::from_str_radix(std::str::from_utf8(pair).ok()?, 16).ok();
    text.as_bytes().chunks(2).map(byte).collect()
}

/// Bytes that only this user of this computer can open again, with the same `place`.
#[cfg(windows)]
fn seal(secret: &[u8], place: &[u8]) -> Result<Vec<u8>, String> {
    use windows::Win32::Security::Cryptography::{CRYPTPROTECT_UI_FORBIDDEN, CryptProtectData};
    use windows::core::PCWSTR;
    through(secret, place, |from, with, to| unsafe {
        CryptProtectData(from, PCWSTR::null(), Some(with), None, None, CRYPTPROTECT_UI_FORBIDDEN, to)
    })
}

#[cfg(windows)]
fn open(sealed: &[u8], place: &[u8]) -> Result<Vec<u8>, String> {
    use windows::Win32::Security::Cryptography::{CRYPTPROTECT_UI_FORBIDDEN, CryptUnprotectData};
    through(sealed, place, |from, with, to| unsafe {
        CryptUnprotectData(from, None, Some(with), None, None, CRYPTPROTECT_UI_FORBIDDEN, to)
    })
}

#[cfg(windows)]
fn through(
    bytes: &[u8],
    place: &[u8],
    call: impl Fn(*const Blob, *const Blob, *mut Blob) -> windows::core::Result<()>,
) -> Result<Vec<u8>, String> {
    use windows::Win32::Foundation::{HLOCAL, LocalFree};
    let blob = |bytes: &[u8]| Blob { cbData: bytes.len() as u32, pbData: bytes.as_ptr().cast_mut() };
    let mut out = Blob::default();
    call(&blob(bytes), &blob(place), &mut out).map_err(|error| error.to_string())?;
    // SAFETY: Windows has put so many bytes there, and they are ours to free.
    unsafe {
        let copy = std::slice::from_raw_parts(out.pbData, out.cbData as usize).to_vec();
        LocalFree(Some(HLOCAL(out.pbData.cast())));
        Ok(copy)
    }
}

#[cfg(windows)]
use windows::Win32::Security::Cryptography::CRYPT_INTEGER_BLOB as Blob;

/// Nowhere to keep it safely: the sign-in lasts until Nemora is closed.
#[cfg(not(windows))]
fn seal(_: &[u8], _: &[u8]) -> Result<Vec<u8>, String> {
    Err("there is no safe place for it on this system".into())
}

#[cfg(not(windows))]
fn open(_: &[u8], _: &[u8]) -> Result<Vec<u8>, String> {
    Err("nothing is kept on this system".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::App;
    use crate::native::Native;

    #[cfg(windows)]
    #[test]
    fn a_sign_in_is_kept_for_this_user_and_this_folder() {
        let folder = std::env::temp_dir().join(format!("nemora-cloud-{}", nemora_core::ids::random()));
        let home = Desktop(Native::new(App::open(&folder.join("one")).unwrap(), |_, _| {}));
        assert_eq!(home.secret(), None);
        home.keep_secret(Some("a token")).unwrap();
        assert_eq!(home.secret().as_deref(), Some("a token"));
        let kept = settings::device(&home.0.app().read(), SECRET).unwrap().unwrap().to_string();
        assert!(!kept.contains("token") && !kept.contains(&hex(b"token")), "{kept}");

        // The profile copied to another folder.
        let other = Desktop(Native::new(App::open(&folder.join("two")).unwrap(), |_, _| {}));
        let kept = serde_json::from_str(&kept).unwrap();
        other.0.app().write_quiet(|db| settings::set_device(db, SECRET, &kept)).unwrap();
        assert_eq!(other.secret(), None);

        home.keep_secret(None).unwrap();
        assert_eq!(home.secret(), None);
        home.back_up().unwrap();
        home.back_up().unwrap();
        assert_eq!(std::fs::read_dir(folder.join("one/backups")).unwrap().count(), 2);
        drop((home, other));
        let _ = std::fs::remove_dir_all(&folder);
    }

    #[test]
    fn music_is_put_into_a_folder_of_the_library_or_nowhere() {
        let folder = std::env::temp_dir().join(format!("nemora-cloud-{}", nemora_core::ids::random()));
        let home = Desktop(Native::new(App::open(&folder.join("profile")).unwrap(), |_, _| {}));
        let into = |chosen: Option<&Path>| home.music_folder(chosen).map(|(path, _)| path);
        assert_eq!(into(Some(&folder)), None);
        let (one, two) = (folder.join("one"), folder.join("two"));
        for path in [&one, &two] {
            std::fs::create_dir_all(path).unwrap();
            settings::add_music_folder(&home.0.app().read(), path).unwrap();
        }
        assert_eq!((into(None), into(Some(&two)), into(Some(&folder))), (Some(one.clone()), Some(two), Some(one)));
        assert!(cfg!(not(windows)) || home.music_folder(None).unwrap().1.room().is_some());
        drop(home);
        let _ = std::fs::remove_dir_all(&folder);
    }

    #[test]
    fn only_a_change_of_the_library_is_told_to_the_lists() {
        let folder = std::env::temp_dir().join(format!("nemora-cloud-{}", nemora_core::ids::random()));
        let home = Desktop(Native::new(App::open(&folder).unwrap(), |_, _| {}));
        let before = home.revision();
        home.library(&mut |db| Ok(settings::set_device(db, "cloud", &Value::from(1))?)).unwrap();
        assert_eq!(home.revision(), before);
        home.library(&mut |db| Ok(nemora_core::playlists::create(db, "Road").map(|_| ())?)).unwrap();
        assert_eq!(home.revision(), before + 1);
        assert_eq!(nemora_core::playlists::list(&home.0.app().read()).unwrap().len(), 1);
        drop(home);
        let _ = std::fs::remove_dir_all(&folder);
    }
}
