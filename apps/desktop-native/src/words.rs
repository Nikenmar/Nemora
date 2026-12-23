//! The window's words: the view's own translation files through `nemora_i18n`, in the
//! language the profile asks for.

use std::path::Path;
use std::sync::{Arc, OnceLock};

use gpui_kit::{Global, SharedString};
use nemora_app::smart_shuffle::Mode;
use nemora_core::db::Db;
use nemora_core::time::civil_from_days;
use nemora_i18n::bundled::pick_language;
use nemora_i18n::intl::{DateSet, LocalDateTime, format_date, format_number};
use nemora_i18n::{Catalog, Component, Options, Own, Piece, Value};

/// Stands in the options of [`Words::marked`] for the words that are not Nemora's own.
pub const THEIRS: &str = "\u{e000}";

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

    /// The pieces of a string that has these tags, with `theirs` where the options say [`THEIRS`]. It
    /// is put in after the tags are read, so that a `<` in a search or in a name is not one of them.
    pub fn marked(&self, key: &str, options: &Options, marks: &[&'static str], theirs: &str) -> Vec<Piece> {
        fn put(pieces: &mut [Piece], theirs: &str) {
            for piece in pieces {
                match piece {
                    Piece::Text(said) => *said = said.replace(THEIRS, theirs),
                    Piece::Component { children, .. } | Piece::Element { children, .. } => {
                        put(children.as_deref_mut().unwrap_or_default(), theirs);
                    }
                }
            }
        }
        let marks: Vec<_> = marks.iter().map(|name| Component { name, own: Own::Nothing }).collect();
        let mut pieces = self.catalog().trans(key, options, Some(&marks));
        put(&mut pieces, theirs);
        pieces
    }

    /// Words whose looks, marked by these tags, are not kept.
    pub fn unmarked(&self, key: &str, options: &Options, marks: &[&'static str]) -> String {
        self.marked(key, options, marks, "").iter().map(Piece::words).collect()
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

    /// How long ago it was, by the greatest unit there is of it (`calculateElapsedTime`).
    pub fn elapsed(&self, at_ms: i64, now_ms: i64) -> SharedString {
        const UNITS: [(&str, i64); 6] =
            [("second", 1), ("minute", 60), ("hour", 60), ("day", 24), ("month", 30), ("year", 12)];
        let (mut passed, mut unit) = ((now_ms - at_ms).abs() / 1000, "second");
        for (next, length) in UNITS {
            if passed < length {
                break;
            }
            (passed, unit) = (passed / length, next);
        }
        self.count(&format!("elapsedTime.{unit}"), passed as usize)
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
        let date = Value::Date(local(at_ms));
        self.with(key, &Options::new().with(name, date).date_format(name, DateSet::YearMonthDayLong))
    }

    /// The day of a moment here without its year, the month in words.
    pub fn day_of_year(&self, at_ms: i64) -> String {
        format_date(self.language(), DateSet::DayMonthLong, &local(at_ms))
    }

    /// The day a version was released, with its weekday.
    pub fn released_on(&self, at_ms: i64) -> SharedString {
        let options = Options::new().with("val", Value::Date(local(at_ms)));
        self.with("settingsPage.releasedOn", &options.date_format("val", DateSet::WeekdayYearMonthDayLong))
    }

    /// The day of a moment here, all in figures, as Windows writes it (`Date.toLocaleDateString()`,
    /// see [`windows_language`]).
    pub fn date(&self, at_ms: i64) -> SharedString {
        format_date(windows_language(), DateSet::Date, &local(at_ms)).into()
    }

    /// The day and the time of a moment here, all in figures, as Windows writes them
    /// (`Date.toLocaleString()`, see [`windows_language`]).
    pub fn moment(&self, at_ms: i64) -> SharedString {
        format_date(windows_language(), DateSet::DateTime, &local(at_ms)).into()
    }

    /// The day and the time of a moment here, the month in words.
    pub fn moment_in_words(&self, at_ms: i64) -> SharedString {
        format_date(self.language(), DateSet::DateMediumTimeShort, &local(at_ms)).into()
    }

    /// A day of the calendar, counted since 1970, written this way.
    pub fn on(&self, day: i64, set: DateSet) -> SharedString {
        let (year, month, day) = civil_from_days(day);
        format_date(self.language(), set, &LocalDateTime::new(year as i32, month as u8, day as u8, 0, 0, 0)).into()
    }

    /// A number as it is written in the language, its thousands apart.
    pub fn number(&self, number: f64) -> SharedString {
        format_number(self.language(), number).into()
    }

    /// An hour of the clock.
    pub fn hour(&self, hour: u8) -> SharedString {
        format_date(self.language(), DateSet::Hour, &LocalDateTime::new(2024, 1, 1, hour, 0, 0)).into()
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

/// A moment as the clock and the calendar here show it.
/// The language the view's `toLocaleString()` with no locale writes in: the web view's own, which is
/// Windows' display language whatever language the app speaks. A language the table lacks is
/// written as in English.
fn windows_language() -> &'static str {
    static LANGUAGE: OnceLock<String> = OnceLock::new();
    LANGUAGE.get_or_init(|| nemora_shell::system::languages().into_iter().next().unwrap_or_else(|| "en".to_owned()))
}

fn local(at_ms: i64) -> LocalDateTime {
    let at_ms = at_ms + nemora_shell::clock::utc_offset_min() * 60_000;
    let (days, ms) = (at_ms.div_euclid(86_400_000), at_ms.rem_euclid(86_400_000));
    let ((year, month, day), seconds) = (civil_from_days(days), ms / 1000);
    let [hour, minute, second] = [seconds / 3600, seconds / 60 % 60, seconds % 60].map(|part| part as u8);
    LocalDateTime::new(year as i32, month as u8, day as u8, hour, minute, second)
}

/// A count in few signs (`valueRounder.ts`): "1.25 K".
pub fn short_count(count: i64) -> String {
    for (unit, sign) in [(1e12, "T"), (1e9, "B"), (1e6, "M"), (1e3, "K")] {
        if count as f64 >= unit {
            return format!("{}\u{202f}{sign}", (count as f64 / unit * 100.0).round() / 100.0);
        }
    }
    count.to_string()
}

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
    fn dates_in_figures_follow_windows_and_not_the_app() {
        let at = 1_795_000_000_000;
        let (english, japanese) = (Words::saved(Some("en")), Words::saved(Some("ja")));
        assert_eq!(english.moment(at), japanese.moment(at));
        assert_eq!(english.date(at), japanese.date(at));
        assert_eq!(english.moment(at), format_date(windows_language(), DateSet::DateTime, &local(at)));
    }

    #[test]
    fn large_counts_are_shortened() {
        assert_eq!(short_count(999), "999");
        assert_eq!(short_count(1234), "1.23\u{202f}K");
        assert_eq!(short_count(2_000_000), "2\u{202f}M");
    }

    #[test]
    fn how_long_ago_is_told_by_the_greatest_unit() {
        let words = Words::saved(Some("en"));
        let ago = |minutes: i64| words.elapsed(0, minutes * 60_000);
        assert_eq!(ago(0), "0 seconds ago");
        assert_eq!(ago(59), "59 minutes ago");
        assert_eq!(ago(60), "1 hour ago");
        assert_eq!(ago(29 * 24 * 60), "29 days ago");
        assert_eq!(ago(70 * 24 * 60), "2 months ago");
        assert_eq!(ago(730 * 24 * 60), "2 years ago");
    }

    #[test]
    fn the_saved_language_is_used_and_an_unknown_one_is_not() {
        assert_eq!(Words::saved(Some("ru")).t("sideBar.home"), "Главная");
        assert_eq!(Words::saved(Some("ru")).language(), "ru");
        assert_ne!(Words::saved(Some("tlh")).language(), "tlh");
    }
}
