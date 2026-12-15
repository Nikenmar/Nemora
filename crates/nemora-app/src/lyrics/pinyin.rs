//! Chinese Pinyin conversion and script detection matching `pinyin-pro` 3.26.0,
//! `@neos21/detect-chinese` 0.0.2, and `apps/desktop/src/platform/core/lyrics/convertToPinyin.ts`.
//!
//! Data tables under `data/` are derived from MIT-licensed `pinyin-pro` 3.26.0 and
//! `@neos21/detect-chinese` 0.0.2 and parsed lazily on first use.

use std::collections::HashMap;
use std::sync::LazyLock;

use crate::net::similarity::is_js_whitespace;

const DICT1_DATA: &str = include_str!("data/pinyin_dict1.txt");
const PHRASES_DATA: &str = include_str!("data/pinyin_phrases.txt");
const DETECT_CHINESE_DATA: &str = include_str!("data/detect_chinese_ranges.txt");

const PROB_UNKNOWN: f64 = 1e-13;
const PROB_RULE: f64 = 1e-12;
const PROB_DICT: f64 = 2e-8;

const SPACING_FIXES: [(&str, &str); 8] =
    [("  ", " "), (" ,", ","), (" .", "."), (" ?", "?"), (" !", "!"), (" ;", ";"), (" )", ")"), ("( ", "(")];

/// Script classification returned by `@neos21/detect-chinese` (`detectChinese.detect(str).language`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DetectedChineseScript {
    /// Contains at least one Chinese-only Han character (`"cn"`).
    Cn,
    /// Contains no Chinese-only characters and at least one Japanese kana/kanji character (`"ja"`).
    Ja,
    /// Non-empty text with neither Chinese nor Japanese characters (`"OTHER"`).
    Other,
    /// Empty string (`"NONE"`).
    None,
}

impl DetectedChineseScript {
    /// Returns the exact string returned by `@neos21/detect-chinese`.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Cn => "cn",
            Self::Ja => "ja",
            Self::Other => "OTHER",
            Self::None => "NONE",
        }
    }
}

struct DetectRanges {
    hirakana: Vec<(u32, u32)>,
    japanese: Vec<(u32, u32)>,
    chinese: Vec<(u32, u32)>,
}

struct PinyinDicts {
    single: HashMap<char, &'static str>,
    phrases: HashMap<&'static str, (&'static str, f64)>,
}

static DETECT_RANGES: LazyLock<DetectRanges> = LazyLock::new(load_detect_ranges);
static PINYIN_DICTS: LazyLock<PinyinDicts> = LazyLock::new(load_pinyin_dicts);

fn parse_range_list(spec: &str) -> Vec<(u32, u32)> {
    let mut ranges = Vec::new();
    for item in spec.split(',') {
        let item = item.trim();
        if item.is_empty() {
            continue;
        }
        if let Some((start, end)) = item.split_once('-') {
            let lo = u32::from_str_radix(start, 16).expect("valid hex codepoint");
            let hi = u32::from_str_radix(end, 16).expect("valid hex codepoint");
            ranges.push((lo, hi));
        } else {
            let cp = u32::from_str_radix(item, 16).expect("valid hex codepoint");
            ranges.push((cp, cp));
        }
    }
    ranges
}

fn load_detect_ranges() -> DetectRanges {
    let mut hirakana = Vec::new();
    let mut japanese = Vec::new();
    let mut chinese = Vec::new();
    for line in DETECT_CHINESE_DATA.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if let Some(rest) = line.strip_prefix("HIRAKANA:") {
            hirakana = parse_range_list(rest);
        } else if let Some(rest) = line.strip_prefix("JAPANESE:") {
            japanese = parse_range_list(rest);
        } else if let Some(rest) = line.strip_prefix("CHINESE:") {
            chinese = parse_range_list(rest);
        }
    }
    DetectRanges { hirakana, japanese, chinese }
}

