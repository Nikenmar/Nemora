//! The view's strings, from its own translation files through `nemora_i18n` (L8).
//!
//! The catalogue is English: the window does not follow the profile's language yet, which comes
//! with the shell (U2), and its other words are still written in place.

use std::sync::OnceLock;

use nemora_i18n::{Catalog, Options};

fn catalog() -> &'static Catalog {
    static CATALOG: OnceLock<Catalog> = OnceLock::new();
    CATALOG.get_or_init(|| Catalog::bundled("en"))
}

/// `songSortOptions` of `SongsPage/SongOptions.tsx`: the orders the Songs page's dropdown lists.
const SONG_SORT_OPTIONS: [&str; 14] = [
    "aToZ",
    "zToA",
    "dateAddedAscending",
    "dateAddedDescending",
    "releasedYearAscending",
    "releasedYearDescending",
    "allTimeMostListened",
    "allTimeLeastListened",
    "monthlyMostListened",
    "monthlyLeastListened",
    "artistNameAscending",
    "artistNameDescending",
    "albumNameAscending",
    "albumNameDescending",
];

/// What the Songs page's sort dropdown shows for an order (`Dropdown.tsx`): the option's label,
/// or for an order it does not list the name made readable (`trackNoAscending`, "Track No Ascending").
pub fn song_sort_label(order: &str) -> String {
    if SONG_SORT_OPTIONS.contains(&order) {
        return catalog().t(&format!("sortTypes.{order}"), &Options::default());
    }
    let mut out = String::new();
    for c in order.chars() {
        if c.is_ascii_uppercase() {
            out.push(' ');
        }
        out.push(c);
    }
    let mut chars = out.chars();
    chars.next().map(|first| first.to_uppercase().chain(chars).collect()).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_listed_order_shows_its_label_and_another_its_name() {
        assert_eq!(song_sort_label("aToZ"), "A to Z");
        assert_eq!(song_sort_label("dateAddedAscending"), "Newest");
        assert_eq!(song_sort_label("trackNoAscending"), "Track No Ascending");
    }
}
