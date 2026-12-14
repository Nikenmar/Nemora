//! L8 (docs/gpui/04-logic-to-rust.md): the view's translations from `nemora-i18n`, for the view's
//! shadow (`other/i18nShadow.ts`): i18next translates as before, and the view asks this for the same
//! `t()` and logs any difference.

use std::collections::HashMap;
use std::sync::{LazyLock, Mutex};

use nemora_i18n::intl::{DateSet, LocalDateTime};
use nemora_i18n::{Catalog, Options, Value};
use serde::Deserialize;

/// A value of a `t()` call's options, as the view sends it.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(tag = "kind", content = "value", rename_all = "camelCase")]
#[cfg_attr(test, derive(specta::Type))]
pub enum I18nArg {
    Text(String),
    Number(f64),
    Bool(bool),
    /// A `Date` by its local fields: year, month (1-12), day, hour, minute, second.
    Date([i32; 6]),
    List(Vec<String>),
    Null,
    /// Any other object.
    Object,
    /// A property that is there and `undefined`.
    Unset,
}

impl I18nArg {
    fn into_value(self) -> Value {
        match self {
            I18nArg::Text(text) => Value::Text(text),
            I18nArg::Number(n) => Value::Number(n),
            I18nArg::Bool(b) => Value::Bool(b),
            I18nArg::Date([year, month, day, hour, minute, second]) => {
                let field = |v: i32| u8::try_from(v).unwrap_or(0);
                Value::Date(LocalDateTime::new(
                    year,
                    field(month),
                    field(day),
                    field(hour),
                    field(minute),
                    field(second),
                ))
            }
            I18nArg::List(items) => Value::List(items),
            I18nArg::Null => Value::Null,
            I18nArg::Object => Value::Object,
            I18nArg::Unset => Value::Unset,
        }
    }
}

/// One catalogue per language asked for, built on first use.
static CATALOGS: LazyLock<Mutex<HashMap<String, Catalog>>> = LazyLock::new(Mutex::default);

/// `i18n.t(key, options)` in `language`: the options as name and value, and the date formats of
/// `formatParams` by their name in `nemora_i18n::intl::DateSet` (`yearMonthDayLong`, …).
#[tauri::command]
#[cfg_attr(test, specta::specta)]
pub fn i18n_t(
    language: String,
    key: String,
    args: Vec<(String, I18nArg)>,
    date_formats: Vec<(String, String)>,
) -> Result<String, String> {
    let mut options = Options::new();
    for (name, arg) in args {
        options.set(&name, arg.into_value());
    }
    for (name, set) in date_formats {
        let set = DateSet::from_name(&set).ok_or_else(|| format!("no date format named {set}"))?;
        options = options.date_format(&name, set);
    }
    let mut catalogs = CATALOGS.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let catalog = catalogs.entry(language.clone()).or_insert_with(|| Catalog::bundled(&language));
    Ok(catalog.t(&key, &options))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_command_answers_as_the_catalogue() {
        let args = vec![("count".to_owned(), I18nArg::Number(1.0))];
        assert_eq!(
            i18n_t("en".into(), "common.songWithCount".into(), args.clone(), Vec::new()),
            Ok(Catalog::bundled("en").t("common.songWithCount", &Options::new().count(1.0)))
        );
        assert!(i18n_t("en".into(), "common.cancel".into(), Vec::new(), vec![("d".into(), "nope".into())]).is_err());
    }
}
