//! Japanese morphological tokenization, Kuroshiro reading normalization, and
//! WanaKana Hepburn romanization ported from
//! `apps/desktop/src/platform/core/lyrics/romanizeLyrics.ts`, `@sglkc/kuroshiro`,
//! `@sglkc/kuromoji`, and `wanakana` 5.3.1.
//!
//! The dictionary is `lindera`'s embedded IPADIC, already in the binary through `nemora-core`, and is
//! read on the first Japanese text. The search over it is kuromoji's own, with its quirks, because
//! Lindera's builds the words it does not know by other rules.
//!
//! Compared whole (392126 words, every character class), the two dictionaries differ in three ways:
//! - the fullwidth space and the dash, dealt with below;
//! - ルーマニア, a word to Lindera, which kuromoji knows only with a fullwidth space after it. Its
//!   reading is the same either way;
//! - the order of the words of one spelling (8988 spellings), which decides between two paths of
//!   exactly the same cost. Kuromoji's is that of IPADIC's source files and cannot be told from the
//!   words; it made no difference in the 549 written lines of the oracle and one in the 3000
//!   random ones.

use std::collections::BTreeMap;
use std::sync::LazyLock;

use lindera::dictionary::{Dictionary, load_dictionary};

use crate::net::similarity::is_js_whitespace;

const HIRAGANA_START: u32 = 0x3041;
const HIRAGANA_END: u32 = 0x3096;
const KATAKANA_START: u32 = 0x30A1;
const KATAKANA_END: u32 = 0x30FC;
const KATAKANA_SHIFTABLE_END: u32 = 0x30F6;
const HIRAGANA_KATAKANA_SHIFT: u32 = KATAKANA_START - HIRAGANA_START;

// IPADIC's `Symbol.csv` entry for fullwidth space (`\u{3000}`) is trimmed away by
// `lindera-ipadic`'s CSV loader. Injecting this single KNOWN candidate into the lattice
// restores 100% parity with `@sglkc/kuromoji` without rebuilding IPADIC.
const FULLWIDTH_SPACE_LEFT_ID: u32 = 9;
const FULLWIDTH_SPACE_RIGHT_ID: u32 = 9;
const FULLWIDTH_SPACE_COST: i32 = 1287;

const SPACING_FIXES: [(&str, &str); 7] =
    [(" ,", ","), (" .", "."), (" ?", "?"), (" !", "!"), (" ;", ";"), (" )", ")"), ("( ", "(")];

static IPADIC: LazyLock<Dictionary> =
    LazyLock::new(|| load_dictionary("embedded://ipadic").expect("the dictionary is in the binary"));
static WANAKANA_TRIE: LazyLock<TrieNode> = LazyLock::new(build_wanakana_hepburn_trie);

/// Returns whether `c` is Hiragana (`U+3041..=U+3096`), matching `Kuroshiro.Util.isHiragana`.
pub fn is_hiragana(c: char) -> bool {
    let cp = c as u32;
    (HIRAGANA_START..=HIRAGANA_END).contains(&cp)
}

/// Returns whether `c` is Katakana (`U+30A1..=U+30FC`), matching `Kuroshiro.Util.isKatakana`.
pub fn is_katakana(c: char) -> bool {
    let cp = c as u32;
    (KATAKANA_START..=KATAKANA_END).contains(&cp)
}

/// Returns whether `c` is Hiragana or Katakana (`Kuroshiro.Util.isKana`).
pub fn is_kana(c: char) -> bool {
    is_hiragana(c) || is_katakana(c)
}

/// Returns whether `c` is a CJK Unified Ideograph in the ranges checked by `Kuroshiro.Util.isKanji`.
pub fn is_kanji(c: char) -> bool {
    let cp = c as u32;
    matches!(cp, 0x4E00..=0x9FFF | 0x3400..=0x4DBF | 0x20000..=0x2A6DF)
}

/// Returns whether `c` is Japanese kana or kanji (`Kuroshiro.Util.isJapanese`).
pub fn is_japanese(c: char) -> bool {
    is_kana(c) || is_kanji(c)
}

