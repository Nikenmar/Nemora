//! JSON as JavaScript reads and writes it: `JSON.parse` and `JSON.stringify`.
//!
//! The web view keeps its state as the text `JSON.stringify` makes, and the native build writes the
//! same text, so it parses and writes JSON the way JavaScript does rather than the way serde_json
//! does:
//!
//! - an object keeps its keys in JavaScript's order: array-index keys (`"0"`, `"10"`) first in
//!   numeric order, then the others in the order they were added. A repeated key keeps the place of
//!   its first appearance and the value of its last;
//! - a number is a double, written as `String(n)` writes it (`1`, `1e+21`, `1e-7`, `0` for `-0`);
//!   a number too large for a double becomes infinite and is written `null`;
//! - a string escapes only `"`, `\` and the control characters, as `JSON.stringify` does.
//!
//! One limit: a `\uD800`-style escape of a lone surrogate, which JavaScript keeps in its UTF-16
//! strings, has no place in a Rust string and is a parse error.

use thiserror::Error;

/// A JSON value as JavaScript holds it.
#[derive(Debug, Clone, PartialEq)]
pub enum Json {
    /// A property that is there with the value `undefined` (`{ ...a, key: a.missing }`): it keeps its
    /// place among the keys, and `JSON.stringify` leaves it out of an object and writes it `null` in
    /// an array. Parsing never gives it.
    Undefined,
    Null,
    Bool(bool),
    Number(f64),
    String(String),
    Array(Vec<Json>),
    Object(Object),
}

/// The keys and values of a JavaScript object.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Object {
    /// In the order the keys were added; [`Object::iter`] puts array-index keys first.
    entries: Vec<(String, Json)>,
}

#[derive(Debug, Clone, PartialEq, Eq, Error)]
#[error("JSON at byte {at}: {message}")]
pub struct ParseError {
    pub at: usize,
    pub message: &'static str,
}

/// Deeper nesting than this is refused rather than risking the stack. The view's state is four
/// levels deep.
const MAX_DEPTH: usize = 512;

impl Object {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn get(&self, key: &str) -> Option<&Json> {
        self.entries.iter().find(|(k, _)| k == key).map(|(_, v)| v)
    }

    pub fn get_mut(&mut self, key: &str) -> Option<&mut Json> {
        self.entries.iter_mut().find(|(k, _)| k == key).map(|(_, v)| v)
    }

    pub fn contains_key(&self, key: &str) -> bool {
        self.get(key).is_some()
    }

    /// `object[key] = value`: a key it already has keeps its place.
    pub fn insert(&mut self, key: impl Into<String>, value: Json) {
        let key = key.into();
        match self.get_mut(&key) {
            Some(slot) => *slot = value,
            None => self.entries.push((key, value)),
        }
    }

    /// `delete object[key]`.
    pub fn remove(&mut self, key: &str) -> Option<Json> {
        let at = self.entries.iter().position(|(k, _)| k == key)?;
        Some(self.entries.remove(at).1)
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// The keys and values in JavaScript's order: array-index keys ascending, then the rest in the
    /// order they were added.
    pub fn iter(&self) -> impl Iterator<Item = (&str, &Json)> {
        let mut indexed: Vec<(u32, &(String, Json))> =
            self.entries.iter().filter_map(|entry| array_index(&entry.0).map(|i| (i, entry))).collect();
        indexed.sort_by_key(|(i, _)| *i);
        let named = self.entries.iter().filter(|entry| array_index(&entry.0).is_none());
        indexed.into_iter().map(|(_, entry)| entry).chain(named).map(|(k, v)| (k.as_str(), v))
    }
}

impl FromIterator<(String, Json)> for Object {
    fn from_iter<I: IntoIterator<Item = (String, Json)>>(iter: I) -> Self {
        let mut object = Object::new();
        for (key, value) in iter {
            object.insert(key, value);
        }
        object
    }
}

/// The key as an array index, if JavaScript takes it for one: the canonical decimal form of an
/// integer below 2^32 - 1.
fn array_index(key: &str) -> Option<u32> {
    if key.is_empty() || key.len() > 10 || !key.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    if key.len() > 1 && key.starts_with('0') {
        return None;
    }
    let value: u64 = key.parse().ok()?;
    (value < u64::from(u32::MAX)).then_some(value as u32)
}

impl Json {
    pub fn as_object(&self) -> Option<&Object> {
        match self {
            Json::Object(object) => Some(object),
            _ => None,
        }
    }

