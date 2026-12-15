//! `t()` as i18next 24.2.3 answers it with the view's settings (`i18n.ts`: one namespace,
//! `fallbackLng: 'en'`, `escapeValue: false`, every other option at its default): key lookup with the
//! language hierarchy and the English fallback, plural suffixes by CLDR, `{{…}}` interpolation with
//! the `datetime` and `list` formats, and `$t(…)` nesting with its JSON options. Ported step for step
//! from i18next's Translator, Interpolator, ResourceStore and Formatter, quirks included: an
//! interpolated value replaces the first occurrence of the placeholder's text, a missing value leaves
//! the placeholder as it is, and a value that brings in a new `$t(` turns nesting off.

use std::collections::HashMap;

use serde_json::Value as Json;

use crate::intl::{DateSet, LocalDateTime, format_date, format_list, plural_category};
use crate::js;

const NAMESPACE: &str = "translation";
const FALLBACK: &str = "en";
/// i18next's `maxReplaces`.
const MAX_REPLACES: usize = 1000;

/// A value passed to `t()`.
#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    Text(String),
    Number(f64),
    Bool(bool),
    /// A `Date`, as its local civil fields.
    Date(LocalDateTime),
    /// An array of strings.
    List(Vec<String>),
    /// `null`.
    Null,
    /// Any other object: it prints as `[object Object]`.
    Object,
    /// A property that is there and `undefined`: a placeholder for it becomes empty, where a missing
    /// one stays as it is.
    Unset,
}

impl Value {
    /// `'' + value`, i18next's `makeString`.
    fn make_string(&self) -> String {
        match self {
            Value::Text(text) => text.clone(),
            Value::Number(n) => js::number_to_string(*n),
            Value::Bool(b) => b.to_string(),
            Value::Date(at) => {
                format!("{:04}-{:02}-{:02}T{:02}:{:02}:{:02}", at.year, at.month, at.day, at.hour, at.minute, at.second)
            }
            Value::List(items) => items.join(","),
            Value::Null | Value::Unset => String::new(),
            Value::Object => "[object Object]".to_owned(),
        }
    }
}

impl From<&Json> for Value {
    fn from(json: &Json) -> Self {
        match json {
            Json::Null => Value::Null,
            Json::Bool(b) => Value::Bool(*b),
            Json::Number(n) => Value::Number(n.as_f64().unwrap_or(f64::NAN)),
            Json::String(s) => Value::Text(s.clone()),
            Json::Array(items) => Value::List(
                items
                    .iter()
                    .map(|item| match item {
                        Json::String(s) => s.clone(),
                        Json::Null => String::new(),
                        other => Value::from(other).make_string(),
                    })
                    .collect(),
            ),
            Json::Object(_) => Value::Object,
        }
    }
}

/// The options object of a `t()` call: its values by name, in order, a later one replacing an
/// earlier one of the same name (`{ ...a, ...b }`), and the `formatParams` of its dates.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Options {
    values: Vec<(String, Value)>,
    format_params: Vec<(String, DateSet)>,
}

impl Options {
    pub fn new() -> Self {
        Self::default()
    }

    /// Sets a value, as `options[name] = value`.
    pub fn set(&mut self, name: &str, value: Value) -> &mut Self {
        match self.values.iter_mut().find(|(n, _)| n == name) {
            Some((_, slot)) => *slot = value,
            None => self.values.push((name.to_owned(), value)),
        }
        self
    }

    pub fn with(mut self, name: &str, value: Value) -> Self {
        self.set(name, value);
        self
    }

    pub fn text(self, name: &str, text: impl Into<String>) -> Self {
        self.with(name, Value::Text(text.into()))
    }

    pub fn count(self, count: f64) -> Self {
        self.with("count", Value::Number(count))
    }

    /// `formatParams: { [name]: options }` for a `{{name, datetime}}` placeholder.
    pub fn date_format(mut self, name: &str, set: DateSet) -> Self {
        self.format_params.retain(|(n, _)| n != name);
        self.format_params.push((name.to_owned(), set));
        self
    }

    pub fn get(&self, name: &str) -> Option<&Value> {
        self.values.iter().find(|(n, _)| n == name).map(|(_, v)| v)
    }

    fn has_own(&self, name: &str) -> bool {
        self.values.iter().any(|(n, _)| n == name)
    }

    fn remove(&mut self, name: &str) {
        self.values.retain(|(n, _)| n != name);
    }

