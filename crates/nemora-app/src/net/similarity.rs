//! Artist-name closest-match lookup replacing `didyoumean2` in `getArtistInfoFromNet.ts`.
//!
//! Matches `didyoumean2(input, list, { caseSensitive: false, matchPath: ['name'], returnType:
//! ReturnTypeEnums.FIRST_CLOSEST_MATCH })` with its defaults (`deburr: true`, `trimSpaces: true`,
//! `thresholdType: SIMILARITY`, `threshold: 0.4`), using `strsim::generic_levenshtein` over UTF-16
//! code units so astral characters (surrogate pairs) score identically to JavaScript.

/// Default similarity threshold of `didyoumean2` (`ThresholdTypeEnums.SIMILARITY`).
pub const SIMILARITY_THRESHOLD: f64 = 0.4;

/// ECMAScript `WhiteSpace` and `LineTerminator` characters matched by `String.prototype.trim()`
/// and `/\s+/gu`. Unlike Rust's `char::is_whitespace`, U+0085 (NEL) is NOT JavaScript whitespace.
pub(crate) fn is_js_whitespace(c: char) -> bool {
    matches!(
        c,
        '\u{0009}'
            | '\u{000A}'
            | '\u{000B}'
            | '\u{000C}'
            | '\u{000D}'
            | '\u{0020}'
            | '\u{00A0}'
            | '\u{1680}'
            | '\u{2000}'..='\u{200A}'
            | '\u{2028}'
            | '\u{2029}'
            | '\u{202F}'
            | '\u{205F}'
            | '\u{3000}'
            | '\u{FEFF}'
    )
}

/// `lodash.deburr` Latin-1 Supplement + Latin Extended-A mapping table.
fn deburr_latin(c: char) -> Option<&'static str> {
    Some(match c {
        // Latin-1 Supplement
        '\u{00C0}'..='\u{00C5}' => "A",
        '\u{00E0}'..='\u{00E5}' => "a",
        '\u{00C7}' => "C",
        '\u{00E7}' => "c",
        '\u{00D0}' => "D",
        '\u{00F0}' => "d",
        '\u{00C8}'..='\u{00CB}' => "E",
        '\u{00E8}'..='\u{00EB}' => "e",
        '\u{00CC}'..='\u{00CF}' => "I",
        '\u{00EC}'..='\u{00EF}' => "i",
        '\u{00D1}' => "N",
        '\u{00F1}' => "n",
        '\u{00D2}'..='\u{00D6}' | '\u{00D8}' => "O",
        '\u{00F2}'..='\u{00F6}' | '\u{00F8}' => "o",
        '\u{00D9}'..='\u{00DC}' => "U",
        '\u{00F9}'..='\u{00FC}' => "u",
        '\u{00DD}' => "Y",
        '\u{00FD}' | '\u{00FF}' => "y",
        '\u{00C6}' => "Ae",
        '\u{00E6}' => "ae",
        '\u{00DE}' => "Th",
        '\u{00FE}' => "th",
        '\u{00DF}' => "ss",
        // Latin Extended-A
        '\u{0100}' | '\u{0102}' | '\u{0104}' => "A",
        '\u{0101}' | '\u{0103}' | '\u{0105}' => "a",
        '\u{0106}' | '\u{0108}' | '\u{010A}' | '\u{010C}' => "C",
        '\u{0107}' | '\u{0109}' | '\u{010B}' | '\u{010D}' => "c",
        '\u{010E}' | '\u{0110}' => "D",
        '\u{010F}' | '\u{0111}' => "d",
        '\u{0112}' | '\u{0114}' | '\u{0116}' | '\u{0118}' | '\u{011A}' => "E",
        '\u{0113}' | '\u{0115}' | '\u{0117}' | '\u{0119}' | '\u{011B}' => "e",
        '\u{011C}' | '\u{011E}' | '\u{0120}' | '\u{0122}' => "G",
        '\u{011D}' | '\u{011F}' | '\u{0121}' | '\u{0123}' => "g",
        '\u{0124}' | '\u{0126}' => "H",
        '\u{0125}' | '\u{0127}' => "h",
        '\u{0128}' | '\u{012A}' | '\u{012C}' | '\u{012E}' | '\u{0130}' => "I",
        '\u{0129}' | '\u{012B}' | '\u{012D}' | '\u{012F}' | '\u{0131}' => "i",
        '\u{0132}' => "IJ",
        '\u{0133}' => "ij",
        '\u{0134}' => "J",
        '\u{0135}' => "j",
        '\u{0136}' => "K",
        '\u{0137}' | '\u{0138}' => "k",
        '\u{0139}' | '\u{013B}' | '\u{013D}' | '\u{013F}' | '\u{0141}' => "L",
        '\u{013A}' | '\u{013C}' | '\u{013E}' | '\u{0140}' | '\u{0142}' => "l",
        '\u{0143}' | '\u{0145}' | '\u{0147}' | '\u{014A}' => "N",
        '\u{0144}' | '\u{0146}' | '\u{0148}' | '\u{014B}' => "n",
        '\u{0149}' => "'n",
        '\u{014C}' | '\u{014E}' | '\u{0150}' => "O",
        '\u{014D}' | '\u{014F}' | '\u{0151}' => "o",
        '\u{0152}' => "Oe",
        '\u{0153}' => "oe",
        '\u{0154}' | '\u{0156}' | '\u{0158}' => "R",
        '\u{0155}' | '\u{0157}' | '\u{0159}' => "r",
        '\u{015A}' | '\u{015C}' | '\u{015E}' | '\u{0160}' => "S",
        '\u{015B}' | '\u{015D}' | '\u{015F}' | '\u{0161}' => "s",
        '\u{0162}' | '\u{0164}' | '\u{0166}' => "T",
        '\u{0163}' | '\u{0165}' | '\u{0167}' => "t",
        '\u{0168}' | '\u{016A}' | '\u{016C}' | '\u{016E}' | '\u{0170}' | '\u{0172}' => "U",
        '\u{0169}' | '\u{016B}' | '\u{016D}' | '\u{016F}' | '\u{0171}' | '\u{0173}' => "u",
        '\u{0174}' => "W",
        '\u{0175}' => "w",
        '\u{0176}' | '\u{0178}' => "Y",
        '\u{0177}' => "y",
        '\u{0179}' | '\u{017B}' | '\u{017D}' => "Z",
        '\u{017A}' | '\u{017C}' | '\u{017E}' => "z",
        '\u{017F}' => "ss",
        _ => return None,
    })
}