    pub fn as_object_mut(&mut self) -> Option<&mut Object> {
        match self {
            Json::Object(object) => Some(object),
            _ => None,
        }
    }

    pub fn as_str(&self) -> Option<&str> {
        match self {
            Json::String(text) => Some(text),
            _ => None,
        }
    }

    pub fn as_f64(&self) -> Option<f64> {
        match self {
            Json::Number(n) => Some(*n),
            _ => None,
        }
    }

    pub fn as_bool(&self) -> Option<bool> {
        match self {
            Json::Bool(b) => Some(*b),
            _ => None,
        }
    }

    pub fn as_array(&self) -> Option<&[Json]> {
        match self {
            Json::Array(items) => Some(items),
            _ => None,
        }
    }

    /// The value at `key` when this is an object.
    pub fn get(&self, key: &str) -> Option<&Json> {
        self.as_object()?.get(key)
    }

    /// JavaScript's truthiness: `undefined`, `null`, `false`, `0`, `-0`, `NaN` and `""` are false.
    pub fn is_truthy(&self) -> bool {
        match self {
            Json::Undefined | Json::Null => false,
            Json::Bool(b) => *b,
            Json::Number(n) => *n != 0.0 && !n.is_nan(),
            Json::String(text) => !text.is_empty(),
            Json::Array(_) | Json::Object(_) => true,
        }
    }

    /// `null` or `undefined`, which `??` replaces.
    pub fn is_nullish(&self) -> bool {
        matches!(self, Json::Undefined | Json::Null)
    }

    /// `JSON.stringify(value)`. A bare `undefined`, for which `JSON.stringify` returns no text,
    /// writes `undefined`.
    pub fn stringify(&self) -> String {
        let mut out = String::new();
        self.write(&mut out);
        out
    }

    fn write(&self, out: &mut String) {
        match self {
            Json::Undefined => out.push_str("undefined"),
            Json::Null => out.push_str("null"),
            Json::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
            Json::Number(n) if n.is_finite() => out.push_str(&number_to_string(*n)),
            Json::Number(_) => out.push_str("null"),
            Json::String(text) => quote(text, out),
            Json::Array(items) => {
                out.push('[');
                for (i, item) in items.iter().enumerate() {
                    if i > 0 {
                        out.push(',');
                    }
                    match item {
                        Json::Undefined => out.push_str("null"),
                        item => item.write(out),
                    }
                }
                out.push(']');
            }
            Json::Object(object) => {
                out.push('{');
                let present = object.iter().filter(|(_, value)| !matches!(value, Json::Undefined));
                for (i, (key, value)) in present.enumerate() {
                    if i > 0 {
                        out.push(',');
                    }
                    quote(key, out);
                    out.push(':');
                    value.write(out);
                }
                out.push('}');
            }
        }
    }
}

/// `String(n)` for a finite number.
pub fn number_to_string(n: f64) -> String {
    if n == 0.0 {
        return "0".to_owned();
    }
    let magnitude = n.abs();
    if (1e-6..1e21).contains(&magnitude) {
        // Rust writes the shortest digits that read back as the same double, as JavaScript does.
        return format!("{n}");
    }
    // Exponent form: Rust writes "1.5e-7" and "1e21", JavaScript "1.5e-7" and "1e+21".
    let text = format!("{n:e}");
    match text.split_once('e') {
        Some((mantissa, exponent)) if !exponent.starts_with('-') => format!("{mantissa}e+{exponent}"),
        _ => text,
    }
}

/// `JSON.stringify` of a string.
fn quote(text: &str, out: &mut String) {
    out.push('"');
    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\u{8}' => out.push_str("\\b"),
            '\t' => out.push_str("\\t"),
            '\n' => out.push_str("\\n"),
            '\u{c}' => out.push_str("\\f"),
            '\r' => out.push_str("\\r"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
}

/// `JSON.parse(text)`.
pub fn parse(text: &str) -> Result<Json, ParseError> {
    let mut parser = Parser { bytes: text.as_bytes(), text, at: 0 };
    parser.space();
    let value = parser.value(0)?;
    parser.space();
    if parser.at < parser.bytes.len() {
        return Err(parser.error("text after the value"));
    }
    Ok(value)
}

struct Parser<'a> {
    bytes: &'a [u8],
    text: &'a str,
    at: usize,
}

impl Parser<'_> {
    fn error(&self, message: &'static str) -> ParseError {
        ParseError { at: self.at, message }
    }

