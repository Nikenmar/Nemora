//! Headphone correction (PLAN/18 D5): the AutoEQ index and profiles, fetched only on the user's
//! request, a profile's curve for Settings, and the engine stage on or off.

use std::path::Path;

use nemora_audio::parametric::{self, Profile};
use nemora_core::autoeq::{self, Headphone};

use crate::app::App;
use crate::commands::{Res, fail};
use crate::engine::{Engine, with_player};

const INDEX_FILE: &str = "autoeq-index.md";

/// The headphones AutoEQ has profiles for, by the index kept in the profile folder, if it is there.
pub fn kept_index(profile: &Path) -> Option<Vec<Headphone>> {
    std::fs::read_to_string(profile.join(INDEX_FILE)).ok().map(|text| autoeq::parse_index(&text))
}

/// Fetches INDEX.md, keeps it in the profile folder and reads it. Blocks until it is here.
pub fn fetch_index(profile: &Path) -> Result<Vec<Headphone>, String> {
    let text = autoeq::fetch_index()?;
    std::fs::write(profile.join(INDEX_FILE), &text).map_err(|e| e.to_string())?;
    Ok(autoeq::parse_index(&text))
}

/// The headphones AutoEQ has profiles for: those of the kept index, unless `refresh` or there is
/// none yet.
pub async fn autoeq_index(app: &App, refresh: bool) -> Res<Vec<Headphone>> {
    let profile = app.profile.clone();
    tokio::task::spawn_blocking(move || match kept_index(&profile) {
        Some(index) if !refresh => Ok(index),
        _ => fetch_index(&profile),
    })
    .await
    .map_err(fail)?
    .map_err(fail)
}

/// One headphone's `ParametricEQ.txt`, fetched.
pub async fn autoeq_profile(headphone: Headphone) -> Res<String> {
    tokio::task::spawn_blocking(move || autoeq::fetch_profile(&headphone)).await.map_err(fail)?.map_err(fail)
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct Preview {
    pub profile: Profile,
    /// (Hz, dB) at 96 points from 20 Hz to 20 kHz, preamp included, as run at 48 kHz.
    pub curve: Vec<[f64; 2]>,
}

/// Reads a profile's text (AutoEQ or Equalizer APO) and draws its curve; an error says why not.
pub fn correction_preview(text: String) -> Res<Preview> {
    let profile = parametric::parse(&text).map_err(fail)?;
    let curve = (0..96)
        .map(|i| {
            let f = 20.0 * 1000f64.powf(i as f64 / 95.0);
            [f, parametric::response_db(&profile, f, 48_000)]
        })
        .collect();
    Ok(Preview { profile, curve })
}

/// Turns the correction on with a profile's text, or off with `None`.
pub fn engine_correction(handle: impl crate::Events, engine: &Engine, text: Option<String>) -> Res<()> {
    let profile = text.map(|t| parametric::parse(&t)).transpose().map_err(fail)?;
    with_player(&handle, engine, |p| p.set_correction(profile))
}