/// Returns whether `text` contains any Japanese character (`hasConvertibleCharacter` in
/// `romanizeLyrics.ts`).
pub fn has_convertible_character(text: &str) -> bool {
    text.chars().any(is_japanese)
}

/// Computes `getPrecentageJP` from `apps/desktop/src/common/parseLyrics.ts`.
pub fn japanese_percentage(text: &str) -> f64 {
    if text.is_empty() {
        return 0.0;
    }
    let count = text.chars().filter(|&ch| is_japanese(ch)).count();
    let utf16_len = text.encode_utf16().count();
    count as f64 / utf16_len as f64
}

/// Shifts Hiragana (`U+3041..=U+3096`) to Katakana, matching `Kuroshiro.Util.toRawKatakana`.
pub fn to_raw_katakana(text: &str) -> String {
    text.chars()
        .map(|c| {
            let cp = c as u32;
            if (HIRAGANA_START..=HIRAGANA_END).contains(&cp) {
                char::from_u32(cp + HIRAGANA_KATAKANA_SHIFT).unwrap_or(c)
            } else {
                c
            }
        })
        .collect()
}

/// Shifts Katakana (`U+30A1..=U+30F6`) to Hiragana, matching `Kuroshiro.Util.toRawHiragana`.
pub fn to_raw_hiragana(text: &str) -> String {
    text.chars()
        .map(|c| {
            let cp = c as u32;
            if (KATAKANA_START..=KATAKANA_SHIFTABLE_END).contains(&cp) {
                char::from_u32(cp - HIRAGANA_KATAKANA_SHIFT).unwrap_or(c)
            } else {
                c
            }
        })
        .collect()
}

/// One IPADIC morphological token produced by [`tokenize`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JapaneseToken {
    pub surface_form: String,
    pub pos: String,
    pub reading: Option<String>,
    pub pronunciation: Option<String>,
}

// ---------------------------------------------------------------------------
// Kuromoji-exact Viterbi tokenizer over Lindera's embedded IPADIC dictionary
// ---------------------------------------------------------------------------

enum NodeKind {
    Bos,
    Eos,
    Known(u32),
    KnownFullwidthSpace,
    Unknown(u32),
}

struct LatticeNode {
    kind: NodeKind,
    start_pos: usize,
    end_pos: usize,
    left_id: u32,
    right_id: u32,
    word_cost: i32,
    shortest_cost: i64,
    prev: Option<(usize, usize)>,
}

impl LatticeNode {
    /// A word of the characters `start_pos..=end_pos` (from 1) with its left id, right id and cost.
    fn new(kind: NodeKind, start_pos: usize, end_pos: usize, (left_id, right_id, word_cost): (u32, u32, i32)) -> Self {
        Self { kind, start_pos, end_pos, left_id, right_id, word_cost, shortest_cost: i64::MAX, prev: None }
    }
}

fn split_by_punctuation(input: &str) -> Vec<&str> {
    let mut sentences = Vec::new();
    let mut tail = input;
    while !tail.is_empty() {
        match tail.find(['、', '。']) {
            Some(byte_idx) => {
                let ch_len = tail[byte_idx..].chars().next().map_or(0, char::len_utf8);
                let split_at = byte_idx + ch_len;
                sentences.push(&tail[..split_at]);
                tail = &tail[split_at..];
            }
            None => {
                sentences.push(tail);
                break;
            }
        }
    }
    sentences
}

/// IPADIC's dash is `―` to kuromoji and `—` to Lindera (two readings of one EUC-JP character).
fn swap_dash(ch: char) -> char {
    match ch {
        '―' => '—',
        '—' => '―',
        other => other,
    }
}

