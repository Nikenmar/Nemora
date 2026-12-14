//! The web view's names for songs: its row ids, and how a song list is sorted and filtered
//! (`SongSortTypes`, kept in the `sortingStates` slice and sent with every song list request), as
//! the core's sorts and scopes.

use nemora_core::library::{SongScope, SongSort};

/// A list row's id (`viewId`) as the song and, for a duplicate row (`songId:variant`), its
/// variant; a version's row (`songId:v<n>`) gives the song alone.
pub fn parse_view_id(id: &str) -> (&str, Option<i64>) {
    match id.split_once(':') {
        Some((song, variant)) => (song, variant.parse().ok()),
        None => (id, None),
    }
}

/// The sort a song list request names; an unknown or missing name is A to Z, as in the view.
pub fn song_sort(sort: Option<&str>, month_start: &str) -> SongSort {
    match sort.unwrap_or("aToZ") {
        "zToA" => SongSort::TitleDesc,
        // The view's names are Nora's and read backwards: `dateAddedAscending` is labelled
        // "Newest" and 1.x listed the newest songs first under it (Home's Recently Added asks
        // for it too); `dateAddedDescending` is "Oldest".
        "dateAddedAscending" => SongSort::AddedDesc,
        "addedOrder" | "dateAddedDescending" => SongSort::AddedAsc,
        "releasedYearAscending" => SongSort::YearAsc,
        "releasedYearDescending" => SongSort::YearDesc,
        "trackNoAscending" => SongSort::TrackAsc,
        "trackNoDescending" => SongSort::TrackDesc,
        "artistNameAscending" => SongSort::ArtistAsc,
        "artistNameDescending" => SongSort::ArtistDesc,
        "albumNameAscending" => SongSort::AlbumAsc,
        "albumNameDescending" => SongSort::AlbumDesc,
        "allTimeMostListened" => SongSort::PlaysDesc,
        "allTimeLeastListened" => SongSort::PlaysAsc,
        "monthlyMostListened" => SongSort::PlaysSinceDesc(month_start.to_owned()),
        "monthlyLeastListened" => SongSort::PlaysSinceAsc(month_start.to_owned()),
        _ => SongSort::TitleAsc,
    }
}

/// The songs a request covers: the blacklist filters ride on the filter or, from 1.x, the sort.
pub fn song_scope(filter: Option<&str>, sort: Option<&str>) -> SongScope {
    match filter.or(sort) {
        Some("blacklistedSongs") => SongScope::Blacklisted,
        Some("whitelistedSongs") => SongScope::NotBlacklisted,
        _ => SongScope::All,
    }
}

/// The first day of the month of a local `YYYY-MM-DD`.
pub fn month_start(today: &str) -> String {
    format!("{}-01", today.get(..7).unwrap_or("0000-00"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_view_names_map_to_the_core_sorts() {
        assert_eq!(song_sort(None, "2026-12-01"), SongSort::TitleAsc);
        assert_eq!(song_sort(Some("dateAddedAscending"), "2026-12-01"), SongSort::AddedDesc);
        assert_eq!(
            song_sort(Some("monthlyMostListened"), &month_start("2026-12-14")),
            SongSort::PlaysSinceDesc("2026-12-01".to_owned())
        );
        assert_eq!(song_scope(None, Some("blacklistedSongs")), SongScope::Blacklisted);
    }
}