    /// `{ ...self, ...other }`.
    pub(crate) fn merged_with(&self, other: &Options) -> Options {
        let mut out = self.clone();
        for (name, value) in &other.values {
            out.set(name, value.clone());
        }
        for (name, set) in &other.format_params {
            out = out.date_format(name, *set);
        }
        out
    }

    /// The value i18next looks a placeholder up as: `undefined` for a missing one and for one set to
    /// `undefined`.
    fn lookup(&self, name: &str) -> Option<&Value> {
        match self.get(name) {
            Some(Value::Unset) | None => None,
            found => found,
        }
    }

    /// Whether `count` asks for a plural form: it is there and not a string.
    fn plural_count(&self) -> Option<f64> {
        match self.get("count")? {
            Value::Number(n) => Some(*n),
            Value::Bool(b) => Some(f64::from(u8::from(*b))),
            Value::Null => Some(0.0),
            Value::Text(_) | Value::Unset => None,
            Value::Date(_) | Value::List(_) | Value::Object => Some(f64::NAN),
        }
    }

    fn has_default_value(&self) -> bool {
        self.values.iter().any(|(n, v)| n.starts_with("defaultValue") && *v != Value::Unset)
    }
}

/// The view's strings for one language, with English under them.
#[derive(Debug, Clone)]
pub struct Catalog {
    language: String,
    bundles: HashMap<String, Json>,
}

