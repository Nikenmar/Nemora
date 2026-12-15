//! What a page of songs is filtered and ordered by, as every such page offers it.

use gpui_kit::{App, SharedString, Window};

use crate::primitives::Dropdown;
use crate::words::{SONG_SORT_OPTIONS, Words};

/// No filter.
pub const EVERYTHING: &str = "notSelected";
const FILTERS: [&str; 3] = [EVERYTHING, "blacklistedSongs", "whitelistedSongs"];

pub fn filter(
    chosen: &'static str,
    words: &Words,
    on_pick: impl Fn(&'static str, &mut Window, &mut App) + 'static,
) -> Dropdown {
    let name = |filter: &str| words.t(&format!("filterTypes.{filter}"));
    Dropdown::new("songs-filter", "filter_list", name(chosen)).tooltip(words.t("common.filterBy")).choices(
        FILTERS.map(|filter| (name(filter), filter)).to_vec(),
        chosen,
        on_pick,
    )
}

/// `own`: an order only this page has, after the others.
pub fn sort(
    chosen: &str,
    own: Option<(SharedString, &'static str)>,
    words: &Words,
    on_pick: impl Fn(&'static str, &mut Window, &mut App) + 'static,
) -> Dropdown {
    let name = match &own {
        Some((name, id)) if *id == chosen => name.clone(),
        _ => words.song_sort(chosen),
    };
    let sorts = SONG_SORT_OPTIONS.iter().map(|sort| (words.song_sort(sort), *sort)).chain(own).collect();
    Dropdown::new("songs-sort", "swap_vert", name).tooltip(words.t("common.sortBy")).choices(sorts, chosen, on_pick)
}
