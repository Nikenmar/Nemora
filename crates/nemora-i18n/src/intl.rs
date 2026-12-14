//! Dates, numbers and lists as the view's `Intl` writes them in WebView2, for the 13 languages of
//! the view. The table (`data/intl.json`) is read off Intl in Edge by `tools/oracle/intl.ts`: per
//! language and per option set the view uses, the order of a date's fields and the text between
//! them, the names of months, weekdays and day periods, the digits, the number grouping and the list
//! patterns. Formatting from it gives Intl's own text (`tests/intl_oracle.rs`). Plural categories come
//! from ICU4X (`icu_plurals`), which agrees with Intl on these languages.
//!
//! Dates are given as local civil fields: the view formats a `Date` in local time, so the caller
//! converts first.

use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::OnceLock;

use fixed_decimal::{Decimal, FloatPrecision};
use icu_locale_core::Locale;
use icu_plurals::{PluralCategory, PluralRules};
use serde::Deserialize;

/// A local date and time, field by field.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LocalDateTime {
    pub year: i32,
    /// 1-12.
    pub month: u8,
    /// 1-31.
    pub day: u8,
    /// 0-23.
    pub hour: u8,
    pub minute: u8,
    pub second: u8,
}

impl LocalDateTime {
    pub const fn new(year: i32, month: u8, day: u8, hour: u8, minute: u8, second: u8) -> Self {
        Self { year, month, day, hour, minute, second }
    }

    /// 0 for Sunday, as `Date.getDay` counts.
    pub fn weekday(&self) -> usize {
        // Days since 1970-01-01 (a Thursday), by the civil-from-days inverse.
        let y = i64::from(self.year) - i64::from(self.month <= 2);
        let era = y.div_euclid(400);
        let yoe = y - era * 400;
        let m = i64::from(self.month);
        let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + i64::from(self.day) - 1;
        let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
        let days = era * 146097 + doe - 719468;
        (days + 4).rem_euclid(7) as usize
    }
}

/// The `Intl.DateTimeFormat` option sets the view uses.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DateSet {
    /// `{}`: `toLocaleDateString()` and a `datetime` format without options.
    Date,
    /// Year, month, day, hour, minute, second, all numeric: `Date.toLocaleString()`.
    DateTime,
    /// `{ year: 'numeric', month: 'long', day: 'numeric' }`.
    YearMonthDayLong,
    /// `{ weekday: 'long', year: 'numeric', month: 'long', day: 'numeric' }`.
    WeekdayYearMonthDayLong,
    /// `{ dateStyle: 'medium' }`.
    DateMedium,
    /// `{ dateStyle: 'long' }`.
    DateLong,
    /// `{ dateStyle: 'medium', timeStyle: 'short' }`.
    DateMediumTimeShort,
    /// `{ month: 'short' }`.
    MonthShort,
    /// `{ month: 'long' }`.
    MonthLong,
    /// `{ weekday: 'short' }`.
    WeekdayShort,
    /// `{ hour: 'numeric' }`.
    Hour,
    /// `{ day: 'numeric', month: 'long' }`.
    DayMonthLong,
    /// `{ month: 'long', year: 'numeric' }`.
    MonthYearLong,
}

impl DateSet {
    pub const ALL: [DateSet; 13] = [
        DateSet::Date,
        DateSet::DateTime,
        DateSet::YearMonthDayLong,
        DateSet::WeekdayYearMonthDayLong,
        DateSet::DateMedium,
        DateSet::DateLong,
        DateSet::DateMediumTimeShort,
        DateSet::MonthShort,
        DateSet::MonthLong,
        DateSet::WeekdayShort,
        DateSet::Hour,
        DateSet::DayMonthLong,
        DateSet::MonthYearLong,
    ];

    /// Its name in the table.
    pub fn name(self) -> &'static str {
        match self {
            DateSet::Date => "date",
            DateSet::DateTime => "dateTime",
            DateSet::YearMonthDayLong => "yearMonthDayLong",
            DateSet::WeekdayYearMonthDayLong => "weekdayYearMonthDayLong",
            DateSet::DateMedium => "dateMedium",
            DateSet::DateLong => "dateLong",
            DateSet::DateMediumTimeShort => "dateMediumTimeShort",
            DateSet::MonthShort => "monthShort",
            DateSet::MonthLong => "monthLong",
            DateSet::WeekdayShort => "weekdayShort",
            DateSet::Hour => "hour",
            DateSet::DayMonthLong => "dayMonthLong",
            DateSet::MonthYearLong => "monthYearLong",
        }
    }

    pub fn from_name(name: &str) -> Option<DateSet> {
        DateSet::ALL.into_iter().find(|set| set.name() == name)
    }
}

#[derive(Deserialize)]
struct Table {
    languages: HashMap<String, Language>,
}