/// What a lookup found.
enum Found<'a> {
    Text(&'a str),
    Other(&'a Json),
}

impl Catalog {
    /// A catalogue for `language`, with no strings yet.
    pub fn new(language: &str) -> Self {
        Self { language: language.to_owned(), bundles: HashMap::new() }
    }

    /// Adds a language's strings (the JSON of `assets/locales/<language>/<language>.json`).
    pub fn add_bundle(&mut self, language: &str, json: &str) -> Result<(), serde_json::Error> {
        self.bundles.insert(language.to_owned(), serde_json::from_str(json)?);
        Ok(())
    }

    pub fn language(&self) -> &str {
        &self.language
    }

    /// `i18n.t(key, options)`.
    pub fn t(&self, key: &str, options: &Options) -> String {
        self.translate(key, options, None).0
    }

    /// `i18n.exists(key)`.
    pub fn exists(&self, key: &str) -> bool {
        let (key, namespace, _) = extract_from_key(key);
        self.resolve(&key, &namespace, &Options::default()).is_some()
    }

    /// The codes a lookup tries, in order: the language, its language part, English.
    fn hierarchy(&self) -> Vec<String> {
        let mut codes = vec![self.language.clone()];
        if let Some((base, _)) = self.language.replace('_', "-").split_once('-') {
            codes = vec![self.language.replace('_', "-"), base.to_owned()];
        }
        if !codes.iter().any(|c| c == FALLBACK) {
            codes.push(FALLBACK.to_owned());
        }
        codes
    }

    fn resolve<'a>(&'a self, key: &str, namespace: &str, options: &Options) -> Option<Found<'a>> {
        let count = options.plural_count();
        let zero = matches!(options.get("count"), Some(Value::Number(n)) if *n == 0.0);
        for code in self.hierarchy() {
            let mut keys = vec![key.to_owned()];
            if let Some(count) = count {
                let category = if count.is_nan() { "other" } else { plural_category(&code, count) };
                keys.push(format!("{key}_{category}"));
                if zero {
                    keys.push(format!("{key}_zero"));
                }
            }
            while let Some(candidate) = keys.pop() {
                match self.resource(&code, namespace, &candidate) {
                    None | Some(Json::Null) => {}
                    Some(Json::String(text)) => return Some(Found::Text(text)),
                    Some(other) => return Some(Found::Other(other)),
                }
            }
        }
        None
    }

    /// ResourceStore.getResource: the path split at dots, then deepFind for keys that hold dots.
    fn resource(&self, code: &str, namespace: &str, key: &str) -> Option<&Json> {
        if namespace != NAMESPACE {
            return None;
        }
        let root = self.bundles.get(code)?;
        let direct = path(root, key);
        if json_truthy(direct) {
            return direct;
        }
        deep_find(root, key)
    }

    /// Translator.translate: the string with its interpolations and nestings done, and whether the
    /// search for `$t(` started over (i18next's shared regular expression was reset).
    fn translate(&self, original_key: &str, options: &Options, last_key: Option<&str>) -> (String, bool) {
        let (key, namespace, matched) = extract_from_key(original_key);
        let resolved = self.resolve(&key, &namespace, options);
        let res = match resolved {
            Some(Found::Other(json)) if json.is_object() || json.is_array() => {
                return (format!("key '{key} ({})' returned an object instead of string.", self.language), matched);
            }
            Some(Found::Other(json)) => Value::from(json).make_string(),
            Some(Found::Text(text)) => text.to_owned(),
            None => match options.get("defaultValue") {
                Some(value) if options.has_default_value() && *value != Value::Null => value.make_string(),
                _ => key.clone(),
            },
        };
        (self.extend_translation(res, original_key, options, last_key), true)
    }

    /// Translator.extendTranslation: interpolation, then nesting unless a value brought a `$t(` in.
    fn extend_translation(&self, res: String, key: &str, options: &Options, last_key: Option<&str>) -> String {
        let before = js::count_delimited(&res, "$t(", ")");
        let res = self.interpolate(&res, options, Some(options));
        let after = js::count_delimited(&res, "$t(", ")");
        if before < after {
            return res;
        }
        self.nest(res, key, options, last_key)
    }

    /// An interpolation with no `t()` options behind it, as `<Trans>` does on the text it lays out.
    pub(crate) fn interpolate_text(&self, text: &str, data: &Options) -> String {
        self.interpolate(text, data, None)
    }

    /// Interpolator.interpolate: `{{- name}}` first, then `{{name}}`, each from the left.
    fn interpolate(&self, text: &str, data: &Options, options: Option<&Options>) -> String {
        let mut text = text.to_owned();
        for open in ["{{-", "{{"] {
            let mut last_index = 0;
            let mut replaces = 0;
            while let Some(found) = js::find_delimited(&text, last_index, open, "}}") {
                let matched = text[found.start..found.end].to_owned();
                let name = js::trim(&text[found.inner_start..found.inner_end]).to_owned();
                let value = match self.handle_format(&name, data, options) {
                    Some(value) => value,
                    None if options.is_some_and(|o| o.has_own(&name)) => String::new(),
                    None => {
                        last_index = found.end;
                        continue;
                    }
                };
                text = js::replace_first_literal(&text, &matched, &value);
                last_index = (found.end + value.len()).saturating_sub(matched.len());
                while last_index < text.len() && !text.is_char_boundary(last_index) {
                    last_index += 1;
                }
                replaces += 1;
                if replaces >= MAX_REPLACES {
                    break;
                }
            }
        }
        text
    }

    /// The value for a placeholder, `None` for `undefined`: a plain name, or `name, format`.
    fn handle_format(&self, name: &str, data: &Options, options: Option<&Options>) -> Option<String> {
        let Some((value_name, formats)) = name.split_once(',') else {
            return data.lookup(name).map(Value::make_string);
        };
        let value_name = js::trim(value_name);
        let format = js::trim(formats);
        let value = data.lookup(value_name).cloned();
        let format_params = options.map_or(&data.format_params, |o| &o.format_params);
        let set = format_params
            .iter()
            .chain(&data.format_params)
            .find(|(n, _)| n == value_name)
            .map_or(DateSet::Date, |(_, set)| *set);
        self.format(value, format, set).map(|v| v.make_string())
    }

    /// Formatter.format with the formats the view's strings use, `datetime` and `list`; another
    /// format leaves the value as it is.
    fn format(&self, value: Option<Value>, formats: &str, set: DateSet) -> Option<Value> {
        let mut value = value;
        for format in formats.split(',') {
            let name = js::trim(format).to_lowercase();
            value = match (name.as_str(), value) {
                ("datetime", Some(Value::Date(at))) => Some(Value::Text(format_date(&self.language, set, &at))),
                ("list", Some(Value::List(items))) => Some(Value::Text(format_list(&self.language, &items))),
                ("list", Some(Value::Text(text))) => {
                    let chars: Vec<String> = text.chars().map(String::from).collect();
                    Some(Value::Text(format_list(&self.language, &chars)))
                }
                // `Intl.ListFormat.format(undefined)` is the empty list.
                ("list", None) => Some(Value::Text(String::new())),
                (_, value) => value,
            };
        }
        value
    }

    /// Interpolator.nest: each `$t(key)` or `$t(key, {json})` replaced with its translation.
    fn nest(&self, mut text: String, key: &str, options: &Options, last_key: Option<&str>) -> String {
        let mut last_index = 0;
        let mut guard = 0;
        while let Some(found) = js::find_delimited(&text, last_index, "$t(", ")") {
            guard += 1;
            if guard > MAX_REPLACES {
                break;
            }
            let matched = text[found.start..found.end].to_owned();
            let mut inner = text[found.inner_start..found.inner_end].to_owned();
            let mut cloned = options.clone();
            cloned.remove("defaultValue");
            let mut formatters = Vec::new();
            let do_reduce = matched.contains(',') && !braced(&inner);
            if do_reduce {
                let mut parts = inner.split(',').map(|p| js::trim(p).to_owned());
                let first = parts.next().unwrap_or_default();
                formatters = parts.collect();
                inner = first;
            }
            let (nested_key, reset_by_options) = self.handle_has_options(js::trim(&inner), &mut cloned);
            let (value, reset) = if last_key == Some(nested_key.as_str()) {
                (String::new(), false)
            } else {
                self.translate(&nested_key, &cloned, Some(key))
            };
            let mut value = value;
            if do_reduce {
                let mut current = Some(Value::Text(js::trim(&value).to_owned()));
                for formatter in &formatters {
                    current = self.format(current, formatter, DateSet::Date);
                }
                value = current.map(|v| v.make_string()).unwrap_or_default();
            }
            text = js::replace_first(&text, &matched, &value);
            last_index = if reset || reset_by_options { 0 } else { found.end.min(text.len()) };
            while last_index < text.len() && !text.is_char_boundary(last_index) {
                last_index += 1;
            }
        }
        text
    }

    /// Interpolator.nest's handleHasOptions: `key, {json}` merges the JSON into the options; a JSON
    /// that does not parse makes `key,{json}` the key. Also whether it interpolated (which resets
    /// i18next's search).
    fn handle_has_options(&self, key: &str, cloned: &mut Options) -> (String, bool) {
        if !key.contains(',') {
            return (key.to_owned(), false);
        }
        let (head, tail) = split_options(key);
        let options_string = format!("{{{}", tail.unwrap_or("undefined"));
        let mut options_string = self.interpolate(&options_string, cloned, None);
        let singles = options_string.matches('\'').count();
        let doubles = options_string.matches('"').count();
        if (singles.is_multiple_of(2) && doubles == 0) || !doubles.is_multiple_of(2) {
            options_string = options_string.replace('\'', "\"");
        }
        match serde_json::from_str::<Json>(&options_string) {
            Ok(Json::Object(map)) => {
                for (name, json) in &map {
                    cloned.set(name, Value::from(json));
                }
                if let Some(Json::String(default)) = map.get("defaultValue")
                    && default.contains("{{")
                {
                    cloned.remove("defaultValue");
                }
                (head.to_owned(), true)
            }
            Ok(other) => {
                // A JSON that is not an object spreads nothing.
                let _ = other;
                (head.to_owned(), true)
            }
            Err(_) => (format!("{head},{options_string}"), true),
        }
    }
}