fn tokenize_sentence(dict: &Dictionary, sentence: &str, out: &mut Vec<JapaneseToken>) {
    let characters = &dict.character_definition;
    let named = |name| characters.category_id_by_name(name).expect("IPADIC names its categories");
    let (default, space, kanji) = (named("DEFAULT"), named("SPACE"), named("KANJI"));
    // A character outside `char.def` (Hangul, Thai, Arabic) is a space to kuromoji: it fills the gaps
    // of its table with `1 << DEFAULT`, which is the number of `SPACE`. Only surrogate pairs, which
    // the table cannot hold, get `DEFAULT`.
    let category_of = |ch: char| match *characters.lookup_categories(ch) {
        _ if ch.len_utf16() == 2 => default,
        // Where `char.def` names a character twice (numerals, 々, 〇, Ð), kuromoji goes by the later.
        [first, second, ..] if first == space || first == kanji => second,
        [first, ..] if first != default => first,
        _ => space,
    };
    let in_dictionary: String = sentence.chars().map(swap_dash).collect();
    let mut chars = Vec::new();
    let mut byte_starts = Vec::new();
    for (byte_idx, ch) in sentence.char_indices() {
        byte_starts.push(byte_idx);
        chars.push(ch);
    }
    byte_starts.push(sentence.len());
    let char_len = chars.len();
    if char_len == 0 {
        return;
    }

    // `nodes_end_at[0]` holds BOS, `nodes_end_at[n]` the words ending at the character `n` (counted
    // from 1), and the last one EOS.
    let mut nodes_end_at: Vec<Vec<LatticeNode>> = vec![vec![LatticeNode::new(NodeKind::Bos, 0, 0, (0, 0, 0))]];
    nodes_end_at[0][0].shortest_cost = 0;
    let mut add = |end: usize, node: LatticeNode| {
        if nodes_end_at.len() <= end {
            nodes_end_at.resize_with(end + 1, Vec::new);
        }
        nodes_end_at[end].push(node);
    };

    for pos in 0..char_len {
        let start_byte = byte_starts[pos];
        let tail = &in_dictionary[start_byte..];
        let mut found_known = false;

        for (prefix_bytes, entry) in dict.prefix_dictionary.prefix(tail) {
            found_known = true;
            let end_byte = start_byte + prefix_bytes;
            let end_pos = byte_starts[pos..].binary_search(&end_byte).expect("valid char boundary") + pos;
            let costs = (entry.left_id(), entry.right_id(), i32::from(entry.word_cost()));
            add(end_pos, LatticeNode::new(NodeKind::Known(entry.word_id().id()), pos + 1, end_pos, costs));
        }

        if chars[pos] == '\u{3000}' {
            found_known = true;
            let costs = (FULLWIDTH_SPACE_LEFT_ID, FULLWIDTH_SPACE_RIGHT_ID, FULLWIDTH_SPACE_COST);
            add(pos + 1, LatticeNode::new(NodeKind::KnownFullwidthSpace, pos + 1, pos + 1, costs));
        }

        let head_cat = category_of(chars[pos]);
        let head_def = characters.lookup_definition(head_cat);
        if !found_known || head_def.invoke {
            let mut end_pos = pos + 1;
            if head_def.group {
                while end_pos < char_len && category_of(chars[end_pos]) == head_cat {
                    end_pos += 1;
                }
            }
            for &unk_id in dict.unknown_dictionary.lookup_word_ids(head_cat) {
                let entry = dict.unknown_dictionary.word_entry(unk_id);
                let costs = (entry.left_id(), entry.right_id(), i32::from(entry.word_cost()));
                add(end_pos, LatticeNode::new(NodeKind::Unknown(unk_id), pos + 1, end_pos, costs));
            }
        }
    }

    let eos_pos = nodes_end_at.len();
    nodes_end_at.push(vec![LatticeNode::new(NodeKind::Eos, eos_pos, eos_pos, (0, 0, 0))]);

    // Forward pass with kuromoji's strict `<` tie-breaking. A word nothing leads to (it starts where
    // a group reached over) gets the word before of the last one that had any: kuromoji's variable
    // outlives its loop. That shows only when nothing leads to the end either.
    let mut best_prev = None;
    for i in 1..=eos_pos {
        for j in 0..nodes_end_at[i].len() {
            let node = &nodes_end_at[i][j];
            let (left_id, word_cost) = (node.left_id, i64::from(node.word_cost));
            let prev_slot = node.start_pos - 1;
            if nodes_end_at[prev_slot].is_empty() {
                continue;
            }
            let mut best_cost = i64::MAX;
            for (k, prev_node) in nodes_end_at[prev_slot].iter().enumerate() {
                if prev_node.shortest_cost == i64::MAX {
                    continue;
                }
                let edge_cost = i64::from(dict.connection_cost_matrix.cost(prev_node.right_id, left_id));
                let candidate = prev_node.shortest_cost + edge_cost + word_cost;
                if candidate < best_cost {
                    best_cost = candidate;
                    best_prev = Some((prev_slot, k));
                }
            }
            nodes_end_at[i][j].shortest_cost = best_cost;
            nodes_end_at[i][j].prev = best_prev;
        }
    }

    // Backward pass from EOS to BOS.
    let mut path = Vec::new();
    let mut cursor = nodes_end_at[eos_pos][0].prev;
    loop {
        // As kuromoji: a path that does not reach the beginning is no path.
        let Some((slot, idx)) = cursor else { return };
        let node = &nodes_end_at[slot][idx];
        if matches!(node.kind, NodeKind::Bos) {
            break;
        }
        path.push((slot, idx));
        cursor = node.prev;
    }
    path.reverse();

    for (slot, idx) in path {
        let node = &nodes_end_at[slot][idx];
        let surface = sentence[byte_starts[node.start_pos - 1]..byte_starts[node.end_pos]].to_owned();
        match node.kind {
            NodeKind::Known(word_id) => {
                let details = dict.word_details(word_id as usize);
                let pos = details.first().copied().unwrap_or("").to_owned();
                let reading = details.get(7).map(|text| text.chars().map(swap_dash).collect());
                let pronunciation = details.get(8).map(|text| text.chars().map(swap_dash).collect());
                out.push(JapaneseToken { surface_form: surface, pos, reading, pronunciation });
            }
            NodeKind::KnownFullwidthSpace => {
                out.push(JapaneseToken {
                    surface_form: "\u{3000}".to_owned(),
                    pos: "記号".to_owned(),
                    reading: Some("\u{3000}".to_owned()),
                    pronunciation: Some("\u{3000}".to_owned()),
                });
            }
            NodeKind::Unknown(unk_id) => {
                let details = dict.unknown_word_details(unk_id as usize);
                let pos = details.first().copied().unwrap_or("").to_owned();
                out.push(JapaneseToken { surface_form: surface, pos, reading: None, pronunciation: None });
            }
            NodeKind::Bos | NodeKind::Eos => {}
        }
    }
}

