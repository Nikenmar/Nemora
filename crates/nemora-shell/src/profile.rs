//! Profile selection for installed, development and isolated runs.
use std::path::{Path, PathBuf};

use nemora_core::db::Db;
use nemora_core::error::Error;

use crate::{app, appdata};

/// Overrides where the profile lives; used by tests and by anyone running two builds side by side.
pub const PROFILE_DIR_ENV: &str = "NEMORA_PROFILE_DIR";

/// The profile folder under the roaming app data directory. A development build must never touch
/// the profile of an installed Nemora: 2.0 imports 1.x data from `%APPDATA%\Nemora`, and a debug
/// build writing there would corrupt the very data the release import reads.
pub fn profile_dir(roaming: &Path, override_dir: Option<PathBuf>, debug: bool) -> PathBuf {
    override_dir.unwrap_or_else(|| roaming.join(if debug { "Nemora-dev" } else { "Nemora" }))
}

/// Where first start reads 1.x stores: the profile itself, which is where 1.x kept them, unless a
/// development run points elsewhere.
pub fn legacy_profile(profile: &Path) -> PathBuf {
    std::env::var_os(app::LEGACY_PROFILE_ENV).map(PathBuf::from).unwrap_or_else(|| profile.to_owned())
}

/// Before anything reads the profile: carries out what the last run left for this start, makes the
/// database of a new profile, and brings one of an older Nemora to today's schema, a copy of it kept.
pub fn make_ready(profile: &Path) -> Result<(), String> {
    appdata::apply_staged(profile).map_err(|e| format!("what was left for this start: {e}"))?;
    let database = profile.join("nemora.db");
    let made = if !database.exists() {
        app::App::open(profile).map(drop).map_err(|e| e.to_string())
    } else if matches!(Db::open_read_only(&database), Err(Error::SchemaTooOld { .. })) {
        Db::open(&database).map(drop).map_err(|e| e.to_string())
    } else {
        Ok(())
    };
    made.map_err(|e| format!("the profile {}: {e}", profile.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A library of 3.1.1, which is the first a new Nemora meets after an update.
    #[test]
    fn a_library_of_an_older_nemora_is_brought_up_before_it_is_read() {
        let profile = std::env::temp_dir().join(format!("nemora-older-{}", nemora_core::ids::random()));
        let database = profile.join("nemora.db");
        std::fs::create_dir_all(&profile).unwrap();
        let older = [
            include_str!("../../nemora-core/src/db/schema_v1.sql"),
            include_str!("../../nemora-core/src/db/migration_v2.sql"),
            include_str!("../../nemora-core/src/db/migration_v3.sql"),
            include_str!("../../nemora-core/src/db/migration_v4.sql"),
            "INSERT INTO meta (key, value) VALUES ('device_id', 'a-device');
             PRAGMA user_version = 4;",
        ];
        rusqlite::Connection::open(&database).unwrap().execute_batch(&older.concat()).unwrap();

        make_ready(&profile).unwrap();
        let db = Db::open_read_only(&database).unwrap();
        assert_eq!(db.device_id().unwrap(), "a-device");
        drop(db);
        let copies = || std::fs::read_dir(profile.join("backups")).unwrap().count();
        assert_eq!(copies(), 1);
        make_ready(&profile).unwrap();
        assert_eq!(copies(), 1);
        let _ = std::fs::remove_dir_all(&profile);
    }

    #[test]
    fn debug_builds_never_use_the_installed_profile() {
        let roaming = Path::new(r"C:\Users\someone\AppData\Roaming");
        assert_eq!(profile_dir(roaming, None, true), roaming.join("Nemora-dev"));
        assert_eq!(profile_dir(roaming, None, false), roaming.join("Nemora"));
        let custom = PathBuf::from(r"D:\nemora-test");
        assert_eq!(profile_dir(roaming, Some(custom.clone()), false), custom);
    }
}