/// `/{.*}/.test(text)`: a "{" before a "}" on one line.
fn braced(text: &str) -> bool {
    text.split(['\n', '\r', '\u{2028}', '\u{2029}'])
        .any(|line| line.find('{').is_some_and(|open| line[open..].contains('}')))
}

/// `key.split(/,[ ]*{/)`: the text before the first match, and between the first and the second.
fn split_options(key: &str) -> (&str, Option<&str>) {
    let bytes = key.as_bytes();
    let separator = |from: usize| -> Option<(usize, usize)> {
        let mut i = from;
        while i < bytes.len() {
            if bytes[i] == b',' {
                let mut j = i + 1;
                while j < bytes.len() && bytes[j] == b' ' {
                    j += 1;
                }
                if j < bytes.len() && bytes[j] == b'{' {
                    return Some((i, j + 1));
                }
            }
            i += 1;
        }
        None
    };
    match separator(0) {
        None => (key, None),
        Some((at, after)) => {
            let end = separator(after).map_or(key.len(), |(next, _)| next);
            (&key[..at], Some(&key[after..end]))
        }
    }
}

/// Translator.extractFromKey with `:` and `.`: a key that looks like a path splits off its
/// namespace at the first `:`. Also whether a `$t(` search ran on it (which resets i18next's).
fn extract_from_key(key: &str) -> (String, String, bool) {
    if !key.contains(':') || !looks_like_object_path(key) {
        return (key.to_owned(), NAMESPACE.to_owned(), false);
    }
    if js::find_delimited(key, 0, "$t(", ")").is_some() {
        return (key.to_owned(), NAMESPACE.to_owned(), true);
    }
    let mut parts = key.split(':');
    let namespace = parts.next().unwrap_or_default().to_owned();
    (parts.collect::<Vec<_>>().join("."), namespace, true)
}