fn load_pinyin_dicts() -> PinyinDicts {
    let mut single = HashMap::with_capacity(22_000);
    for line in DICT1_DATA.lines() {
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let Some((reading, chars)) = line.split_once('\t') else {
            continue;
        };
        for ch in chars.chars() {
            single.insert(ch, reading);
        }
    }

    let mut phrases = HashMap::with_capacity(4_500);
    for line in PHRASES_DATA.lines() {
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let mut parts = line.split('\t');
        let (Some(phrase), Some(py), Some(kind)) = (parts.next(), parts.next(), parts.next()) else {
            continue;
        };
        let prob = match kind {
            "D" => PROB_DICT,
            "R" => PROB_RULE,
            _ => PROB_DICT,
        };
        phrases.insert(phrase, (py, prob));
    }

    PinyinDicts { single, phrases }
}

fn ranges_contain(ranges: &[(u32, u32)], cp: u32) -> bool {
    ranges
        .binary_search_by(|&(lo, hi)| {
            if cp < lo {
                std::cmp::Ordering::Greater
            } else if cp > hi {
                std::cmp::Ordering::Less
            } else {
                std::cmp::Ordering::Equal
            }
        })
        .is_ok()
}

/// Classifies `text` using the exact code-point tables and priority order of
/// `@neos21/detect-chinese` 0.0.2 (`cn` > `ja` > `OTHER` > `NONE`).
pub fn detect_chinese(text: &str) -> DetectedChineseScript {
    let ranges = &*DETECT_RANGES;
    let mut has_cn = false;
    let mut has_ja = false;
    let mut has_other = false;

    for ch in text.chars() {
        let cp = ch as u32;
        if ranges_contain(&ranges.hirakana, cp) || ranges_contain(&ranges.japanese, cp) {
            has_ja = true;
        } else if ranges_contain(&ranges.chinese, cp) {
            has_cn = true;
        } else {
            has_other = true;
        }
    }

    if has_cn {
        DetectedChineseScript::Cn
    } else if has_ja {
        DetectedChineseScript::Ja
    } else if has_other {
        DetectedChineseScript::Other
    } else {
        DetectedChineseScript::None
    }
}

/// Returns whether a single character changes when converted as a UTF-16 code unit by
/// `pinyin(str[i]) != str[i]` in `convertToPinyin.ts` and `parseLyrics.ts`.
pub(crate) fn is_single_utf16_unit_pinyin_convertible(ch: char) -> bool {
    // Astral characters split into two lone UTF-16 surrogates in `str[i]`, neither of which
    // has a dictionary entry or matches `々`/`了`.
    if ch.len_utf16() != 1 {
        return false;
    }
    ch == '々' || ch == '了' || PINYIN_DICTS.single.contains_key(&ch)
}

/// Returns whether `text` has any character convertible to Pinyin
/// (`hasConvertibleCharacter` in `convertToPinyin.ts`).
pub fn has_convertible_character(text: &str) -> bool {
    if text.is_empty() {
        return false;
    }
    if detect_chinese(text) == DetectedChineseScript::Cn {
        return true;
    }
    text.chars().any(is_single_utf16_unit_pinyin_convertible)
}

/// Computes `getPrecentageCN` from `apps/desktop/src/common/parseLyrics.ts`.
pub fn chinese_percentage(text: &str) -> f64 {
    if text.is_empty() {
        return 0.0;
    }
    if detect_chinese(text) == DetectedChineseScript::Cn {
        return 1.0;
    }
    let count = text.chars().filter(|&ch| is_single_utf16_unit_pinyin_convertible(ch)).count();
    let utf16_len = text.encode_utf16().count();
    count as f64 / utf16_len as f64
}

