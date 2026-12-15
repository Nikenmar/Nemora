//! The window's words: the view's own translation files through `nemora_i18n` (L8), in the
//! language the profile asks for.

use std::path::Path;
use std::sync::Arc;

use gpui_kit::{Global, SharedString};
use nemora_core::db::Db;
use nemora_i18n::bundled::pick_language;
use nemora_i18n::{Catalog, Options};

/// The catalogue the whole window reads (`cx.global::<Words>()`). A clone is the same catalogue.
#[derive(Clone)]
pub struct Words(Arc<Catalog>);

impl Global for Words {}

impl Words {
    /// The words of a language by the profile's setting: `system`, nothing or a language the view
    /// does not ship follow Windows (`other/appLanguage.ts`).
    pub fn saved(language: Option<&str>) -> Self {
        Self(Arc::new(Catalog::bundled(pick_language(language, &nemora_shell::system::languages()))))
    }

    /// The words of the profile, opened read-only; those of Windows if it cannot be read.
    pub fn of_profile(profile: &Path) -> Self {
        let language = Db::open_read_only(&profile.join("nemora.db"))
            .and_then(|db| nemora_app::user_data::get(&db))
            .map(|data| data["language"].as_str().map(str::to_owned));
        match language {
            Ok(language) => Self::saved(language.as_deref()),
            Err(error) => {
                log::warn!("read the language: {error}");
                Self::saved(None)
            }
        }
    }

    pub fn catalog(&self) -> &Catalog {
        &self.0
    }

    pub fn language(&self) -> &str {
        self.0.language()
    }

    pub fn t(&self, key: &str) -> SharedString {
        self.with(key, &Options::default())
    }

    /// The string for a count (`{{count}}` and the plural forms).
    pub fn count(&self, key: &str, count: usize) -> SharedString {
        self.with(key, &Options::default().count(count as f64))
    }

    pub fn with(&self, key: &str, options: &Options) -> SharedString {
        self.0.t(key, options).into()
    }

    /// What the Songs page's sort dropdown shows for an order (`Dropdown.tsx`): the option's label,
    /// or for an order it does not list the name made readable (`trackNoAscending`, "Track No
    /// Ascending").
    pub fn song_sort(&self, order: &str) -> SharedString {
        if SONG_SORT_OPTIONS.contains(&order) {
            return self.t(&format!("sortTypes.{order}"));
        }
        let mut out = String::new();
        for c in order.chars() {
            if c.is_ascii_uppercase() {
                out.push(' ');
            }
            out.push(c);
        }
        let mut chars = out.chars();
        chars.next().map(|first| first.to_uppercase().chain(chars).collect::<String>()).unwrap_or_default().into()
    }
}

/// `songSortOptions` of `SongsPage/SongOptions.tsx`: the orders the Songs page's dropdown lists.
pub const SONG_SORT_OPTIONS: [&str; 14] = [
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_listed_order_shows_its_label_and_another_its_name() {
        let words = Words::saved(Some("en"));
        assert_eq!(words.song_sort("aToZ"), "A to Z");
        assert_eq!(words.song_sort("dateAddedAscending"), "Newest");
        assert_eq!(words.song_sort("trackNoAscending"), "Track No Ascending");
    }

    #[test]
    fn the_saved_language_is_used_and_an_unknown_one_is_not() {
        assert_eq!(Words::saved(Some("ru")).t("sideBar.home"), "Главная");
        assert_eq!(Words::saved(Some("ru")).language(), "ru");
        assert_ne!(Words::saved(Some("tlh")).language(), "tlh");
    }
}
