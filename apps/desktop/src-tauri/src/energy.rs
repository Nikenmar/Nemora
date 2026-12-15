//! Tauri bindings for energy.

use nemora_shell::app::App;
use nemora_shell::commands::Res;
use nemora_shell::energy::{EnergyJob, EnergyStatus};
use tauri::{AppHandle, State};

#[tauri::command]
#[cfg_attr(test, specta::specta)]
pub async fn energy_analysis(
    handle: AppHandle,
    app: State<'_, App>,
    job: State<'_, EnergyJob>,
    start: Option<bool>,
) -> Res<EnergyStatus> {
    nemora_shell::energy::energy_analysis(crate::Desktop(handle), app.inner(), job.inner(), start).await
}
