//! Power state, display topology, and lossless second-instance delivery.
//!
//! `tauri-plugin-os` reports OS identity only - it has no battery or power
//! source API - and Tauri exposes no global monitor-topology event, so both
//! live here. The TypeScript side (`src/platform/shell`) is written against the
//! exact contracts below.

use std::sync::Mutex;

use serde::Serialize;

/// Matches the camel-case payload `TauriPowerStatePort` expects.
#[derive(Serialize, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct PowerState {
    pub is_on_battery_power: bool,
}

#[cfg(windows)]
pub fn read_power_state() -> Result<PowerState, String> {
    use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};

    let mut status = SYSTEM_POWER_STATUS::default();
    // SAFETY: `status` is a valid, properly aligned, exclusively borrowed
    // out-parameter for the duration of the call.
    unsafe { GetSystemPowerStatus(&mut status) }.map_err(|error| error.to_string())?;

    // ACLineStatus: 0 offline, 1 online, 255 unknown. Unknown is treated as
    // mains power, matching Electron's powerMonitor default rather than
    // pessimistically claiming battery.
    Ok(PowerState { is_on_battery_power: status.ACLineStatus == 0 })
}

#[cfg(not(windows))]
pub fn read_power_state() -> Result<PowerState, String> {
    Ok(PowerState { is_on_battery_power: false })
}

/// The languages Windows is shown in, the first choice first (`navigator.languages` of the view).
#[cfg(windows)]
pub fn languages() -> Vec<String> {
    use windows::Win32::Globalization::{GetUserPreferredUILanguages, MUI_LANGUAGE_NAME};
    use windows::core::PWSTR;

    let (mut count, mut length) = (0u32, 0u32);
    // SAFETY: without a buffer the call only writes the length it needs, in UTF-16 units.
    if unsafe { GetUserPreferredUILanguages(MUI_LANGUAGE_NAME, &mut count, None, &mut length) }.is_err() {
        return Vec::new();
    }
    let mut names = vec![0u16; length as usize];
    // SAFETY: the buffer is as long as `length` says.
    let read = unsafe {
        GetUserPreferredUILanguages(MUI_LANGUAGE_NAME, &mut count, Some(PWSTR(names.as_mut_ptr())), &mut length)
    };
    if read.is_err() {
        return Vec::new();
    }
    names.split(|unit| *unit == 0).filter(|name| !name.is_empty()).map(String::from_utf16_lossy).collect()
}

#[cfg(not(windows))]
pub fn languages() -> Vec<String> {
    Vec::new()
}

pub async fn get_power_state() -> Result<PowerState, String> {
    read_power_state()
}

/// Watches power source and monitor topology, emitting only on change.
///
/// This polls rather than hooking `WM_POWERBROADCAST` and `WM_DISPLAYCHANGE`.
/// Subclassing the webview's window procedure to receive those messages is
/// doable, but it is a second owner of that HWND alongside the taskbar module,
/// and a five second poll of two cheap system calls costs less than the risk of
/// two subclasses fighting. Both consumers already coalesce duplicates, so the
/// only observable difference is latency measured in seconds.
pub fn spawn_system_watcher(app: impl crate::Events, monitor_fingerprint: impl Fn() -> String + Send + 'static) {
    std::thread::spawn(move || {
        let mut last_power = read_power_state().ok();
        let mut last_displays = monitor_fingerprint();

        loop {
            std::thread::sleep(std::time::Duration::from_secs(5));

            if let Ok(current) = read_power_state()
                && last_power != Some(current)
            {
                last_power = Some(current);
                let _ = app.emit("nemora://power-source-changed", current);
            }

            // The mixer session appears only once audio actually plays, so it
            // is claimed here rather than at startup.
            #[cfg(windows)]
            crate::audio_session::apply();

            let displays = monitor_fingerprint();
            if !displays.is_empty() && displays != last_displays {
                last_displays = displays;
                // The renderer re-clamps its window rectangle on this. A window
                // straddling two monitors stops being painted entirely.
                let _ = app.emit("nemora://display-changed", ());
            }
        }
    });
}

/// Second-instance argv queued in Rust until the renderer says it is listening.
///
/// The single-instance plugin fires as soon as the process starts, which can be
/// before the webview has registered its JavaScript listener. Anything emitted
/// then is lost, and "open with Nora" silently does nothing on a cold start.
#[derive(Default)]
pub struct PendingSecondInstanceArgs(pub Mutex<Vec<Vec<String>>>);

pub fn queue_second_instance_args(app: &impl crate::Events, state: &PendingSecondInstanceArgs, argv: Vec<String>) {
    state.0.lock().expect("pending argv mutex poisoned").push(argv.clone());
    // Emit as well: a renderer that is already listening handles it immediately,
    // and the drain below is idempotent because it clears what it returns.
    let _ = app.emit("nemora://second-instance", argv);
}

pub fn drain_pending_second_instance_args(state: &PendingSecondInstanceArgs) -> Vec<Vec<String>> {
    std::mem::take(&mut *state.0.lock().expect("pending argv mutex poisoned"))
}

/// This process's own arguments, without the executable path.
///
/// The single-instance plugin only ever reports SECOND instances, so opening a
/// track while the app is already running worked while opening one from a cold
/// start did not: the file that launched the app was never looked at. Windows
/// passes it here, in our own argv, and nowhere else.
pub fn startup_args() -> Vec<String> {
    std::env::args().skip(1).filter(|arg| !arg.starts_with("--bench=")).collect()
}

/// True when the app is being measured and must not reach the network at
/// startup: a `--bench` run (tools/bench), or `NEMORA_BENCHMARK_MODE`.
///
/// The update check runs a few seconds after first paint, and a benchmark that
/// waits for the CPU to go quiet was therefore timing a request to GitHub: the
/// same build measured 3.6 s and 11.8 s on one machine depending on how fast
/// that request came back. A startup metric must measure the app, not the link
/// to it.
pub fn benchmark_mode() -> bool {
    crate::bench::dir().is_some()
        || std::env::var("NEMORA_BENCHMARK_MODE").map(|value| !value.is_empty() && value != "0").unwrap_or(false)
}
