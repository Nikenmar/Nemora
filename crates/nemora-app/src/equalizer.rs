//! The equalizer's bands and presets (`other/equalizerData.ts` of 3.0.5).

use crate::json::{Json, Object};

/// The ten bands: the name each is saved under and its frequency, in the engine's order.
pub const BANDS: [(&str, u32); 10] = [
    ("thirtyTwoHertzFilter", 32),
    ("sixtyFourHertzFilter", 64),
    ("hundredTwentyFiveHertzFilter", 125),
    ("twoHundredFiftyHertzFilter", 250),
    ("fiveHundredHertzFilter", 500),
    ("thousandHertzFilter", 1000),
    ("twoThousandHertzFilter", 2000),
    ("fourThousandHertzFilter", 4000),
    ("eightThousandHertzFilter", 8000),
    ("sixteenThousandHertzFilter", 16_000),
];

/// The presets: a name (its text is `equalizerPresets.<name>`) and the gain of each band in dB.
pub const PRESETS: [(&str, [f64; 10]); 30] = [
    ("flat", [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0]),
    ("acoustic", [4.8, 4.5, 3.5, 0.4, 1.8, 1.6, 3.3, 3.8, 3.3, 1.3]),
    ("bassBooster", [5.0, 4.0, 3.0, 2.1, 1.1, -0.4, -0.4, -0.4, -0.4, -0.4]),
    ("bassReducer", [-6.2, -4.5, -3.8, -3.0, -1.6, -0.4, -0.4, -0.4, -0.4, -0.4]),
    ("classical", [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, -1.5, -3.7, -5.3]),
    ("club", [0.1, 0.1, 2.3, 3.5, 3.5, 3.5, 2.6, 0.1, 0.1, 0.2]),
    ("dance", [6.8, 5.3, 4.0, 2.0, 0.0, 0.0, 0.0, -3.1, -3.1, 0.0]),
    ("deep", [4.5, 3.0, 1.3, 0.4, 2.3, 1.8, 1.1, -2.8, -4.0, -5.0]),
    ("electronic", [4.0, 3.5, 0.9, -0.6, -2.6, 1.8, 0.4, 0.9, 3.5, 4.3]),
    ("hipHop", [4.5, 3.8, 0.9, 2.3, -1.3, -1.3, 1.1, -1.3, 1.8, 2.3]),
    ("jazz", [3.8, 2.3, 0.9, 1.8, -1.8, -1.8, -0.6, 1.1, 2.6, 3.5]),
    ("latin", [4.0, 2.3, -0.6, -0.6, -1.8, -1.8, -1.8, -0.4, 2.6, 4.0]),
    ("live", [-4.6, -2.9, -0.4, 1.8, 3.1, 3.7, 3.7, 2.6, 1.3, 0.4]),
    ("loudness", [5.2, 3.5, -0.6, -0.6, -2.6, -0.4, -1.6, -5.5, 4.5, 0.4]),
    ("lounge", [-3.5, -1.8, -1.1, 0.9, 3.5, 1.8, -0.4, -1.8, 1.8, 0.4]),
    ("metal", [-0.3, 2.9, 2.7, -0.7, -2.7, -3.1, 0.0, 3.1, 5.7, 2.9]),
    ("piano", [2.6, 1.6, -0.6, 2.1, 2.6, 0.6, 3.3, 4.0, 2.3, 3.0]),
    ("pop", [-2.4, -0.9, 1.8, 3.5, 4.6, 3.3, 1.5, 0.0, -0.9, -1.1]),
    ("reggae", [0.0, 0.0, 0.0, -1.3, -3.7, -0.7, 2.0, 3.3, 1.8, 0.0]),
    ("rnb", [2.1, 6.2, 5.5, 1.1, -2.8, -1.8, 2.1, 2.6, 2.3, 3.5]),
    ("rock", [5.9, 4.8, 1.5, -1.8, -4.6, -1.1, 2.6, 5.5, 6.6, 7.0]),
    ("ska", [-1.8, -3.0, -2.8, -0.4, 2.6, 3.5, 5.5, 6.0, 6.5, 6.0]),
    ("smallSpeakers", [4.8, 3.5, 3.0, 1.8, 0.4, -0.6, -1.6, -3.0, -4.0, -4.5]),
    ("soft", [3.0, 0.9, -0.9, -1.8, -1.1, 2.8, 5.2, 6.0, 6.5, 7.2]),
    ("softRock", [2.6, 2.6, 1.3, -0.4, -2.8, -3.5, -2.6, -0.4, 1.8, 2.6]),
    ("spokenWord", [-4.3, -1.1, -0.4, 0.1, 3.0, 4.3, 4.8, 3.8, 1.8, -0.6]),
    ("techno", [4.8, 3.5, 0.1, -3.5, -3.0, 0.1, 4.8, 6.0, 6.0, 5.7]),
    ("trebleBooster", [-0.4, -0.4, -0.4, -0.4, -0.4, 0.6, 2.1, 3.3, 3.8, 5.2]),
    ("trebleReducer", [-0.4, -0.4, -0.4, -0.4, -0.4, -1.6, -3.0, -4.0, -4.8, -5.5]),
    ("vocalBooster", [-2.1, -3.3, -3.3, 0.9, 3.3, 3.3, 2.6, 1.0, -0.3, -2.1]),
];

/// The gains of a saved preset (`localStorage.equalizerPreset`); a band it does not have is flat.
pub fn gains_of(saved: &Json) -> [f64; 10] {
    BANDS.map(|(name, _)| saved.get(name).and_then(Json::as_f64).unwrap_or(0.0))
}

/// The gains as the view saves them.
pub fn to_json(gains: &[f64; 10]) -> Json {
    let mut saved = Object::new();
    for ((name, _), gain) in BANDS.iter().zip(gains) {
        saved.insert(*name, Json::Number(*gain));
    }
    Json::Object(saved)
}

/// The preset these gains are, if any.
pub fn preset_of(gains: &[f64; 10]) -> Option<&'static str> {
    PRESETS.iter().find(|(_, preset)| preset == gains).map(|(name, _)| *name)
}