fn num_of_tone(py: &str) -> u8 {
    const TONE1: [&str; 9] = ["ā", "ō", "ē", "ī", "ū", "ǖ", "n\u{0304}", "m\u{0304}", "ê\u{0304}"];
    const TONE2: [&str; 9] = ["á", "ó", "é", "í", "ú", "ǘ", "ń", "ḿ", "ế"];
    const TONE3: [&str; 9] = ["ǎ", "ǒ", "ě", "ǐ", "ǔ", "ǚ", "ň", "m\u{030c}", "ê\u{030c}"];
    const TONE4: [&str; 9] = ["à", "ò", "è", "ì", "ù", "ǜ", "ǹ", "m\u{0300}", "ề"];

    if TONE1.iter().any(|p| py.contains(p)) {
        1
    } else if TONE2.iter().any(|p| py.contains(p)) {
        2
    } else if TONE3.iter().any(|p| py.contains(p)) {
        3
    } else if TONE4.iter().any(|p| py.contains(p)) {
        4
    } else {
        0
    }
}

fn process_special_pinyin(
    dicts: &PinyinDicts,
    cur: char,
    pre: Option<char>,
    next: Option<char>,
) -> Option<&'static str> {
    // 1. Reduplication mark `々`
    if cur == '々' {
        return Some(pre.and_then(|p| dicts.single.get(&p).copied()).unwrap_or("tóng"));
    }

    // 2. Sentence-initial or post-non-Han `了` -> `liǎo`
    if cur == '了' && pre.is_none_or(|p| !dicts.single.contains_key(&p)) {
        return Some("liǎo");
    }

    // 3. Tone sandhi for `一` and `不`
    if cur == '一' || cur == '不' {
        // Reduplicated `X一X` / `X不X` -> neutral tone (`yi` / `bu`)
        if pre == next
            && let Some(p) = pre
            && dicts.single.contains_key(&p)
        {
            return Some(if cur == '一' { "yi" } else { "bu" });
        }

        if let Some(n) = next {
            let ignored = match cur {
                '不' => matches!(n, '的' | '而' | '之' | '后' | '也' | '还' | '地'),
                '一' => matches!(n, '的' | '而' | '之' | '后' | '也' | '还' | '是'),
                _ => false,
            };
            if !ignored && let Some(&next_py) = dicts.single.get(&n) {
                let next_tone = num_of_tone(next_py);
                if cur == '不' && next_tone == 4 {
                    return Some("bú");
                }
                if cur == '一' {
                    if next_tone == 4 {
                        return Some("yí");
                    }
                    if matches!(next_tone, 1..=3) {
                        return Some("yì");
                    }
                }
            }
        }
    }

    dicts.single.get(&cur).copied()
}

struct PhraseMatch {
    index: usize,
    len: usize,
    pinyin: &'static str,
    probability: f64,
}

#[derive(Clone)]
struct DpState {
    probability: f64,
    decimal: i32,
    patterns: Vec<usize>,
    concat_pattern: Option<usize>,
}

fn check_decimal(state: &mut DpState) {
    if state.probability < 1e-300 {
        state.probability *= 1e300;
        state.decimal += 1;
    }
}

fn pick_max(a: Option<DpState>, b: DpState) -> DpState {
    let Some(a) = a else { return b };
    if a.decimal < b.decimal {
        a
    } else if a.decimal == b.decimal {
        if a.probability > b.probability { a } else { b }
    } else {
        b
    }
}