/// Tokenizes `input` using kuromoji-exact Viterbi search over embedded IPADIC.
///
/// Mirrors `KuromojiAnalyzer.parse`: whitespace-only input returns an empty `Vec` without
/// touching the dictionary.
pub fn tokenize(input: &str) -> Vec<JapaneseToken> {
    if input.trim_matches(is_js_whitespace).is_empty() {
        return Vec::new();
    }
    let dict = &*IPADIC;
    let mut tokens = Vec::new();
    for sentence in split_by_punctuation(input) {
        tokenize_sentence(dict, sentence, &mut tokens);
    }
    tokens
}

/// Applies Kuroshiro's `patchTokens` normalization rules (reading fill, katakanization,
/// `助動詞 う/ウ` merge after `動詞`, and trailing `っ/ッ` merge on `動詞`/`形容詞`).
pub fn patch_tokens(mut tokens: Vec<JapaneseToken>) -> Vec<JapaneseToken> {
    // 1. Normalize readings on every token.
    for token in &mut tokens {
        if token.surface_form.chars().any(is_japanese) {
            match &token.reading {
                None => {
                    if token.surface_form.chars().all(is_kana) {
                        token.reading = Some(to_raw_katakana(&token.surface_form));
                    } else {
                        token.reading = Some(token.surface_form.clone());
                    }
                }
                Some(r) if r.is_empty() => {
                    if token.surface_form.chars().all(is_kana) {
                        token.reading = Some(to_raw_katakana(&token.surface_form));
                    } else {
                        token.reading = Some(token.surface_form.clone());
                    }
                }
                Some(r) if r.chars().any(is_hiragana) => {
                    token.reading = Some(to_raw_katakana(r));
                }
                Some(_) => {}
            }
        } else {
            token.reading = Some(token.surface_form.clone());
        }
    }

    // 2. Merge `助動詞` `"う"` / `"ウ"` into preceding `動詞`.
    let mut i = 0;
    while i < tokens.len() {
        let is_aux_u = tokens[i].pos == "助動詞" && matches!(tokens[i].surface_form.as_str(), "う" | "ウ");
        if is_aux_u && i > 0 && tokens[i - 1].pos == "動詞" {
            let prev = &mut tokens[i - 1];
            prev.surface_form.push('う');
            let prev_reading = prev.reading.clone().unwrap_or_default();
            match &mut prev.pronunciation {
                Some(p) if !p.is_empty() => p.push('ー'),
                _ => prev.pronunciation = Some(format!("{prev_reading}ー")),
            }
            prev.reading = Some(format!("{prev_reading}ウ"));
            tokens.remove(i);
            continue;
        }
        i += 1;
    }

    // 3. Merge trailing `"っ"` / `"ッ"` on multi-char `動詞` / `形容詞` with the next token.
    let mut j = 0;
    while j < tokens.len() {
        let should_merge = matches!(tokens[j].pos.as_str(), "動詞" | "形容詞")
            && tokens[j].surface_form.encode_utf16().count() > 1
            && tokens[j].surface_form.ends_with(['っ', 'ッ'])
            && j + 1 < tokens.len();
        if should_merge {
            let next = tokens.remove(j + 1);
            let cur = &mut tokens[j];
            cur.surface_form.push_str(&next.surface_form);
            let cur_reading = cur.reading.clone().unwrap_or_default();
            let next_reading = next.reading.unwrap_or_default();
            match &mut cur.pronunciation {
                Some(p) if !p.is_empty() => {
                    if let Some(np) = next.pronunciation {
                        p.push_str(&np);
                    } else {
                        // JS: `undefined` coerced in string concat.
                        p.push_str("undefined");
                    }
                }
                _ => cur.pronunciation = Some(format!("{cur_reading}{next_reading}")),
            }
            cur.reading = Some(format!("{cur_reading}{next_reading}"));
            continue;
        }
        j += 1;
    }

    tokens
}

