//! Build-time environment variables (`apps/desktop/src/platform/core/net/buildEnv.ts`).
//!
//! The desktop build injects the optional `MAIN_VITE_*` variables from the build environment
//! (`.env` locally, repository secrets in `.github/workflows/release.yml`). Absent variables
//! disable the corresponding feature rather than failing the build.

use std::collections::BTreeMap;

/// Last.fm read-only API key (album/artist info, similar tracks, tag search).
pub const MAIN_VITE_LAST_FM_API_KEY: &str = "MAIN_VITE_LAST_FM_API_KEY";
/// Secret used by `safe_storage` for AES-256-CBC credential encryption/decryption.
pub const MAIN_VITE_ENCRYPTION_SECRET: &str = "MAIN_VITE_ENCRYPTION_SECRET";
/// Discord Rich Presence application ID.
pub const MAIN_VITE_DISCORD_CLIENT_ID: &str = "MAIN_VITE_DISCORD_CLIENT_ID";
/// Optional crash-reporting DSN.
pub const MAIN_VITE_SENTRY_DSN: &str = "MAIN_VITE_SENTRY_DSN";

/// Source of build-time configuration variables (`MAIN_VITE_*`).
pub trait BuildEnv {
    /// Returns the value of `name`, or `None` when absent.
    ///
    /// Preserves `Some("")` vs `None` because two Last.fm callers (`getArtistInfoFromLastFM` and
    /// `fetchSongMetadataResultsFromLastFM`) check `typeof key !== 'string'` rather than `!key`.
    fn get(&self, name: &str) -> Option<&str>;
}

/// Reads the known `MAIN_VITE_*` variables baked in at compile time via `option_env!`.
#[derive(Debug, Default, Clone, Copy)]
pub struct CompileTimeBuildEnv;

impl BuildEnv for CompileTimeBuildEnv {
    fn get(&self, name: &str) -> Option<&str> {
        compile_time_var(name)
    }
}

/// Reads one known build-time `MAIN_VITE_*` variable baked in at compile time, or `None`.
pub fn compile_time_var(name: &str) -> Option<&'static str> {
    match name {
        MAIN_VITE_LAST_FM_API_KEY => option_env!("MAIN_VITE_LAST_FM_API_KEY"),
        MAIN_VITE_ENCRYPTION_SECRET => option_env!("MAIN_VITE_ENCRYPTION_SECRET"),
        MAIN_VITE_DISCORD_CLIENT_ID => option_env!("MAIN_VITE_DISCORD_CLIENT_ID"),
        MAIN_VITE_SENTRY_DSN => option_env!("MAIN_VITE_SENTRY_DSN"),
        _ => None,
    }
}

/// In-memory map of build-time variables, for tests and explicit injection.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct MapBuildEnv {
    vars: BTreeMap<String, String>,
}

impl MapBuildEnv {
    pub fn new() -> Self {
        Self::default()
    }

    /// Inserts or replaces a variable and returns `self` for chaining.
    pub fn with(mut self, name: impl Into<String>, value: impl Into<String>) -> Self {
        self.vars.insert(name.into(), value.into());
        self
    }

    /// Inserts or replaces a variable in place.
    pub fn insert(&mut self, name: impl Into<String>, value: impl Into<String>) {
        self.vars.insert(name.into(), value.into());
    }
}

impl BuildEnv for MapBuildEnv {
    fn get(&self, name: &str) -> Option<&str> {
        self.vars.get(name).map(String::as_str)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn map_build_env_distinguishes_empty_from_missing() {
        let env = MapBuildEnv::new().with(MAIN_VITE_LAST_FM_API_KEY, "");
        assert_eq!(env.get(MAIN_VITE_LAST_FM_API_KEY), Some(""));
        assert_eq!(env.get(MAIN_VITE_ENCRYPTION_SECRET), None);
    }

    #[test]
    fn compile_time_unknown_var_is_none() {
        assert_eq!(CompileTimeBuildEnv.get("UNKNOWN_VAR_NAME"), None);
    }
}