/// Combining mark ranges stripped by `lodash.deburr`:
/// `[\u0300-\u036f\ufe20-\ufe23\u20d0-\u20f0]`.
fn is_deburr_combo_mark(c: char) -> bool {
    matches!(c, '\u{0300}'..='\u{036F}' | '\u{FE20}'..='\u{FE23}' | '\u{20D0}'..='\u{20F0}')
}

/// Normalizes a string as `didyoumean2` does when `trimSpaces: true`, `deburr: true`,
/// `caseSensitive: false`.
pub fn normalize(input: &str) -> String {
    let trimmed = input.trim_matches(is_js_whitespace);
    // Collapse runs of JS whitespace into a single ASCII space, then deburr.
    let mut deburred = String::with_capacity(trimmed.len());
    let mut in_ws = false;
    for ch in trimmed.chars() {
        if is_js_whitespace(ch) {
            if !in_ws {
                deburred.push(' ');
                in_ws = true;
            }
            continue;
        }
        in_ws = false;
        if let Some(mapped) = deburr_latin(ch) {
            deburred.push_str(mapped);
        } else if !is_deburr_combo_mark(ch) {
            deburred.push(ch);
        }
    }
    deburred.to_lowercase()
}

/// Computes `didyoumean2`'s UTF-16 Levenshtein similarity between two already-normalized strings.
///
/// Returns `0.0` if either string is empty (even when both are empty), `1.0` if equal, and
/// `(longest - edit_distance) / longest` over UTF-16 code units otherwise.
pub fn normalized_similarity(a: &str, b: &str) -> f64 {
    if a.is_empty() || b.is_empty() {
        return 0.0;
    }
    if a == b {
        return 1.0;
    }
    let a_u16: Vec<u16> = a.encode_utf16().collect();
    let b_u16: Vec<u16> = b.encode_utf16().collect();
    let longest = a_u16.len().max(b_u16.len());
    let edit_distance = strsim::generic_levenshtein(&a_u16, &b_u16);
    ((longest - edit_distance) as f64) / (longest as f64)
}

/// Computes `didyoumean2`'s similarity score between `input` and `candidate` with `deburr: true`,
/// `trimSpaces: true`, `caseSensitive: false`.
pub fn similarity_score(input: &str, candidate: &str) -> f64 {
    normalized_similarity(&normalize(input), &normalize(candidate))
}

/// Finds the first item in `candidates` with the highest similarity score to `input` at or above
/// [`SIMILARITY_THRESHOLD`] (`0.4`), matching `didyoumean2`'s `FIRST_CLOSEST_MATCH` return type.
///
/// `name_of` extracts the string field (`matchPath: ['name']`); returning `None` treats the item's
/// string as `""` (matching `didyoumean2`'s non-string field handling).
pub fn first_closest_match<'a, T>(
    input: &str,
    candidates: &'a [T],
    mut name_of: impl FnMut(&'a T) -> Option<&'a str>,
) -> Option<&'a T> {
    let norm_input = normalize(input);
    let mut best_score = 0.0_f64;
    let mut best_index: Option<usize> = None;

    for (index, item) in candidates.iter().enumerate() {
        let candidate = name_of(item).unwrap_or("");
        let score = normalized_similarity(&norm_input, &normalize(candidate));
        // Strict `>` keeps the first candidate on ties, matching `didyoumean2` `matchedIndexes[0]`.
        if score > best_score {
            best_score = score;
            best_index = Some(index);
        }
    }

    if best_score >= SIMILARITY_THRESHOLD { best_index.map(|i| &candidates[i]) } else { None }
}