/// Converts `input` to space-separated Katakana readings matching
/// `kuroshiro.convert(input, { to: 'katakana', mode: 'spaced' })`.
pub fn to_katakana_spaced(input: &str) -> String {
    let tokens = patch_tokens(tokenize(input));
    tokens.into_iter().map(|t| t.reading.unwrap_or_default()).collect::<Vec<_>>().join(" ")
}

// ---------------------------------------------------------------------------
// WanaKana 5.3.1 exact Hepburn `toRomaji` port (with `「`/`」` kept verbatim)
// ---------------------------------------------------------------------------

#[derive(Default, Clone)]
struct TrieNode {
    value: Option<String>,
    children: BTreeMap<char, TrieNode>,
}

impl TrieNode {
    fn set(&mut self, key: &str, val: impl Into<String>) {
        let mut node = self;
        for ch in key.chars() {
            node = node.children.entry(ch).or_default();
        }
        node.value = Some(val.into());
    }

    fn get_value(&self, key: &str) -> Option<&str> {
        let mut node = self;
        for ch in key.chars() {
            node = node.children.get(&ch)?;
        }
        node.value.as_deref()
    }
}

fn sokuon_prefix(consonant: char) -> Option<char> {
    match consonant {
        'b' => Some('b'),
        'c' => Some('t'),
        'd' => Some('d'),
        'f' => Some('f'),
        'g' => Some('g'),
        'h' => Some('h'),
        'j' => Some('j'),
        'k' => Some('k'),
        'm' => Some('m'),
        'p' => Some('p'),
        'q' => Some('q'),
        'r' => Some('r'),
        's' => Some('s'),
        't' => Some('t'),
        'v' => Some('v'),
        'w' => Some('w'),
        'x' => Some('x'),
        'z' => Some('z'),
        _ => None,
    }
}

