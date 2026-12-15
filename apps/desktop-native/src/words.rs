//! The window's words: the view's own translation files through `nemora_i18n` (L8), in the
//! language the profile asks for.

use std::path::Path;
use std::sync::Arc;

use gpui_kit::{Global, SharedString};
use nemora_app::smart_shuffle::Mode;
use nemora_core::db::Db;
use nemora_core::time::local_day;
use nemora_i18n::bundled::pick_language;
use nemora_i18n::intl::{DateSet, LocalDateTime};
use nemora_i18n::{Catalog, Component, Options, Own, Piece, Value};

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

    /// Words whose looks, marked by these tags, are not kept.
    pub fn unmarked(&self, key: &str, options: &Options, marks: &[&'static str]) -> String {
        fn text(pieces: &[Piece]) -> String {
            pieces
                .iter()
                .map(|piece| match piece {
                    Piece::Text(said) => said.clone(),
                    Piece::Component { children, .. } | Piece::Element { children, .. } => {
                        text(children.as_deref().unwrap_or_default())
                    }
                })
                .collect()
        }
        let marks: Vec<_> = marks.iter().map(|name| Component { name, own: Own::Nothing }).collect();
        text(&self.catalog().trans(key, options, Some(&marks)))
    }

    pub fn with(&self, key: &str, options: &Options) -> SharedString {
        self.0.t(key, options).into()
    }

    /// A length in words (`calculateTimeFromSeconds`): "1 hour 8 minutes 51 seconds". Months of thirty
    /// days and years of twelve such months, as the view counts.
    pub fn length(&self, ms: i64) -> SharedString {
        let seconds = ms.max(0) / 1000;
        let units = [
            ("year", seconds / (60 * 60 * 24 * 360)),
            ("month", seconds / (60 * 60 * 24 * 30) % 12),
            ("day", seconds / (60 * 60 * 24) % 30),
            ("hour", seconds / (60 * 60) % 24),
            ("minute", seconds / 60 % 60),
        ];
        let mut words: Vec<SharedString> = units
            .into_iter()
            .filter(|(_, count)| *count > 0)
            .map(|(unit, count)| self.count(&format!("time.{unit}WithCount"), count as usize))
            .collect();
        words.push(self.count("time.secondWithCount", (seconds % 60) as usize));
        words.join(" ").into()
    }

    /// What Smart Shuffle leans to; `None` is its usual way.
    pub fn shuffle_mode(&self, mode: Option<Mode>) -> SharedString {
        self.t(match mode {
            None => "smartShuffle.modeClassic",
            Some(Mode::Comfort) => "smartShuffle.modeComfort",
            Some(Mode::Discovery) => "smartShuffle.modeDiscovery",
            Some(Mode::Rediscover) => "smartShuffle.modeRediscover",
            Some(Mode::Flow) => "smartShuffle.modeFlow",
        })
    }

    /// The string `key` with the day of a moment here as its `name`, the month in words.
    pub fn day(&self, key: &str, name: &str, at_ms: i64) -> SharedString {
        let day = local_day(at_ms, nemora_shell::clock::utc_offset_min());
        let mut fields = day.splitn(3, '-').map(|field| field.parse::<i32>().unwrap_or(1));
        let mut field = || fields.next().unwrap_or(1);
        let (year, month, day) = (field(), field() as u8, field() as u8);
        let date = Value::Date(LocalDateTime::new(year, month, day, 0, 0, 0));
        self.with(key, &Options::new().with(name, date).date_format(name, DateSet::YearMonthDayLong))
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
    fn a_length_names_every_unit_it_has() {
        let words = Words::saved(Some("en"));
        assert_eq!(words.length(0), "0 seconds");
        assert_eq!(words.length(4_131_900), "1 hour 8 minutes 51 seconds");
        assert_eq!(words.length(86_400_000), "1 day 0 seconds");
    }

    #[test]
    fn the_saved_language_is_used_and_an_unknown_one_is_not() {
        assert_eq!(Words::saved(Some("ru")).t("sideBar.home"), "Главная");
        assert_eq!(Words::saved(Some("ru")).language(), "ru");
        assert_ne!(Words::saved(Some("tlh")).language(), "tlh");
    }
}