#[derive(Deserialize)]
struct Language {
    dates: HashMap<String, DatePattern>,
    numbers: Numbers,
    list: ListPatterns,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct DatePattern {
    digits: String,
    hour_cycle: Option<String>,
    parts: Vec<Part>,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum Part {
    Literal { lit: String },
    Field { field: String, width: Option<usize>, names: Option<Vec<String>> },
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Numbers {
    digits: String,
    group: Option<String>,
    decimal: Option<String>,
    primary: usize,
    secondary: usize,
    minimum_grouping_digits: usize,
    maximum_fraction_digits: usize,
}

#[derive(Deserialize)]
struct ListPatterns {
    pair: String,
    start: String,
    middle: String,
    end: String,
}

fn table() -> &'static Table {
    static TABLE: OnceLock<Table> = OnceLock::new();
    TABLE.get_or_init(|| serde_json::from_str(include_str!("../data/intl.json")).expect("data/intl.json"))
}

/// The table's entry for a language code: the code itself, else its language part, else English.
fn language(locale: &str) -> &'static Language {
    let languages = &table().languages;
    languages
        .get(locale)
        .or_else(|| {
            let base = locale.split(['-', '_']).next().unwrap_or(locale);
            languages.iter().find(|(code, _)| code.split('-').next() == Some(base)).map(|(_, l)| l)
        })
        .unwrap_or(&languages["en"])
}

/// The languages the table covers.
pub fn languages() -> impl Iterator<Item = &'static str> {
    table().languages.keys().map(String::as_str)
}

fn with_digits(ascii: &str, digits: &str) -> String {
    if digits == "0123456789" {
        return ascii.to_owned();
    }
    let digits: Vec<char> = digits.chars().collect();
    ascii.chars().map(|c| c.to_digit(10).map_or(c, |d| digits[d as usize])).collect()
}

/// A date as `new Intl.DateTimeFormat(locale, set).format(date)` writes it.
pub fn format_date(locale: &str, set: DateSet, at: &LocalDateTime) -> String {
    let pattern = &language(locale).dates[set.name()];
    let mut out = String::new();
    for part in &pattern.parts {
        match part {
            Part::Literal { lit } => out.push_str(lit),
            Part::Field { field, width, names } => {
                if let Some(names) = names {
                    let index = match field.as_str() {
                        "month" => usize::from(at.month) - 1,
                        "weekday" => at.weekday(),
                        _ => usize::from(at.hour),
                    };
                    out.push_str(&names[index]);
                    continue;
                }
                let value = match field.as_str() {
                    "year" => i64::from(at.year),
                    "month" => i64::from(at.month),
                    "day" => i64::from(at.day),
                    "hour" => i64::from(match pattern.hour_cycle.as_deref() {
                        Some("h12") => (at.hour + 11) % 12 + 1,
                        Some("h11") => at.hour % 12,
                        Some("h24") if at.hour == 0 => 24,
                        _ => at.hour,
                    }),
                    "minute" => i64::from(at.minute),
                    _ => i64::from(at.second),
                };
                let ascii = format!("{value:0width$}", width = width.unwrap_or(1));
                out.push_str(&with_digits(&ascii, &pattern.digits));
            }
        }
    }
    out
}

/// The decimal digits of `n` rounded half away from zero to at most `max_fraction` places, from its
/// shortest round-trip form, as ICU rounds a double: (integer digits, fraction digits).
fn decimal_digits(n: f64, max_fraction: usize) -> (String, String) {
    let shortest = format!("{}", n.abs());
    let (int, frac) = shortest.split_once('.').unwrap_or((&shortest, ""));
    let mut digits: Vec<u8> = int.bytes().chain(frac.bytes()).map(|b| b - b'0').collect();
    let mut int_len = int.len();
    if frac.len() > max_fraction {
        let keep = int_len + max_fraction;
        let round_up = digits[keep] >= 5;
        digits.truncate(keep);
        if round_up {
            let mut i = keep;
            loop {
                if i == 0 {
                    digits.insert(0, 1);
                    int_len += 1;
                    break;
                }
                i -= 1;
                if digits[i] == 9 {
                    digits[i] = 0;
                } else {
                    digits[i] += 1;
                    break;
                }
            }
        }
    }
    let text: String = digits.iter().map(|d| char::from(b'0' + d)).collect();
    let (int, frac) = text.split_at(int_len);
    let int = int.trim_start_matches('0');
    (if int.is_empty() { "0".to_owned() } else { int.to_owned() }, frac.trim_end_matches('0').to_owned())
}

