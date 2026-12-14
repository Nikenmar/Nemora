//! Nemora 2.0 desktop shell. The data lives in `nemora-core`; this crate hands it to the view in the
//! shapes the 1.1.9 renderer reads (`commands`, `view`) and owns what a webview cannot reach: the
//! ranged media protocol, the tray, taskbar buttons, Discord, the OBS widget and window geometry.

mod agent;
mod agent_library;
mod agent_setup;
mod app;
mod appdata;
mod audio_session;
mod bench;
mod color;
mod commands;
mod correction;
mod discord;
mod dragout;
mod duels;
mod energy;
mod engine;
mod folders;
mod foryou;
mod guessr;
mod i18n;
#[cfg(test)]
mod ipc_types;
mod lyrics_library;
mod order;
mod persist;
mod protocol;
mod secrets;
// Win32 code carried over from 1.1.9 (edition 2021), where an unsafe fn body was one unsafe block.
#[allow(unsafe_op_in_unsafe_fn)]
mod shellops;
mod smtc;
mod sounds;
mod spotify_import;
mod system;
mod tags_cmd;
#[allow(unsafe_op_in_unsafe_fn)]
mod taskbar;
mod tastemap;
mod trace;
mod user_data;
mod versions;
mod view;
mod visuals;
mod watch;
mod widget_server;
#[allow(unsafe_op_in_unsafe_fn)]
mod window_backdrop;
mod window_reveal;
#[allow(unsafe_op_in_unsafe_fn)]
mod window_state;

use std::path::{Path, PathBuf};

use serde::Serialize;
use tauri::{Emitter, Manager};

/// Overrides where the profile lives; used by tests and by anyone running two builds side by side.
const PROFILE_DIR_ENV: &str = "NEMORA_PROFILE_DIR";

/// The profile folder under the roaming app data directory. A development build must never touch
/// the profile of an installed Nemora: 2.0 imports 1.x data from `%APPDATA%\Nemora`, and a debug
/// build writing there would corrupt the very data the release import reads.
fn profile_dir(roaming: &Path, override_dir: Option<PathBuf>, debug: bool) -> PathBuf {
    override_dir.unwrap_or_else(|| roaming.join(if debug { "Nemora-dev" } else { "Nemora" }))
}

/// Where first start reads 1.x stores: the profile itself, which is where 1.x kept them, unless a
/// development run points elsewhere.
fn legacy_profile(profile: &Path) -> PathBuf {
    std::env::var_os(app::LEGACY_PROFILE_ENV).map(PathBuf::from).unwrap_or_else(|| profile.to_owned())
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(specta::Type))]
struct CoreInfo {
    core_version: &'static str,
    identity_algorithm: &'static str,
    profile_dir: String,
}

#[tauri::command]
#[cfg_attr(test, specta::specta)]
fn core_info(app: tauri::State<'_, app::App>) -> CoreInfo {
    CoreInfo {
        core_version: nemora_core::VERSION,
        identity_algorithm: nemora_core::identity::ALGORITHM,
        profile_dir: app.profile.display().to_string(),
    }
}

/// Info and up: lofty traces every tag block it reads, which buries a scan's log. A benchmark run
/// logs into its own folder.
fn log_plugin() -> tauri::plugin::TauriPlugin<tauri::Wry> {
    use tauri_plugin_log::{Builder, Target, TargetKind, log::LevelFilter};
    let builder = Builder::new().level(LevelFilter::Info);
    match bench::logs() {
        Some(path) => builder.clear_targets().target(Target::new(TargetKind::Folder { path, file_name: None })),
        None => builder,
    }
    .build()
}