fn resolve_tsu(node: &TrieNode) -> TrieNode {
    let mut out = TrieNode::default();
    if let Some(val) = &node.value {
        let prefixed = match val.chars().next().and_then(sokuon_prefix) {
            Some(prefix) => format!("{prefix}{val}"),
            None => val.clone(),
        };
        out.value = Some(prefixed);
    }
    for (&ch, child) in &node.children {
        out.children.insert(ch, resolve_tsu(child));
    }
    out
}

/// Sounds of other languages, which WanaKana spells letter by letter (ヴァ "vua", ティ "tei").
const FOREIGN: [(&str, &str); 29] = [
    ("ゔぁ", "va"),
    ("ゔぃ", "vi"),
    ("ゔぇ", "ve"),
    ("ゔぉ", "vo"),
    ("ふぁ", "fa"),
    ("ふぃ", "fi"),
    ("ふぇ", "fe"),
    ("ふぉ", "fo"),
    ("てぃ", "ti"),
    ("てゅ", "tyu"),
    ("とぅ", "tu"),
    ("でぃ", "di"),
    ("でゅ", "dyu"),
    ("どぅ", "du"),
    ("うぃ", "wi"),
    ("うぇ", "we"),
    ("うぉ", "wo"),
    ("いぇ", "ye"),
    ("つぁ", "tsa"),
    ("つぃ", "tsi"),
    ("つぇ", "tse"),
    ("つぉ", "tso"),
    ("くぁ", "kwa"),
    ("くぃ", "kwi"),
    ("くぇ", "kwe"),
    ("くぉ", "kwo"),
    ("ぐぁ", "gwa"),
    ("すぃ", "si"),
    ("ずぃ", "zi"),
];