/// looksLikeObjectPath with `:` and `.`: no space, comma, `?`, `!` or `;`, or none before the
/// first dot.
fn looks_like_object_path(key: &str) -> bool {
    let natural = |text: &str| text.contains([' ', ',', '?', '!', ';']);
    if !natural(key) {
        return true;
    }
    matches!(key.find('.'), Some(at) if at > 0 && !natural(&key[..at]))
}

/// `!!value` for JSON.
fn json_truthy(value: Option<&Json>) -> bool {
    match value {
        None | Some(Json::Null) | Some(Json::Bool(false)) => false,
        Some(Json::String(s)) => !s.is_empty(),
        Some(Json::Number(n)) => n.as_f64().is_some_and(|n| n != 0.0 && !n.is_nan()),
        Some(_) => true,
    }
}

/// getPath on a key split at dots (`###` stands for a dot inside one part).
fn path<'a>(root: &'a Json, key: &str) -> Option<&'a Json> {
    let parts: Vec<String> = key.split('.').map(|p| p.replace("###", ".")).collect();
    let mut object = root;
    for part in &parts[..parts.len() - 1] {
        match object {
            Json::Object(map) => object = map.get(part)?,
            _ => return None,
        }
        if !json_truthy(Some(object)) || object.is_string() {
            return None;
        }
    }
    match object {
        Json::Object(map) => map.get(&parts[parts.len() - 1]),
        _ => None,
    }
}

/// i18next's deepFind: the key as it is, else its dot-separated parts, joining parts when a joined
/// name is what the object holds.
fn deep_find<'a>(root: &'a Json, key: &str) -> Option<&'a Json> {
    let Json::Object(map) = root else { return None };
    if let Some(value) = map.get(key)
        && json_truthy(Some(value))
    {
        return Some(value);
    }
    let tokens: Vec<&str> = key.split('.').collect();
    let mut current = Some(root);
    let mut i = 0;
    while i < tokens.len() {
        let Some(Json::Object(object)) = current else { return None };
        let mut next = None;
        let mut path = String::new();
        for j in i..tokens.len() {
            if j != i {
                path.push('.');
            }
            path.push_str(tokens[j]);
            next = object.get(&path);
            if let Some(found) = next {
                if (found.is_string() || found.is_number() || found.is_boolean()) && j < tokens.len() - 1 {
                    continue;
                }
                i = j + 1;
                break;
            }
        }
        current = Some(next?);
    }
    current
}

#[cfg(test)]
mod tests {
    use super::*;

    fn catalog(language: &str, own: &str, en: &str) -> Catalog {
        let mut catalog = Catalog::new(language);
        catalog.add_bundle("en", en).unwrap();
        if language != "en" {
            catalog.add_bundle(language, own).unwrap();
        }
        catalog
    }

    #[test]
    fn plural_forms_and_fallback() {
        let c = catalog(
            "ru",
            r#"{"a":{"song_one":"{{count}} песня","song_few":"{{count}} песни","song_many":"{{count}} песен"}}"#,
            r#"{"a":{"song_one":"{{count}} song","song_other":"{{count}} songs","only":"English"}}"#,
        );
        assert_eq!(c.t("a.song", &Options::new().count(1.0)), "1 песня");
        assert_eq!(c.t("a.song", &Options::new().count(3.0)), "3 песни");
        assert_eq!(c.t("a.song", &Options::new().count(5.0)), "5 песен");
        // 1.5 is "other" in Russian, which ru.json lacks: the English "other" form.
        assert_eq!(c.t("a.song", &Options::new().count(1.5)), "1.5 songs");
        assert_eq!(c.t("a.only", &Options::new()), "English");
        assert_eq!(c.t("a.missing", &Options::new()), "a.missing");
    }

    #[test]
    fn interpolation_and_nesting() {
        let c = catalog(
            "en",
            "",
            r#"{"c":{"song_one":"song","song_other":"songs","hi":"Hi {{name}}{{missing}}"},"x":"{{count}} selected $t(c.song, {\"count\":{{count}}})"}"#,
        );
        assert_eq!(c.t("x", &Options::new().count(2.0)), "2 selected songs");
        assert_eq!(c.t("x", &Options::new().count(1.0)), "1 selected song");
        assert_eq!(c.t("c.hi", &Options::new().text("name", "$&")), "Hi $&{{missing}}");
        assert_eq!(c.t("c.hi", &Options::new().with("missing", Value::Unset)), "Hi {{name}}");
    }
}