    fn peek(&self) -> Option<u8> {
        self.bytes.get(self.at).copied()
    }

    /// JSON's white space: space, tab, line feed and carriage return only.
    fn space(&mut self) {
        while matches!(self.peek(), Some(b' ' | b'\t' | b'\n' | b'\r')) {
            self.at += 1;
        }
    }

    fn expect(&mut self, byte: u8, message: &'static str) -> Result<(), ParseError> {
        if self.peek() == Some(byte) {
            self.at += 1;
            Ok(())
        } else {
            Err(self.error(message))
        }
    }

    fn value(&mut self, depth: usize) -> Result<Json, ParseError> {
        if depth > MAX_DEPTH {
            return Err(self.error("nested too deeply"));
        }
        match self.peek() {
            Some(b'{') => self.object(depth),
            Some(b'[') => self.array(depth),
            Some(b'"') => self.string().map(Json::String),
            Some(b't') => self.word("true", Json::Bool(true)),
            Some(b'f') => self.word("false", Json::Bool(false)),
            Some(b'n') => self.word("null", Json::Null),
            Some(b'-' | b'0'..=b'9') => self.number(),
            _ => Err(self.error("expected a value")),
        }
    }

    fn word(&mut self, word: &'static str, value: Json) -> Result<Json, ParseError> {
        if self.bytes[self.at..].starts_with(word.as_bytes()) {
            self.at += word.len();
            Ok(value)
        } else {
            Err(self.error("expected a value"))
        }
    }

    fn object(&mut self, depth: usize) -> Result<Json, ParseError> {
        self.at += 1;
        let mut object = Object::new();
        self.space();
        if self.peek() == Some(b'}') {
            self.at += 1;
            return Ok(Json::Object(object));
        }
        loop {
            self.space();
            if self.peek() != Some(b'"') {
                return Err(self.error("expected a key"));
            }
            let key = self.string()?;
            self.space();
            self.expect(b':', "expected ':'")?;
            self.space();
            let value = self.value(depth + 1)?;
            object.insert(key, value);
            self.space();
            match self.peek() {
                Some(b',') => self.at += 1,
                Some(b'}') => {
                    self.at += 1;
                    return Ok(Json::Object(object));
                }
                _ => return Err(self.error("expected ',' or '}'")),
            }
        }
    }

    fn array(&mut self, depth: usize) -> Result<Json, ParseError> {
        self.at += 1;
        let mut items = Vec::new();
        self.space();
        if self.peek() == Some(b']') {
            self.at += 1;
            return Ok(Json::Array(items));
        }
        loop {
            self.space();
            items.push(self.value(depth + 1)?);
            self.space();
            match self.peek() {
                Some(b',') => self.at += 1,
                Some(b']') => {
                    self.at += 1;
                    return Ok(Json::Array(items));
                }
                _ => return Err(self.error("expected ',' or ']'")),
            }
        }
    }

    fn number(&mut self) -> Result<Json, ParseError> {
        let start = self.at;
        if self.peek() == Some(b'-') {
            self.at += 1;
        }
        match self.peek() {
            Some(b'0') => self.at += 1,
            Some(b'1'..=b'9') => self.digits(),
            _ => return Err(self.error("expected a digit")),
        }
        if self.peek() == Some(b'.') {
            self.at += 1;
            if !matches!(self.peek(), Some(b'0'..=b'9')) {
                return Err(self.error("expected a digit after '.'"));
            }
            self.digits();
        }
        if matches!(self.peek(), Some(b'e' | b'E')) {
            self.at += 1;
            if matches!(self.peek(), Some(b'+' | b'-')) {
                self.at += 1;
            }
            if !matches!(self.peek(), Some(b'0'..=b'9')) {
                return Err(self.error("expected a digit in the exponent"));
            }
            self.digits();
        }
        // Rust's parse rounds correctly, as JavaScript does; out of range it gives an infinity or 0.
        let value: f64 = self.text[start..self.at].parse().map_err(|_| self.error("bad number"))?;
        Ok(Json::Number(value))
    }