/// A number as `n.toLocaleString(locale)` writes it.
pub fn format_number(locale: &str, n: f64) -> String {
    let numbers = &language(locale).numbers;
    if n.is_nan() {
        return "NaN".to_owned();
    }
    let (int, frac) = decimal_digits(n, numbers.maximum_fraction_digits);
    let mut out = String::new();
    if n < 0.0 && (int != "0" || !frac.is_empty()) {
        out.push('-');
    }
    let group = numbers.group.as_deref().filter(|_| int.len() >= numbers.minimum_grouping_digits);
    match group {
        Some(group) => {
            let mut groups = Vec::new();
            let mut rest = int.as_str();
            let mut size = numbers.primary;
            while rest.len() > size {
                let (head, tail) = rest.split_at(rest.len() - size);
                groups.push(tail);
                rest = head;
                size = numbers.secondary;
            }
            groups.push(rest);
            groups.reverse();
            out.push_str(&with_digits(&groups.join(group), &numbers.digits));
        }
        None => out.push_str(&with_digits(&int, &numbers.digits)),
    }
    if !frac.is_empty() {
        out.push_str(numbers.decimal.as_deref().unwrap_or("."));
        out.push_str(&with_digits(&frac, &numbers.digits));
    }
    out
}

/// Whether Spanish writes "e" for "y" before this word: before an /i/ sound, "i…" or "hi…", but
/// not before "hia…", "hie…", "hio…" or "hiu…", where the "hi" is a "y" sound (ICU's rule).
fn spanish_e(next: &str) -> bool {
    let lower: Vec<char> = next.chars().take(3).flat_map(char::to_lowercase).collect();
    match lower.as_slice() {
        ['i', ..] => true,
        ['h', 'i'] => true,
        ['h', 'i', third, ..] => !matches!(third, 'a' | 'e' | 'o' | 'u'),
        _ => false,
    }
}

/// A list as `new Intl.ListFormat(locale).format(items)` writes it: "and", long.
pub fn format_list<S: AsRef<str>>(locale: &str, items: &[S]) -> String {
    let patterns = &language(locale).list;
    let spanish = locale.split(['-', '_']).next() == Some("es");
    let joiner = |literal: &str, next: &str| -> String {
        if spanish && literal == " y " && spanish_e(next) { " e ".to_owned() } else { literal.to_owned() }
    };
    let n = items.len();
    let mut out = String::new();
    for (i, item) in items.iter().enumerate() {
        let item = item.as_ref();
        if i > 0 {
            let literal = match (n, i) {
                (2, _) => &patterns.pair,
                (_, 1) => &patterns.start,
                (_, i) if i == n - 1 => &patterns.end,
                _ => &patterns.middle,
            };
            out.push_str(&joiner(literal, item));
        }
        out.push_str(item);
    }
    out
}

/// The plural category `new Intl.PluralRules(locale).select(n)` gives: `zero`, `one`, `two`, `few`,
/// `many` or `other`. The number is first rounded as Intl rounds it, to three fraction digits.
pub fn plural_category(locale: &str, n: f64) -> &'static str {
    thread_local! {
        static RULES: RefCell<HashMap<String, Option<PluralRules>>> = RefCell::default();
    }
    if !n.is_finite() {
        return "other";
    }
    let (int, frac) = decimal_digits(n, 3);
    let text = if frac.is_empty() { int } else { format!("{int}.{frac}") };
    let decimal = text.parse::<Decimal>().or_else(|_| Decimal::try_from_f64(n.abs(), FloatPrecision::RoundTrip));
    let Ok(decimal) = decimal else { return "other" };
    let category = RULES.with_borrow_mut(|rules| {
        let rule = rules.entry(locale.to_owned()).or_insert_with(|| {
            let parsed: Locale = locale.replace('_', "-").parse().ok()?;
            PluralRules::try_new(parsed.into(), Default::default()).ok()
        });
        rule.as_ref().map(|rule| rule.category_for(&decimal))
    });
    let Some(category) = category else {
        return if n == 1.0 { "one" } else { "other" };
    };
    match category {
        PluralCategory::Zero => "zero",
        PluralCategory::One => "one",
        PluralCategory::Two => "two",
        PluralCategory::Few => "few",
        PluralCategory::Many => "many",
        PluralCategory::Other => "other",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn weekday_counts_from_sunday() {
        assert_eq!(LocalDateTime::new(2026, 12, 13, 0, 0, 0).weekday(), 0);
        assert_eq!(LocalDateTime::new(2026, 12, 14, 0, 0, 0).weekday(), 1);
        assert_eq!(LocalDateTime::new(2000, 2, 29, 0, 0, 0).weekday(), 2);
        assert_eq!(LocalDateTime::new(1970, 1, 1, 0, 0, 0).weekday(), 4);
    }

    #[test]
    fn rounding_is_half_away_from_zero_on_the_shortest_form() {
        assert_eq!(decimal_digits(1.0005, 3), ("1".into(), "001".into()));
        assert_eq!(decimal_digits(99.9999, 3), ("100".into(), String::new()));
        assert_eq!(decimal_digits(1234.0, 3), ("1234".into(), String::new()));
    }

    #[test]
    fn spanish_y_turns_to_e_before_an_i_sound() {
        assert!(spanish_e("Inés") && spanish_e("hi") && spanish_e("Hilda"));
        assert!(!spanish_e("hielo") && !spanish_e("Hiato") && !spanish_e("Oscar"));
    }
}
