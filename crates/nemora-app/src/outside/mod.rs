//! Decisions the desktop owner carries out for other applications.
pub mod agents;
pub mod discord;
pub mod media_controls;
pub mod taskbar;
pub mod visuals;
pub mod widget;

use crate::json::Json;

fn text<'a>(object: &'a Json, key: &str) -> Option<&'a str> {
    object.get(key).and_then(Json::as_str)
}

fn artists(song: &Json) -> &[Json] {
    song.get("artists").and_then(Json::as_array).unwrap_or_default()
}

fn artist_line(song: &Json, omit_empty: bool) -> String {
    artists(song)
        .iter()
        .map(|a| text(a, "name").unwrap_or_default())
        .filter(|name| !omit_empty || !name.is_empty())
        .collect::<Vec<_>>()
        .join(", ")
}