    fn digits(&mut self) {
        while matches!(self.peek(), Some(b'0'..=b'9')) {
            self.at += 1;
        }
    }

    fn string(&mut self) -> Result<String, ParseError> {
        self.at += 1;
        let mut out = String::new();
        loop {
            let run_start = self.at;
            while let Some(b) = self.peek() {
                if b == b'"' || b == b'\\' || b < 0x20 {
                    break;
                }
                self.at += 1;
            }
            out.push_str(&self.text[run_start..self.at]);
            match self.peek() {
                Some(b'"') => {
                    self.at += 1;
                    return Ok(out);
                }
                Some(b'\\') => {
                    self.at += 1;
                    let escaped = self.peek().ok_or_else(|| self.error("unfinished escape"))?;
                    self.at += 1;
                    match escaped {
                        b'"' => out.push('"'),
                        b'\\' => out.push('\\'),
                        b'/' => out.push('/'),
                        b'b' => out.push('\u{8}'),
                        b'f' => out.push('\u{c}'),
                        b'n' => out.push('\n'),
                        b'r' => out.push('\r'),
                        b't' => out.push('\t'),
                        b'u' => out.push(self.unicode_escape()?),
                        _ => return Err(self.error("unknown escape")),
                    }
                }
                Some(_) => return Err(self.error("control character in a string")),
                None => return Err(self.error("unfinished string")),
            }
        }
    }

    /// The four hex digits after `\u`, and the low half after it when they are a high surrogate.
    fn unicode_escape(&mut self) -> Result<char, ParseError> {
        let unit = self.hex4()?;
        if (0xD800..0xDC00).contains(&unit) {
            if self.bytes[self.at..].starts_with(b"\\u") {
                self.at += 2;
                let low = self.hex4()?;
                if (0xDC00..0xE000).contains(&low) {
                    let code = 0x10000 + ((unit - 0xD800) << 10) + (low - 0xDC00);
                    return char::from_u32(code).ok_or_else(|| self.error("bad surrogate pair"));
                }
            }
            return Err(self.error("lone surrogate"));
        }
        char::from_u32(unit).ok_or_else(|| self.error("lone surrogate"))
    }

    fn hex4(&mut self) -> Result<u32, ParseError> {
        let digits = self.text.get(self.at..self.at + 4).ok_or_else(|| self.error("short \\u escape"))?;
        if !digits.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(self.error("bad \\u escape"));
        }
        self.at += 4;
        Ok(u32::from_str_radix(digits, 16).expect("four hex digits"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn index_keys_come_first_and_a_repeated_key_keeps_its_place() {
        let value = parse(r#"{"b":1,"10":2,"a":3,"2":4,"01":5,"b":6}"#).unwrap();
        assert_eq!(value.stringify(), r#"{"2":4,"10":2,"b":6,"a":3,"01":5}"#);
    }

    #[test]
    fn numbers_are_written_as_javascript_writes_them() {
        for (text, written) in [("1.0", "1"), ("-0", "0"), ("1e21", "1e+21"), ("1e-7", "1e-7"), ("1e400", "null")] {
            assert_eq!(parse(text).unwrap().stringify(), written, "{text}");
        }
    }

    #[test]
    fn undefined_keeps_its_place_and_is_left_out() {
        let mut object = Object::new();
        object.insert("a", Json::Undefined);
        object.insert("b", Json::Number(1.0));
        assert_eq!(Json::Object(object.clone()).stringify(), r#"{"b":1}"#);
        object.insert("a", Json::Number(2.0));
        assert_eq!(Json::Object(object).stringify(), r#"{"a":2,"b":1}"#);
        assert_eq!(Json::Array(vec![Json::Undefined]).stringify(), "[null]");
    }

    #[test]
    fn a_lone_surrogate_is_refused() {
        assert!(parse(r#""\ud800""#).is_err());
        assert_eq!(parse(r#""😀""#).unwrap(), Json::String("😀".to_owned()));
    }
}
