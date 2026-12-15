//! Profile selection for installed, development and isolated runs.
use crate::app;
use std::path::{Path, PathBuf};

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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn debug_builds_never_use_the_installed_profile() {
        let roaming = Path::new(r"C:\Users\someone\AppData\Roaming");
        assert_eq!(profile_dir(roaming, None, true), roaming.join("Nemora-dev"));
        assert_eq!(profile_dir(roaming, None, false), roaming.join("Nemora"));
        let custom = PathBuf::from(r"D:\nemora-test");
        assert_eq!(profile_dir(roaming, Some(custom.clone()), false), custom);
    }
}
