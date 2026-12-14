//! The few JavaScript behaviours i18next leans on, done as JavaScript does them: `trim`, `String(n)`,
//! the non-greedy `{{(.+?)}}` and `\$t\((.+?)\)` searches, and `String.prototype.replace` with a
//! string pattern.

/// JavaScript's line terminators: `.` in a regular expression stops at them.
fn is_line_terminator(c: char) -> bool {
    matches!(c, '\n' | '\r' | '\u{2028}' | '\u{2029}')
}

/// JavaScript's `\s`: its white space and line terminators.
pub fn is_js_space(c: char) -> bool {
    matches!(
        c,
        '\t' | '\u{b}' | '\u{c}' | ' ' | '\u{a0}' | '\u{feff}' | '\u{1680}' | '\u{2000}'
            ..='\u{200a}' | '\u{202f}' | '\u{205f}' | '\u{3000}'
    ) || is_line_terminator(c)
}

/// `String.prototype.trim`.
pub fn trim(text: &str) -> &str {
    text.trim_matches(is_js_space)
}

/// `String(n)` for a number.
pub fn number_to_string(n: f64) -> String {
    if n.is_nan() {
        return "NaN".to_owned();
    }
    if n.is_infinite() {
        return if n > 0.0 { "Infinity" } else { "-Infinity" }.to_owned();
    }
    if n == 0.0 {
        return "0".to_owned();
    }
    let magnitude = n.abs();
    if (1e-6..1e21).contains(&magnitude) {
        return format!("{n}");
    }
    // Exponent form: Rust writes "1.5e-7" and "1e21", JavaScript "1.5e-7" and "1e+21".
    let text = format!("{n:e}");
    match text.split_once('e') {
        Some((mantissa, exponent)) if !exponent.starts_with('-') => format!("{mantissa}e+{exponent}"),
        _ => text,
    }
}

/// A match of a non-greedy `<open>(.+?)<close>` search: the byte range of the whole match and of
/// the captured text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Found {
    pub start: usize,
    pub end: usize,
    pub inner_start: usize,
    pub inner_end: usize,
}

/// The first match of `<open>(.+?)<close>` at or after byte `from`, as a global regular expression
/// with `lastIndex = from` finds it: the leftmost start, then the shortest non-empty capture with no
/// line terminator in it.
pub fn find_delimited(text: &str, from: usize, open: &str, close: &str) -> Option<Found> {
    let mut search = from;
    while search <= text.len() {
        if !text.is_char_boundary(search) {
            search += 1;
            continue;
        }
        let start = search + text[search..].find(open)?;
        let inner_start = start + open.len();
        let mut chars = text[inner_start..].char_indices();
        // The capture takes at least one character, and never a line terminator.
        if let Some((_, first)) = chars.next()
            && !is_line_terminator(first)
        {
            let mut at = inner_start + first.len_utf8();
            loop {
                if text[at..].starts_with(close) {
                    return Some(Found { start, end: at + close.len(), inner_start, inner_end: at });
                }
                match text[at..].chars().next() {
                    Some(c) if !is_line_terminator(c) => at += c.len_utf8(),
                    _ => break,
                }
            }
        }
        search = start + 1;
    }
    None
}

/// How many times a global `<open>(.+?)<close>` matches: `text.match(re)?.length`.
pub fn count_delimited(text: &str, open: &str, close: &str) -> usize {
    let mut count = 0;
    let mut from = 0;
    while let Some(found) = find_delimited(text, from, open, close) {
        count += 1;
        from = found.end;
    }
    count
}

/// `haystack.replace(pattern, replacement)` with a string pattern: the first occurrence only, and
/// the replacement's `$$`, `$&`, `` $` `` and `$'` expanded.
pub fn replace_first(haystack: &str, pattern: &str, replacement: &str) -> String {
    let Some(at) = haystack.find(pattern) else {
        return haystack.to_owned();
    };
    let mut out = String::with_capacity(haystack.len() + replacement.len());
    out.push_str(&haystack[..at]);
    let mut chars = replacement.chars().peekable();
    while let Some(c) = chars.next() {
        if c != '$' {
            out.push(c);
            continue;
        }
        match chars.peek() {
            Some('$') => {
                out.push('$');
                chars.next();
            }
            Some('&') => {
                out.push_str(pattern);
                chars.next();
            }
            Some('`') => {
                out.push_str(&haystack[..at]);
                chars.next();
            }
            Some('\'') => {
                out.push_str(&haystack[at + pattern.len()..]);
                chars.next();
            }
            _ => out.push('$'),
        }
    }
    out.push_str(&haystack[at + pattern.len()..]);
    out
}

/// `haystack.replace(pattern, literal)` with the replacement inserted as it is (i18next escapes its
/// `$` first for its interpolations).
pub fn replace_first_literal(haystack: &str, pattern: &str, literal: &str) -> String {
    match haystack.find(pattern) {
        Some(at) => format!("{}{literal}{}", &haystack[..at], &haystack[at + pattern.len()..]),
        None => haystack.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn non_greedy_search_as_javascript() {
        let found = find_delimited("a {{x}} {{y}}", 0, "{{", "}}").unwrap();
        assert_eq!((found.start, found.end), (2, 7));
        // `{{}}}`: the capture takes the first "}" and the match ends after the next two.
        let found = find_delimited("{{}}}", 0, "{{", "}}").unwrap();
        assert_eq!(&"{{}}}"[found.inner_start..found.inner_end], "}");
        assert_eq!(find_delimited("{{a\nb}}", 0, "{{", "}}"), None);
        assert_eq!(count_delimited("$t(a) $t(b, {\"c\": 1})", "$t(", ")"), 2);
    }

    #[test]
    fn replace_expands_dollar_patterns() {
        assert_eq!(replace_first("x-y-x", "x", "[$&]"), "[x]-y-x");
        assert_eq!(replace_first("ab", "b", "$`$'$$"), "aa$");
        assert_eq!(replace_first("ab", "b", "$1"), "a$1");
    }

    #[test]
    fn numbers_print_as_javascript() {
        assert_eq!(number_to_string(3.0), "3");
        assert_eq!(number_to_string(1.5), "1.5");
        assert_eq!(number_to_string(1e21), "1e+21");
        assert_eq!(number_to_string(1.5e-7), "1.5e-7");
        assert_eq!(number_to_string(-0.0), "0");
    }
}