fn max_probability(matches: &[PhraseMatch], length: usize) -> Vec<usize> {
    let mut dp: Vec<Option<DpState>> = vec![None; length];
    let mut match_cursor = matches.len();

    for i in (0..length).rev() {
        let suffix_dp = if i + 1 >= length {
            DpState { probability: 1.0, decimal: 0, patterns: Vec::new(), concat_pattern: None }
        } else {
            dp[i + 1].clone().expect("suffix dp populated")
        };

        while match_cursor > 0 {
            let p_idx = match_cursor - 1;
            let m = &matches[p_idx];
            if m.index + m.len - 1 != i {
                break;
            }
            let start = m.index;
            let mut cur_dp = DpState {
                probability: m.probability * suffix_dp.probability,
                decimal: suffix_dp.decimal,
                patterns: suffix_dp.patterns.clone(),
                concat_pattern: Some(p_idx),
            };
            check_decimal(&mut cur_dp);
            dp[start] = Some(pick_max(dp[start].take(), cur_dp));
            match_cursor -= 1;
        }

        // Exact `pinyin-pro` 3.26.0 behavior: `iDP.decimal` is initialized to 0 rather than
        // `suffix_dp.decimal` before `checkDecimal`.
        let mut i_dp = DpState {
            probability: PROB_UNKNOWN * suffix_dp.probability,
            decimal: 0,
            patterns: suffix_dp.patterns,
            concat_pattern: None,
        };
        check_decimal(&mut i_dp);
        dp[i] = Some(pick_max(dp[i].take(), i_dp));

        if let Some(state) = dp[i].as_mut()
            && let Some(p_idx) = state.concat_pattern.take()
        {
            state.patterns.push(p_idx);
            if i + 1 < length {
                dp[i + 1] = None;
            }
        }
    }

    let mut chosen = dp[0].take().map(|s| s.patterns).unwrap_or_default();
    chosen.reverse();
    chosen
}

/// Converts `text` to Pinyin matching `pinyin(text, { nonZh: 'consecutive' })` in `pinyin-pro` 3.26.0.
pub fn pinyin_consecutive(text: &str) -> String {
    if text.is_empty() {
        return String::new();
    }

    let dicts = &*PINYIN_DICTS;
    let mut chars = Vec::new();
    let mut byte_starts = Vec::new();
    for (idx, ch) in text.char_indices() {
        byte_starts.push(idx);
        chars.push(ch);
    }
    byte_starts.push(text.len());

    // Emit phrase matches in the exact order of `AC::match`: ascending end index, descending length.
    let mut all_matches = Vec::new();
    for end_idx in 0..chars.len() {
        let max_len = (end_idx + 1).min(5);
        for len in (2..=max_len).rev() {
            let start_idx = end_idx + 1 - len;
            let slice = &text[byte_starts[start_idx]..byte_starts[end_idx + 1]];
            if let Some(&(py, prob)) = dicts.phrases.get(slice) {
                all_matches.push(PhraseMatch { index: start_idx, len, pinyin: py, probability: prob });
            }
        }
    }

    let chosen = max_probability(&all_matches, chars.len());
    let mut items: Vec<(String, bool)> = Vec::with_capacity(chars.len());
    let mut chosen_cursor = 0;
    let mut i = 0;
    while i < chars.len() {
        if let Some(&m_idx) = chosen.get(chosen_cursor)
            && all_matches[m_idx].index == i
        {
            let m = &all_matches[m_idx];
            for syllable in m.pinyin.split(' ') {
                items.push((syllable.to_owned(), true));
            }
            i += m.len;
            chosen_cursor += 1;
        } else {
            let ch = chars[i];
            let pre = if i > 0 { Some(chars[i - 1]) } else { None };
            let next = chars.get(i + 1).copied();
            match process_special_pinyin(dicts, ch, pre, next) {
                Some(py) => items.push((py.to_owned(), true)),
                None => items.push((ch.to_string(), false)),
            }
            i += 1;
        }
    }

    // Merge consecutive non-Han runs (`nonZh: 'consecutive'`).
    let mut merged: Vec<String> = Vec::with_capacity(items.len());
    let mut prev_was_non_zh = false;
    for (token, is_zh) in items {
        if !is_zh && prev_was_non_zh {
            if let Some(last) = merged.last_mut() {
                last.push_str(&token);
            }
        } else {
            merged.push(token);
            prev_was_non_zh = !is_zh;
        }
    }

    merged.join(" ")
}

/// Converts a single lyric line to Pinyin with `convertToPinyin.ts`'s punctuation spacing cleanup
/// and JavaScript whitespace trimming.
pub fn convert_text(text: &str) -> String {
    let mut out = pinyin_consecutive(text);
    for (from, to) in SPACING_FIXES {
        out = out.replace(from, to);
    }
    out.trim_matches(is_js_whitespace).to_owned()
}
