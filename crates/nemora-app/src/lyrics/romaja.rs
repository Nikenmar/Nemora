//! Korean Hangul romanization table ported from `romaja` 0.2.9 and
//! `apps/desktop/src/platform/core/lyrics/convertToRomaja.ts`.
//!
//! Covers all 11,172 precomposed Hangul syllables (`U+AC00..=U+D7A3`) and every
//! sound-change transition across `(jongseong, choseong)` pairs, keeping `romaja` 0.2.9's
//! exact lookup table and quirks (such as throwing on non-syllable Hangul jamo blocks,
//! `ㅚ -> "woe"`, and the exact set of Conjoining Jamo assimilation keys that match).

use thiserror::Error;

use crate::net::similarity::is_js_whitespace;

const S_BASE: u32 = 0xAC00;
const S_COUNT: u32 = 11_172;
const L_BASE: u32 = 0x1100;
const T_BASE: u32 = 0x11A7;
const N_COUNT: u32 = 21 * 28;
const T_COUNT: u32 = 28;

// Conjoining Jamo code points that actually fire as assimilation keys in `romaja` 0.2.9's
// `src/jamo.js` (entries written as Compatibility Jamo literals never match decomposed
// Conjoining Jamo values).
const CHOSEONG_G: u32 = 0x1100; // ᄀ
const CHOSEONG_N: u32 = 0x1102; // ᄂ
const CHOSEONG_R: u32 = 0x1105; // ᄅ
const CHOSEONG_M: u32 = 0x1106; // ᄆ
const CHOSEONG_IEUNG: u32 = 0x110B; // ᄋ

const JONGSEONG_N: u32 = 0x11AB; // ᆫ
const JONGSEONG_R: u32 = 0x11AF; // ᆯ
const JONGSEONG_B: u32 = 0x11B8; // ᆸ
const JONGSEONG_NG: u32 = 0x11BC; // ᆼ

const JUNGSEONG_ROMAN: [&str; 21] = [
    "a", "ae", "ya", "yae", "eo", "e", "yeo", "ye", "o", "wa", "wae", "woe", "yo", "u", "wo", "we", "wi", "yu", "eu",
    "ui", "i",
];

/// Error returned when `romanize_hangul` encounters a Hangul-block character that is not a
/// precomposed Hangul syllable (`U+AC00..=U+D7A3`), matching `romaja` 0.2.9's `computeSIndex`.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
#[error("Not a Hangul syllable: {ch}")]
pub struct RomajaError {
    pub ch: char,
}

/// Returns whether `c` belongs to any of the five Hangul Unicode blocks checked by `romaja`'s
/// `isHangul` and `hangulPattern`.
pub fn is_hangul(c: char) -> bool {
    let cp = c as u32;
    matches!(cp, 0xAC00..=0xD7AF | 0x1100..=0x11FF | 0x3130..=0x318F | 0xA960..=0xA97F | 0xD7B0..=0xD7FF)
}

/// Returns whether `text` contains any character matched by [`is_hangul`]
/// (`hasConvertibleCharacter` in `convertToRomaja.ts`).
pub fn has_convertible_character(text: &str) -> bool {
    text.chars().any(is_hangul)
}

/// The share of Hangul in `text`, spaces not counted (`getPrecentageKR` in `common/parseLyrics.ts`).
pub fn korean_percentage(text: &str) -> f64 {
    let letters = || text.chars().filter(|&c| c != ' ');
    let total: usize = letters().map(char::len_utf16).sum();
    if total == 0 { 0.0 } else { letters().filter(|&c| is_hangul(c)).count() as f64 / total as f64 }
}

struct DecomposedSyllable {
    l_idx: usize,
    v_idx: usize,
    t_idx: usize,
    l_cp: u32,
    t_cp: Option<u32>,
}

fn decompose_syllable(ch: char) -> Result<DecomposedSyllable, RomajaError> {
    let cp = ch as u32;
    if !(S_BASE..S_BASE + S_COUNT).contains(&cp) {
        return Err(RomajaError { ch });
    }
    let s_index = cp - S_BASE;
    let l_idx = (s_index / N_COUNT) as usize;
    let v_idx = ((s_index % N_COUNT) / T_COUNT) as usize;
    let t_idx = (s_index % T_COUNT) as usize;
    Ok(DecomposedSyllable {
        l_idx,
        v_idx,
        t_idx,
        l_cp: L_BASE + l_idx as u32,
        t_cp: if t_idx > 0 { Some(T_BASE + t_idx as u32) } else { None },
    })
}

fn romanize_choseong(l_idx: usize, consonant_prev: Option<u32>) -> &'static str {
    match l_idx {
        0 => "g",
        1 => "kk",
        2 => match consonant_prev {
            Some(JONGSEONG_R) => "l",
            _ => "n",
        },
        3 => "d",
        4 => "tt",
        5 => match consonant_prev {
            Some(JONGSEONG_N | JONGSEONG_R) => "l",
            Some(JONGSEONG_B | JONGSEONG_NG) => "n",
            _ => "r",
        },
        6 => "m",
        7 => "b",
        8 => "pp",
        9 => "s",
        10 => "ss",
        11 => "",
        12 => "j",
        13 => "jj",
        14 => "ch",
        15 => "k",
        16 => "t",
        17 => "p",
        18 => "h",
        _ => unreachable!("choseong index out of range"),
    }
}

fn is_nasal_assimilator(next: Option<u32>) -> bool {
    matches!(next, Some(CHOSEONG_N | CHOSEONG_M | CHOSEONG_IEUNG))
}