pub fn run() {
    bench::prepare();
    let mut builder = tauri::Builder::default();
    // Under the harness this instance runs beside the user's own Nemora instead of handing its argv to
    // it and quitting. It is also offline: the HTTP plugin is what the view's `fetch` goes through, and
    // its cookie jar lives in the installed app's cache folder, outside the run's.
    if bench::dir().is_none() {
        builder = builder
            .plugin(tauri_plugin_single_instance::init(|app, argv, _cwd| {
                // A second launch ("Open with Nemora") forwards its argv to the running instance. It is
                // queued as well as emitted: on a cold start the webview may not be listening yet.
                system::queue_second_instance_args(app, argv);
            }))
            .plugin(tauri_plugin_http::init());
    }
    builder
        .plugin(tauri_plugin_fs::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_shell::init())
        .plugin(tauri_plugin_process::init())
        .plugin(log_plugin())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(tauri_plugin_autostart::Builder::new().app_name("Nemora").args(["--autostart"]).build())
        .invoke_handler(tauri::generate_handler![
            core_info,
            window_backdrop::window_backdrop_set,
            window_reveal::window_conceal,
            bench::bench_background,
            commands::app_hydrate,
            commands::user_data_get,
            commands::user_data_set,
            commands::legacy_import_state,
            commands::library_songs,
            commands::library_song_keys,
            commands::library_counts,
            commands::library_song_info,
            commands::library_song_for_playback,
            commands::library_artists,
            commands::artists_toggle_like,
            commands::artist_set_online_artworks,
            commands::library_albums,
            commands::library_genres,
            commands::library_playlists,
            commands::library_search,
            commands::library_search_preview,
            commands::library_search_song_keys,
            commands::playlist_create,
            commands::playlist_add_songs,
            commands::playlist_rename,
            commands::playlist_remove,
            commands::playlist_remove_song,
            commands::playlist_set_artwork,
            commands::playlist_import,
            commands::playlist_export,
            commands::history_clear,
            commands::rediscover_refresh,
            commands::stats_dashboard,
            commands::stats_export,
            commands::stats_import,
            commands::stats_recap,
            commands::lyrics_get,
            commands::lyrics_save,
            commands::lyrics_store_found,
            tags_cmd::tags_get,
            tags_cmd::tags_update,
            tags_cmd::song_reparse,
            tags_cmd::artwork_save,
            appdata::storage_usage,
            appdata::appdata_export,
            appdata::appdata_import,
            appdata::appdata_reset,
            appdata::song_from_path,
            guessr::guessr_pools,
            guessr::guessr_round,
            guessr::guessr_record,
            guessr::song_moments,
            guessr::guessr_search,
            tags_cmd::artist_duplicates,
            tags_cmd::artist_resolve_duplicates,
            tags_cmd::artist_resolve_separate,
            tags_cmd::artist_resolve_featuring,
            commands::library_blacklist,
            commands::blacklist_songs,
            commands::blacklist_folders,
            commands::library_folders,
            commands::folders_add,
            commands::folders_remove,
            commands::songs_delete_files,
            commands::library_folder_structures,
            commands::library_rescan,
            commands::library_listening,
            commands::favorites_toggle,
            commands::play_record,
            engine::engine_load,
            visuals::track_visuals,
            energy::energy_analysis,
            lyrics_library::lyrics_library,
            lyrics_library::lyrics_search,
            engine::engine_queue_next,
            engine::engine_play,
            engine::engine_pause,
            engine::engine_seek,
            engine::engine_stop,
            engine::engine_volume,
            engine::engine_equalizer,
            engine::engine_speed,
            engine::engine_varispeed,
            engine::engine_reverb,
            correction::autoeq_index,
            foryou::smart_lists,
            foryou::mix_of_day,
            foryou::stats_insights,
            correction::autoeq_profile,
            correction::correction_preview,
            correction::engine_correction,
            engine::engine_clipped,
            versions::version_create,
            versions::version_rename,
            versions::version_update,
            versions::version_remove,
            versions::version_render,
            smtc::smtc_update,
            duels::duel_pair,
            duels::tier_suggestions,
            duels::skip_context,
            duels::tier_suggestion_apply,
            duels::tier_suggestion_dismiss,
            duels::duel_pair_by_ids,
            duels::duel_select_anchor,
            duels::duel_submit,
            duels::duel_skip,
            duels::tournament_start,
            duels::tournament_resume,
            duels::tournament_overview,
            duels::tournament_submit,
            duels::tierlists_list,
            duels::tierlist_add,
            duels::tierlist_save,
            duels::tierlists_remove,
            duels::tierlist_artworks,
            duels::shuffle_data,
            duels::shuffle_explain,
            tastemap::taste_map,
            tastemap::taste_map_rename,
            tastemap::taste_map_session,
            tastemap::taste_map_journey,
            shellops::trash_item,
            shellops::reveal_song_in_file_explorer,
            shellops::reveal_folder_in_file_explorer,
            shellops::open_log_file,
            shellops::directory_size,
            shellops::paths_share_volume,
            shellops::toggle_auto_launch,
            shellops::open_devtools,
            shellops::stop_screen_sleeping,
            shellops::allow_screen_sleeping,
            dragout::start_file_drag,
            taskbar::set_taskbar_buttons,
            taskbar::clear_taskbar_buttons,
            discord::discord_connect,
            discord::discord_set_activity,
            discord::discord_disconnect,
            window_state::clamp_rect_to_single_monitor,
            secrets::secrets_scrypt_key,
            system::get_power_state,
            system::drain_pending_second_instance_args,
            system::startup_args,
            system::benchmark_mode,
            bench::bench_config,
            bench::bench_mark,
            bench::bench_signal,
            bench::bench_quit,
            widget_server::widget_set_state,
            widget_server::widget_set_enabled,
            persist::persist_write,
            persist::persist_queue_full,
            persist::persist_queue_position,
            persist::persist_read,
            order::mega_order,
            color::color_cover_tone,
            color::color_accent_tokens,
            color::color_cover_accent_tokens,
            color::color_cover_glow,
            i18n::i18n_t,
            sounds::song_sounds,
            sounds::song_sound_set,
            tags_cmd::song_file_details,
            agent::agent_reply,
            agent::agent_settings,
            agent::agent_set_access,
            agent::agent_set_reever_access,
            agent::agent_log_clear,
            agent_setup::agent_targets,
            agent_setup::agent_setup,
            spotify_import::spotify_playlist_preview,
            spotify_import::spotify_cover,
        ])
        .register_asynchronous_uri_scheme_protocol("nemora", |_ctx, request, responder| {
            // Off the main thread: a cold 50 MB read must never block the UI.
            std::thread::spawn(move || responder.respond(protocol::serve(&request)));
        })
        .manage(system::PendingSecondInstanceArgs::default())
        .manage(shellops::ScreenSleepState::default())
        .manage(watch::FolderWatch::default())
        .manage(engine::Engine::default())
        .manage(agent::Agents::default())
        .manage(agent_library::UndoStack::default())
        .manage(visuals::Visuals::default())
        .manage(energy::EnergyJob::default())
        .manage(lyrics_library::LyricsJob::default())
        .manage(lyrics_library::LyricsIndex::default())
        .manage(tastemap::TasteMapCache::default())
        .setup(|tauri_app| {
            let roaming = tauri_app.path().data_dir()?;
            let profile = bench::profile().unwrap_or_else(|| {
                profile_dir(&roaming, std::env::var_os(PROFILE_DIR_ENV).map(PathBuf::from), cfg!(debug_assertions))
            });
            appdata::apply_staged(&profile)?;
            tauri_app.manage(app::App::open(&profile)?);

            // First start of a profile that 1.x used: scan its folders and import, without holding
            // up the window. The view asks whether it is running and hears when it is done.
            // The folders are watched from then on: the first scan is the import's own.
            // A benchmark run starts from its own empty profile and never imports anything.
            let legacy = if bench::dir().is_some() { profile.clone() } else { legacy_profile(&profile) };
            bench::write_env(&profile, &legacy);
            let needs_import = tauri_app.state::<app::App>().needs_first_start(&legacy);
            let handle = tauri_app.handle().clone();
            std::thread::spawn(move || {
                if needs_import {
                    let state = handle.state::<app::App>();
                    match state.first_start(&legacy) {
                        Ok(report) => {
                            commands::report_partial_scan(&handle, &state, &report, true);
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
                match handle.state::<app::App>().fill_palettes() {
                    Ok(0) => {}
                    Ok(_) => commands::notify(&handle, &["songs", "genres"]),
                    Err(error) => eprintln!("[nemora] cover palettes failed: {error}"),
                }
                if let Err(error) = watch::start(&handle) {
                    eprintln!("[nemora] the music folders cannot be watched: {error}");
                }
            });

            system::spawn_system_watcher(tauri_app.handle().clone());
            // The door for AI agents (PLAN/22): nemora-mcp talks to the running app through it.
            agent::start(tauri_app.handle());
            // Paint both layers before the first frame, from native code: the renderer's own call
            // arrives after the profile is readable, far too late for an immediate resize.
            if let Some(window) = tauri_app.get_webview_window("main") {
                let is_dark = user_data::get(&tauri_app.state::<app::App>().read())
                    .ok()
                    .and_then(|data| data["theme"]["isDarkMode"].as_bool())
                    .unwrap_or(true);
                let _ = window.set_background_color(Some(window_backdrop::colour(is_dark)));
                bench::keep_in_background(&window);
                if let Err(error) = window_backdrop::install(&window, is_dark) {
                    eprintln!("[nemora] window backdrop unavailable: {error}");
                }
                // Not for the screenshot stand, which runs in the background (bench.rs).
                #[cfg(debug_assertions)]
                if std::env::var_os("NEMORA_SHOTS_BACKGROUND").is_none() {
                    window.open_devtools();
                }
            }
            Ok(())
        })
        .run(bench::context(tauri::generate_context!()))
        .expect("error while running Nemora");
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
