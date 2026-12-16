//! The saved settings by the view's own names, as the settings page shows and changes them. What the
//! rest of the window goes by is [`crate::data::Preferences`].

use std::sync::Arc;

use nemora_app::equalizer;
use nemora_app::json::{Json, Object};
use nemora_app::view_state::ViewState;

use crate::look::Choice;

/// How often duels are offered until the user says otherwise.
const DUELS_AT_FIRST: &str = "normal";

#[derive(Debug, Clone, PartialEq)]
pub struct Settings {
    /// `localStorage.preferences`.
    preferences: Json,
    /// The gain of every band of the equalizer, in decibels.
    pub equalizer: [f64; 10],
    /// How often duels are offered (`duels.frequency`).
    pub duels: String,
    /// How many duels the user has earned and not played (`duels.pendingDuels`).
    pub waiting_duels: usize,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            preferences: Json::Object(Object::new()),
            equalizer: [0.0; 10],
            duels: DUELS_AT_FIRST.to_owned(),
            waiting_duels: 0,
        }
    }
}

impl Settings {
    /// The settings among the slices of the saved state.
    fn of<'a>(slice: impl Fn(&str) -> Option<&'a Json>) -> Self {
        let duels = slice("duels").and_then(|duels| duels.get("frequency")).and_then(Json::as_str);
        let waiting = slice("duels").and_then(|duels| duels.get("pendingDuels")).and_then(Json::as_f64);
        Self {
            preferences: slice("preferences").cloned().unwrap_or(Json::Object(Object::new())),
            equalizer: slice("equalizerPreset").map(equalizer::gains_of).unwrap_or_default(),
            duels: duels.unwrap_or(DUELS_AT_FIRST).to_owned(),
            waiting_duels: waiting.unwrap_or(0.0) as usize,
        }
    }

    pub fn of_view(view: &ViewState) -> Self {
        Self::of(|name| view.slice(name).ok())
    }

    /// `kept` stays the same one until the model's saved state (`localStorage`) has others.
    pub fn follow(kept: &mut Arc<Self>, saved: &Json) {
        let now = Self::of(|name| saved.get(name));
        if **kept != now {
            *kept = Arc::new(now);
        }
    }

    pub fn is_on(&self, key: &str) -> bool {
        self.preferences.get(key).is_some_and(Json::is_truthy)
    }

    pub fn number(&self, key: &str) -> Option<f64> {
        self.preferences.get(key).and_then(Json::as_f64)
    }

    pub fn text(&self, key: &str) -> Option<&str> {
        self.preferences.get(key).and_then(Json::as_str).filter(|text| !text.is_empty())
    }

    /// The colours the user chose.
    pub fn look(&self) -> Choice {
        Choice::of(&self.preferences)
    }
}

#[cfg(test)]
mod tests {
    use nemora_app::json;

    use super::*;

    #[test]
    fn the_settings_are_made_anew_only_when_one_has_changed() {
        let saved = |text| json::parse(text).unwrap();
        let mut kept = Arc::<Settings>::default();
        Settings::follow(&mut kept, &saved(r#"{"preferences":{}}"#));
        let first = Arc::clone(&kept);
        Settings::follow(&mut kept, &saved(r#"{"preferences":{},"queue":{"queue":["a"]}}"#));
        assert!(Arc::ptr_eq(&first, &kept));

        let changed = r#"{"preferences":{"isReducedMotion":true,"tierShuffleIntensity":0.4},
            "equalizerPreset":{"thirtyTwoHertzFilter":3},"duels":{"frequency":"rare"}}"#;
        Settings::follow(&mut kept, &saved(changed));
        assert!(kept.is_on("isReducedMotion") && !kept.is_on("isTasteMapHidden"));
        assert_eq!((kept.number("tierShuffleIntensity"), kept.equalizer[0]), (Some(0.4), 3.0));
        assert_eq!((kept.duels.as_str(), kept.text("defaultPageOnStartUp")), ("rare", None));
    }
}