fn romanize_jongseong(t_idx: usize, vowel_next: bool, consonant_next: Option<u32>) -> &'static str {
    // `romaja` 0.2.9 checks `vowelNext` before `consonantNext`. When a jongseong entry omits
    // `vowelNext`, a following silent `ᄋ` (`0x110B`) falls through to `nasalAssimilators`,
    // which intentionally includes `0x110B`.
    match t_idx {
        0 => "",
        1 => {
            if vowel_next {
                "g"
            } else if consonant_next == Some(CHOSEONG_R) || is_nasal_assimilator(consonant_next) {
                "ng"
            } else {
                "k"
            }
        }
        2 => {
            if is_nasal_assimilator(consonant_next) {
                "ng"
            } else {
                "kk"
            }
        }
        3 => {
            if is_nasal_assimilator(consonant_next) {
                "ng"
            } else {
                "k"
            }
        }
        4 => match consonant_next {
            Some(CHOSEONG_R) => "l",
            Some(CHOSEONG_G) | None => "n",
            _ => "n",
        },
        5 | 6 => "n",
        7 => {
            if vowel_next {
                "d"
            } else if is_nasal_assimilator(consonant_next) {
                "n"
            } else {
                "t"
            }
        }
        8 => {
            if vowel_next {
                "r"
            } else {
                "l"
            }
        }
        9 => {
            if vowel_next {
                "lg"
            } else if is_nasal_assimilator(consonant_next) {
                "ng"
            } else {
                "r"
            }
        }
        10 => "lm",
        11 => {
            if is_nasal_assimilator(consonant_next) {
                "m"
            } else {
                "lb"
            }
        }
        12 => "ls",
        13 => "lt",
        14 => {
            if is_nasal_assimilator(consonant_next) {
                "m"
            } else {
                "lp"
            }
        }
        15 => "lh",
        16 => "m",
        17 => {
            if vowel_next {
                "b"
            } else if consonant_next == Some(CHOSEONG_R) || is_nasal_assimilator(consonant_next) {
                "m"
            } else {
                "p"
            }
        }
        18 => {
            if is_nasal_assimilator(consonant_next) {
                "m"
            } else {
                "bs"
            }
        }
        19 => {
            if vowel_next {
                "s"
            } else if is_nasal_assimilator(consonant_next) {
                "n"
            } else {
                "t"
            }
        }
        20 => {
            if is_nasal_assimilator(consonant_next) {
                "n"
            } else {
                "ss"
            }
        }
        21 => {
            if vowel_next {
                "ng-"
            } else {
                "ng"
            }
        }
        22 => {
            if vowel_next {
                "j"
            } else if is_nasal_assimilator(consonant_next) {
                "n"
            } else {
                "t"
            }
        }
        23 => {
            if vowel_next {
                "ch"
            } else if is_nasal_assimilator(consonant_next) {
                "n"
            } else {
                "t"
            }
        }
        24 => {
            if is_nasal_assimilator(consonant_next) {
                "ng"
            } else {
                "k"
            }
        }
        25 => {
            if is_nasal_assimilator(consonant_next) {
                "n"
            } else {
                "t"
            }
        }
        26 => {
            if is_nasal_assimilator(consonant_next) {
                "m"
            } else {
                "p"
            }
        }
        27 => {
            if vowel_next {
                "h"
            } else {
                "t"
            }
        }
        _ => unreachable!("jongseong index out of range"),
    }
}

fn romanize_word(word: &str) -> Result<String, RomajaError> {
    let syllables: Vec<DecomposedSyllable> = word.chars().map(decompose_syllable).collect::<Result<_, _>>()?;

    let mut out = String::with_capacity(syllables.len() * 4);
    for (idx, syl) in syllables.iter().enumerate() {
        let next = syllables.get(idx + 1).map(|s| s.l_cp);
        let vowel_next = next == Some(CHOSEONG_IEUNG);
        let consonant_prev = if idx > 0 { syllables[idx - 1].t_cp } else { None };

        out.push_str(romanize_choseong(syl.l_idx, consonant_prev));
        out.push_str(JUNGSEONG_ROMAN[syl.v_idx]);
        if syl.t_idx > 0 {
            out.push_str(romanize_jongseong(syl.t_idx, vowel_next, next));
        }
    }

    let collapsed = out.replacen("--", "-", 1);
    Ok(collapsed.strip_suffix('-').unwrap_or(&collapsed).to_owned())
}

/// Replaces every Hangul run in `text` with its Revised Romanization according to `romaja` 0.2.9.
///
/// Fails with [`RomajaError`] if any Hangul-block character outside `U+AC00..=U+D7A3` appears.
pub fn romanize_hangul(text: &str) -> Result<String, RomajaError> {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.char_indices().peekable();

    while let Some((start, ch)) = chars.next() {
        if is_hangul(ch) {
            let mut end = start + ch.len_utf8();
            while let Some(&(next_idx, next_ch)) = chars.peek() {
                if is_hangul(next_ch) {
                    end = next_idx + next_ch.len_utf8();
                    chars.next();
                } else {
                    break;
                }
            }
            out.push_str(&romanize_word(&text[start..end])?);
        } else {
            out.push(ch);
        }
    }

    Ok(out)
}

/// Converts a single lyric line to Romaja and trims JavaScript whitespace (`convertText` in
/// `convertToRomaja.ts`).
pub fn convert_text(text: &str) -> Result<String, RomajaError> {
    let romanized = romanize_hangul(text)?;
    Ok(romanized.trim_matches(is_js_whitespace).to_owned())
}
