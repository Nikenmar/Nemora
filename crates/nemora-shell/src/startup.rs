//! Profile opening and background work shared by both desktop windows.
use crate::profile::{PROFILE_DIR_ENV, legacy_profile, profile_dir};
use crate::{Host, app, appdata, bench, commands, watch};
use std::path::PathBuf;

/// Applies a pending restore before opening the selected database.
pub fn open(roaming: &std::path::Path) -> Result<app::App, Box<dyn std::error::Error>> {
    let profile = bench::profile().unwrap_or_else(|| {
        profile_dir(roaming, std::env::var_os(PROFILE_DIR_ENV).map(PathBuf::from), cfg!(debug_assertions))
    });
    appdata::apply_staged(&profile)?;
    Ok(app::App::open(&profile)?)
}

/// Imports the old profile when needed, fills palettes and attaches the folder watcher.
pub fn start_library(handle: impl Host) {
    let profile = handle.app().profile.clone();
    // First start of a profile that 1.x used: scan its folders and import, without holding
    // up the window. The view asks whether it is running and hears when it is done.
    // The folders are watched from then on: the first scan is the import's own.
    // A benchmark run starts from its own empty profile and never imports anything.
    let legacy = if bench::dir().is_some() { profile.clone() } else { legacy_profile(&profile) };
    bench::write_env(&profile, &legacy);
    let needs_import = handle.app().needs_first_start(&legacy);

    std::thread::spawn(move || {
        if needs_import {
            let state = handle.app();
            match state.first_start(&legacy) {
                Ok(report) => {
                    commands::report_partial_scan(&handle, state, &report, true);
                }
                Err(error) => {
                    eprintln!("[nemora] importing the 1.x profile failed: {error}");
                }
            }
            let _ = handle.emit("nemora://legacy-imported", ());
            commands::notify(
                &handle,
                &["songs", "artists", "albums", "genres", "playlists", "userData", "userData/musicFolder"],
            );
        }
        // Covers a scan left without a palette: a profile from before palettes, or a scan
        // that was cut short.
        match handle.app().fill_palettes() {
            Ok(0) => {}
            Ok(_) => commands::notify(&handle, &["songs", "genres"]),
            Err(error) => eprintln!("[nemora] cover palettes failed: {error}"),
        }
        if let Err(error) = watch::start(&handle) {
            eprintln!("[nemora] the music folders cannot be watched: {error}");
        }
    });
}
/// The initial theme for the native window and the page behind it.
pub fn dark_theme(app: &app::App) -> bool {
    crate::user_data::get(&app.read()).ok().and_then(|data| data["theme"]["isDarkMode"].as_bool()).unwrap_or(true)
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct CoreInfo {
    core_version: &'static str,
    identity_algorithm: &'static str,
    profile_dir: String,
}

/// Reports the core and identity versions and the selected profile directory.
pub fn core_info(app: &app::App) -> CoreInfo {
    CoreInfo {
        core_version: nemora_core::VERSION,
        identity_algorithm: nemora_core::identity::ALGORITHM,
        profile_dir: app.profile.display().to_string(),
    }
}
