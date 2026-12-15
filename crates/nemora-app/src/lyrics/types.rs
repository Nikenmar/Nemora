//! Lyrics domain types matching `apps/desktop/src/types/app.d.ts` and
//! `apps/desktop/src/common/parseLyrics.ts`.

use std::sync::LazyLock;

use nemora_core::lyrics::{self as core_lyrics, Text as CoreText};
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Instrumental placeholder line (`♪`).
pub const INSTRUMENTAL_LYRIC_IDENTIFIER: &str = core_lyrics::INSTRUMENTAL;

static LANG_TAG: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\[lang:(?<lang>.+)\]$").expect("valid regex"));

/// Requested or detected lyrics format (`LyricsTypes` in 3.0.5).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum LyricsType {
    EnhancedSynced,
    Synced,
    #[serde(rename = "UN_SYNCED")]
    UnSynced,
    Any,
}

/// Requested lookup scope (`LyricsRequestTypes` in 3.0.5).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum LyricsRequestType {
    OnlineOnly,
    OfflineOnly,
    Any,
}

/// Track metadata passed to [`super::service::get_song_lyrics`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LyricsRequestTrackInfo {
    pub song_title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub song_artists: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub album: Option<String>,
    pub song_path: String,
    pub duration: f64,
}

/// Stored lyrics text returned by the core library (`StoredLyrics`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StoredLyrics {
    pub text: String,
    pub source: String,
    pub synced: bool,
}

/// One timed word inside an enhanced-synced lyric line (`SyncedLyricsLineWord`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncedLyricsLineWord {
    pub text: String,
    pub start: f64,
    /// Seconds; `f64::INFINITY` for the last word of the last line (serializes as JSON `null`).
    #[serde(deserialize_with = "deserialize_infinity_f64")]
    pub end: f64,
    pub unparsed_text: String,
}

/// Plain text or word-timed enhanced text (`string | SyncedLyricsLineWord[]`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum LyricsLineText {
    Plain(String),
    Words(Vec<SyncedLyricsLineWord>),
}

/// One translated line attached to a lyric line (`TranslatedLyricLine`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TranslatedLyricLine {
    pub lang: String,
    pub text: LyricsLineText,
}

/// One parsed lyric line (`LyricLine` in `app.d.ts`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LyricLine {
    pub original_text: LyricsLineText,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub romanized_text: Option<LyricsLineText>,
    pub translated_texts: Vec<TranslatedLyricLine>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "deserialize_opt_infinity_f64")]
    pub end: Option<f64>,
    pub is_enhanced_synced: bool,
}

/// Parsed lyrics document (`LyricsData` in `app.d.ts`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LyricsData {
    pub is_synced: bool,
    pub is_romanized: bool,
    pub is_translated: bool,
    pub is_reset: bool,
    pub parsed_lyrics: Vec<LyricLine>,
    pub unparsed_lyrics: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub offset: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub original_language: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub translated_languages: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub copyright: Option<String>,
}

/// Complete lyrics payload returned to the view and held in the lyrics cache (`SongLyrics`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SongLyrics {
    pub title: String,
    pub source: String,
    pub lyrics_type: LyricsType,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub link: Option<String>,
    pub lyrics: LyricsData,
    pub is_offline_lyrics_available: bool,
}

/// Renderer notification sent by lyrics operations (`sendMessage` in `repository.ts`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LyricsMessage {
    pub message_code: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub data: Option<Value>,
}

impl LyricsMessage {
    /// Creates a notification with no extra payload.
    pub fn code(code: impl Into<String>) -> Self {
        Self { message_code: code.into(), data: None }
    }

    /// Creates a notification carrying structured data.
    pub fn with_data(code: impl Into<String>, data: Value) -> Self {
        Self { message_code: code.into(), data: Some(data) }
    }
}

fn deserialize_infinity_f64<'de, D>(deserializer: D) -> Result<f64, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let opt = Option::<f64>::deserialize(deserializer)?;
    Ok(opt.unwrap_or(f64::INFINITY))
}

fn deserialize_opt_infinity_f64<'de, D>(deserializer: D) -> Result<Option<f64>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    // A present JSON `null` in synced lyrics means `Infinity` (JS `JSON.stringify(Infinity) === null`).
    let opt = Option::<f64>::deserialize(deserializer)?;
    Ok(Some(opt.unwrap_or(f64::INFINITY)))
}

fn convert_core_text(text: CoreText) -> LyricsLineText {
    match text {
        CoreText::Plain(s) => LyricsLineText::Plain(s),
        CoreText::Words(words) => LyricsLineText::Words(
            words
                .into_iter()
                .map(|w| SyncedLyricsLineWord {
                    text: w.text,
                    start: w.start,
                    end: w.end,
                    unparsed_text: w.unparsed_text,
                })
                .collect(),
        ),
    }
}

fn explicit_lang_tag(lrc_string: &str) -> Option<String> {
    lrc_string
        .split('\n')
        .map(|line| line.strip_suffix('\r').unwrap_or(line))
        .find_map(|line| LANG_TAG.captures(line).and_then(|caps| caps.name("lang").map(|m| m.as_str().to_lowercase())))
}

/// Parses an LRC or plain-text lyrics string using `nemora_core::lyrics::parse`,
/// resolving `original_language` via `detect_cjk_language` when no `[lang:...]` header is present.
pub fn parse_lyrics_with_language_detector<F>(lrc_string: &str, detect_cjk_language: F) -> LyricsData
where
    F: FnOnce(&str) -> Option<String>,
{
    let core = core_lyrics::parse(lrc_string);
    let parsed_lyrics: Vec<LyricLine> = core
        .lines
        .into_iter()
        .map(|line| LyricLine {
            original_text: convert_core_text(line.original),
            romanized_text: None,
            translated_texts: line
                .translations
                .into_iter()
                .map(|t| TranslatedLyricLine { lang: t.lang, text: convert_core_text(t.text) })
                .collect(),
            start: line.start,
            end: line.end,
            is_enhanced_synced: line.enhanced,
        })
        .collect();

    let original_language = explicit_lang_tag(lrc_string).or_else(|| {
        let plain: String = parsed_lyrics
            .iter()
            .map(|line| match &line.original_text {
                LyricsLineText::Plain(s) => s.clone(),
                LyricsLineText::Words(ws) => ws.iter().map(|w| w.text.as_str()).collect(),
            })
            .collect();
        detect_cjk_language(&plain)
    });

    LyricsData {
        is_synced: core.synced,
        is_romanized: false,
        is_translated: core.translated,
        is_reset: false,
        parsed_lyrics,
        unparsed_lyrics: lrc_string.to_owned(),
        offset: Some(core.offset),
        original_language,
        translated_languages: Some(core.translated_languages),
        copyright: core.copyright,
    }
}