fn build_wanakana_hepburn_trie() -> TrieNode {
    let mut root = TrieNode::default();

    const BASIC_ROMAJI: [(&str, &str); 74] = [
        ("あ", "a"),
        ("い", "i"),
        ("う", "u"),
        ("え", "e"),
        ("お", "o"),
        ("か", "ka"),
        ("き", "ki"),
        ("く", "ku"),
        ("け", "ke"),
        ("こ", "ko"),
        ("さ", "sa"),
        ("し", "shi"),
        ("す", "su"),
        ("せ", "se"),
        ("そ", "so"),
        ("た", "ta"),
        ("ち", "chi"),
        ("つ", "tsu"),
        ("て", "te"),
        ("と", "to"),
        ("な", "na"),
        ("に", "ni"),
        ("ぬ", "nu"),
        ("ね", "ne"),
        ("の", "no"),
        ("は", "ha"),
        ("ひ", "hi"),
        ("ふ", "fu"),
        ("へ", "he"),
        ("ほ", "ho"),
        ("ま", "ma"),
        ("み", "mi"),
        ("む", "mu"),
        ("め", "me"),
        ("も", "mo"),
        ("ら", "ra"),
        ("り", "ri"),
        ("る", "ru"),
        ("れ", "re"),
        ("ろ", "ro"),
        ("や", "ya"),
        ("ゆ", "yu"),
        ("よ", "yo"),
        ("わ", "wa"),
        ("ゐ", "wi"),
        ("ゑ", "we"),
        ("を", "wo"),
        ("ん", "n"),
        ("が", "ga"),
        ("ぎ", "gi"),
        ("ぐ", "gu"),
        ("げ", "ge"),
        ("ご", "go"),
        ("ざ", "za"),
        ("じ", "ji"),
        ("ず", "zu"),
        ("ぜ", "ze"),
        ("ぞ", "zo"),
        ("だ", "da"),
        ("ぢ", "ji"),
        ("づ", "zu"),
        ("で", "de"),
        ("ど", "do"),
        ("ば", "ba"),
        ("び", "bi"),
        ("ぶ", "bu"),
        ("べ", "be"),
        ("ぼ", "bo"),
        ("ぱ", "pa"),
        ("ぴ", "pi"),
        ("ぷ", "pu"),
        ("ぺ", "pe"),
        ("ぽ", "po"),
        ("ゔ", "vu"),
    ];
    for (k, v) in BASIC_ROMAJI {
        root.set(k, v);
    }

    const SPECIAL_SYMBOLS: [(&str, &str); 19] = [
        ("。", "."),
        ("、", ","),
        ("：", ":"),
        ("・", "/"),
        ("！", "!"),
        ("？", "?"),
        ("〜", "~"),
        ("ー", "-"),
        ("「", "‘"),
        ("」", "’"),
        ("『", "“"),
        ("』", "”"),
        ("［", "["),
        ("］", "]"),
        ("（", "("),
        ("）", ")"),
        ("｛", "{"),
        ("｝", "}"),
        ("　", " "),
    ];
    for (k, v) in SPECIAL_SYMBOLS {
        root.set(k, v);
    }

    const SMALL_Y: [(char, &str); 3] = [('ゃ', "ya"), ('ゅ', "yu"), ('ょ', "yo")];
    const SMALL_Y_EXTRA: [(char, &str); 2] = [('ぃ', "yi"), ('ぇ', "ye")];
    const SMALL_AIUEO: [(char, &str); 5] = [('ぁ', "a"), ('ぃ', "i"), ('ぅ', "u"), ('ぇ', "e"), ('ぉ', "o")];

    for (ch, roma) in SMALL_Y {
        root.set(&ch.to_string(), roma);
    }
    for (ch, roma) in SMALL_AIUEO {
        root.set(&ch.to_string(), roma);
    }

    const YOON_KANA: [char; 11] = ['き', 'に', 'ひ', 'み', 'り', 'ぎ', 'び', 'ぴ', 'ゔ', 'く', 'ふ'];
    for kana in YOON_KANA {
        let key_str = kana.to_string();
        let first_char = root.get_value(&key_str).and_then(|s| s.chars().next()).expect("yoon base");
        for (yk, yr) in SMALL_Y {
            root.set(&format!("{kana}{yk}"), format!("{first_char}{yr}"));
        }
        for (yk, yr) in SMALL_Y_EXTRA {
            root.set(&format!("{kana}{yk}"), format!("{first_char}{yr}"));
        }
    }

    const YOON_EXCEPTIONS: [(char, &str); 4] = [('し', "sh"), ('ち', "ch"), ('じ', "j"), ('ぢ', "j")];
    for (kana, roma) in YOON_EXCEPTIONS {
        for (yk, yr) in SMALL_Y {
            let vowel = yr.chars().nth(1).expect("vowel");
            root.set(&format!("{kana}{yk}"), format!("{roma}{vowel}"));
        }
        root.set(&format!("{kana}ぃ"), format!("{roma}yi"));
        root.set(&format!("{kana}ぇ"), format!("{roma}e"));
    }

    let tsu_subtree = resolve_tsu(&root);
    root.children.insert('っ', tsu_subtree);

    root.set("っ", "");
    for (ch, roma) in SMALL_Y {
        root.set(&ch.to_string(), roma);
    }
    for (ch, roma) in SMALL_AIUEO {
        root.set(&ch.to_string(), roma);
    }

    const AMBIGUOUS_VOWELS: [char; 8] = ['あ', 'い', 'う', 'え', 'お', 'や', 'ゆ', 'よ'];
    for kana in AMBIGUOUS_VOWELS {
        let val = root.get_value(&kana.to_string()).expect("ambiguous vowel").to_owned();
        root.set(&format!("ん{kana}"), format!("n'{val}"));
    }

    // `romanizeLyrics.ts` keeps these two as they are.
    root.set("「", "「");
    root.set("」", "」");

    for (kana, romaji) in FOREIGN {
        let initial = romaji.chars().next().and_then(sokuon_prefix).map(String::from).unwrap_or_default();
        root.set(kana, romaji);
        root.set(&format!("っ{kana}"), format!("{initial}{romaji}"));
        match romaji.as_bytes()[0] {
            b'w' => root.set(&format!("ん{kana}"), format!("n{romaji}")),
            b'y' => root.set(&format!("ん{kana}"), format!("n'{romaji}")),
            _ => {}
        }
    }

    root
}

fn wanakana_katakana_to_hiragana_for_romaji(input: &str, trie: &TrieNode) -> String {
    let chars: Vec<char> = input.chars().collect();
    let mut out = String::with_capacity(input.len());
    let mut previous_kana: Option<char> = None;

    for (index, &ch) in chars.iter().enumerate() {
        // Short-circuit `・`, leading `ー`, `ヶ`, `ヵ` (note: does NOT clear `previous_kana`,
        // matching WanaKana 5.3.1).
        if ch == '・' || (ch == 'ー' && index == 0) || matches!(ch, 'ヶ' | 'ヵ') {
            out.push(ch);
            continue;
        }

        if ch == 'ー'
            && index > 0
            && let Some(prev_hira) = previous_kana
        {
            let prev_str = prev_hira.to_string();
            let prev_romaji = apply_wanakana_mapping(&prev_str, trie);
            let last_char = prev_romaji.chars().last();
            if is_katakana(chars[index - 1]) && last_char == Some('o') {
                out.push('お');
            } else if let Some(vowel) = match last_char {
                Some('a') => Some('あ'),
                Some('i') => Some('い'),
                Some('u') => Some('う'),
                Some('e') => Some('え'),
                Some('o') => Some('う'),
                _ => None,
            } {
                out.push(vowel);
            }
            continue;
        }

        if ch != 'ー' && is_katakana(ch) {
            let hira = char::from_u32(ch as u32 - HIRAGANA_KATAKANA_SHIFT).unwrap_or(ch);
            previous_kana = Some(hira);
            out.push(hira);
            continue;
        }

        previous_kana = None;
        out.push(ch);
    }

    out
}

fn apply_wanakana_mapping(input: &str, root: &TrieNode) -> String {
    let chars: Vec<char> = input.chars().collect();
    if chars.is_empty() {
        return String::new();
    }

    let mut out = String::with_capacity(input.len());
    let mut cursor = 0;
    while cursor < chars.len() {
        let first = chars[cursor];
        let Some(mut node) = root.children.get(&first) else {
            out.push(first);
            cursor += 1;
            continue;
        };

        let mut current_val = node.value.clone().unwrap_or_else(|| first.to_string());
        let mut next_idx = cursor + 1;

        while next_idx < chars.len() && !node.children.is_empty() {
            let next_ch = chars[next_idx];
            if let Some(child) = node.children.get(&next_ch) {
                current_val = child.value.clone().unwrap_or_else(|| format!("{current_val}{next_ch}"));
                node = child;
                next_idx += 1;
            } else {
                break;
            }
        }

        out.push_str(&current_val);
        cursor = next_idx;
    }

    out
}

/// Converts Kana to Hepburn Romaji matching `wanakana.toRomaji(input, { customRomajiMapping: { '「': '「', '」': '」' } })`.
pub fn wanakana_to_romaji(input: &str) -> String {
    let trie = &*WANAKANA_TRIE;
    let hira = wanakana_katakana_to_hiragana_for_romaji(input, trie);
    apply_wanakana_mapping(&hira, trie)
}

/// Converts a Japanese lyric line to Hepburn Romaji matching `romanizeLyrics.ts::convertText`.
pub fn convert_text(input: &str) -> String {
    let kana = to_katakana_spaced(input);
    let converted = format!(" {} ", wanakana_to_romaji(&kana));
    fix_spacing(&converted)
}

/// No more than one space between words, and none between a word and its mark.
pub(super) fn fix_spacing(text: &str) -> String {
    let mut fixed = String::with_capacity(text.len());
    for c in text.chars() {
        if c != ' ' || !fixed.ends_with(' ') {
            fixed.push(c);
        }
    }
    for (from, to) in SPACING_FIXES {
        fixed = fixed.replace(from, to);
    }
    fixed.trim_matches(is_js_whitespace).to_owned()
}
