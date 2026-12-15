//! LRC serialization and `.lrc` file saving ported from
//! `apps/desktop/src/platform/core/lyrics/saveLyricsToLrcFile.ts` and
//! `apps/desktop/src/platform/core/lyrics/getSongLyrics.ts` (`toLrc`).

use std::sync::LazyLock;

use regex::Regex;
use serde::{Deserialize, Serialize};

use super::path_utils::{basename, dirname, extname, join};
use super::repository::LyricsRepository;
use super::types::{INSTRUMENTAL_LYRIC_IDENTIFIER, LyricLine, LyricsLineText, SongLyrics};

/// Application version written into `[ve:...]` tags by default (matches `apps/desktop/package.json`).
pub const APP_VERSION: &str = env!("CARGO_PKG_VERSION");

static TITLE_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\[ti:(?<title>.+)\]$").expect("valid regex"));
static ARTIST_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\[ar:(?<artist>.+)\]$").expect("valid regex"));
static ALBUM_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\[al:(?<album>.+)\]$").expect("valid regex"));
static DURATION_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^\[length:(?<duration>.+)\]$").expect("valid regex"));
static LANG_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\[lang:(?<lang>.+)\]$").expect("valid regex"));
static COPYRIGHT_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^\[copyright:(?<copyright>.+)\]$").expect("valid regex"));
static OFFSET_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^\[offset:(?<lyricsOffset>[+-]?[0-9]+)\]$").expect("valid regex"));

/// Metadata header fields extracted from a [`SongLyrics`] object (`getLrcLyricsMetadata`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LrcMetadata {
    pub title: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub artist: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub album: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lang: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub length: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub offset: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub copyright: Option<String>,
}

fn first_line_capture(re: &Regex, text: &str, group: &str) -> Option<String> {
    // Match JavaScript `/^...$/gm` where `$` stops before `\n` (and strip `\r` on CRLF).
    text.split('\n')
        .map(|line| line.strip_suffix('\r').unwrap_or(line))
        .find_map(|line| re.captures(line).and_then(|c| c.name(group).map(|m| m.as_str().to_owned())))
}

/// Extracts `[ti:...]` from raw LRC text.
pub fn get_title_from_lyrics_string(lyrics_string: &str) -> Option<String> {
    first_line_capture(&TITLE_RE, lyrics_string, "title")
}

/// Extracts `[ar:...]` from raw LRC text.
pub fn get_artist_from_lyrics_string(lyrics_string: &str) -> Option<String> {
    first_line_capture(&ARTIST_RE, lyrics_string, "artist")
}

/// Extracts `[al:...]` from raw LRC text.
pub fn get_album_from_lyrics_string(lyrics_string: &str) -> Option<String> {
    first_line_capture(&ALBUM_RE, lyrics_string, "album")
}

/// Extracts `[length:...]` from raw LRC text.
pub fn get_duration_from_lyrics_string(lyrics_string: &str) -> Option<String> {
    first_line_capture(&DURATION_RE, lyrics_string, "duration")
}

/// Extracts `[copyright:...]` from raw LRC text.
pub fn get_copyright_info_from_lyrics_string(lyrics_string: &str) -> Option<String> {
    first_line_capture(&COPYRIGHT_RE, lyrics_string, "copyright")
}

/// Extracts `[lang:...]` from raw LRC text, lowercased.
pub fn get_language_from_lyrics_string(lyrics_string: &str) -> Option<String> {
    first_line_capture(&LANG_RE, lyrics_string, "lang").map(|s| s.to_lowercase())
}

/// Extracts `[offset:...]` in seconds (`0.0` when absent), matching `getOffsetFromLyricsString`.
pub fn get_offset_from_lyrics_string(lyrics_string: &str) -> f64 {
    first_line_capture(&OFFSET_RE, lyrics_string, "lyricsOffset").and_then(|s| s.parse::<f64>().ok()).unwrap_or(0.0)
        / 1000.0
}

fn non_empty(opt: Option<String>) -> Option<String> {
    opt.filter(|s| !s.is_empty())
}

/// Extracts LRC metadata from `song_lyrics`, falling back to parsed fields just like 3.0.5.
pub fn get_lrc_lyrics_metadata(song_lyrics: &SongLyrics) -> LrcMetadata {
    let unparsed = &song_lyrics.lyrics.unparsed_lyrics;
    let title = non_empty(get_title_from_lyrics_string(unparsed)).unwrap_or_else(|| song_lyrics.title.clone());
    let artist = get_artist_from_lyrics_string(unparsed);
    let album = get_album_from_lyrics_string(unparsed);
    let lang = non_empty(get_language_from_lyrics_string(unparsed))
        .or_else(|| non_empty(song_lyrics.lyrics.original_language.clone()));
    let length = get_duration_from_lyrics_string(unparsed);

    // JS: `getOffsetFromLyricsString(unparsedLyrics) || songLyrics.lyrics.offset`
    // A zero parsed offset is falsy and falls through to `songLyrics.lyrics.offset`.
    let parsed_offset = get_offset_from_lyrics_string(unparsed);
    let offset =
        if parsed_offset != 0.0 && !parsed_offset.is_nan() { Some(parsed_offset) } else { song_lyrics.lyrics.offset };

    let copyright = non_empty(get_copyright_info_from_lyrics_string(unparsed))
        .or_else(|| non_empty(song_lyrics.lyrics.copyright.clone()));

    LrcMetadata { title, artist, album, lang, length, offset, copyright }
}

/// Formats `seconds` as `mm:ss.cc` using the exact JS `Math.floor` and padding rules of
/// `convertSecondsToLrcTime`.
pub fn convert_seconds_to_lrc_time(seconds: f64) -> String {
    let minutes = (seconds / 60.0).floor() as i64;
    let secs = (seconds % 60.0).floor() as i64;
    let hundredths = ((seconds % 1.0) * 100.0).floor() as i64;

    let min_str = if minutes >= 10 { minutes.to_string() } else { format!("0{minutes}") };
    let sec_raw = secs.to_string();
    let sec_str = if sec_raw.len() > 1 { sec_raw } else { format!("0{sec_raw}") };
    let h_raw = hundredths.to_string();
    let h_str = if h_raw.len() >= 2 { h_raw } else { format!("0{h_raw}") };

    format!("{min_str}:{sec_str}.{h_str}")
}

/// Formats a single `f64` as JavaScript's `Number.prototype.toString()` for LRC `[offset:...]`.
pub(crate) fn format_js_number(value: f64) -> String {
    let normalized = if value == 0.0 { 0.0 } else { value };
    normalized.to_string()
}

fn generate_lrc_lyric_line(text: &LyricsLineText, start: Option<f64>, lang: Option<&str>) -> String {
    let language = match lang {
        Some(l) if !l.is_empty() => format!("[lang:{l}]"),
        _ => String::new(),
    };
    let start_sec = start.unwrap_or(0.0);

    match text {
        LyricsLineText::Plain(s) => {
            let lrc_time = convert_seconds_to_lrc_time(start_sec);
            let body = if s.is_empty() { INSTRUMENTAL_LYRIC_IDENTIFIER } else { s.as_str() };
            format!("[{lrc_time}]{language} {body}")
        }
        LyricsLineText::Words(words) => {
            let mut parts = Vec::with_capacity(words.len() + 1);
            let lrc_time = convert_seconds_to_lrc_time(start_sec);
            parts.push(format!("[{lrc_time}]{language}"));
            for word in words {
                let word_time = convert_seconds_to_lrc_time(word.start);
                parts.push(format!("<{word_time}> {}", word.text));
            }
            parts.join(" ")
        }
    }
}

/// Converts parsed lyric lines (and their translations) into LRC timestamped lines.
pub fn get_lrc_lyric_lines_from_parsed_lyrics(parsed_lyrics: &[LyricLine]) -> Vec<String> {
    let mut lines = Vec::new();
    for lyric in parsed_lyrics {
        lines.push(generate_lrc_lyric_line(&lyric.original_text, lyric.start, None));
        for translated in &lyric.translated_texts {
            lines.push(generate_lrc_lyric_line(&translated.text, lyric.start, Some(&translated.lang)));
        }
    }
    lines
}

/// Formats a [`SongLyrics`] into full `.lrc` file content (`convertLyricsToLrcFormat`).
pub fn convert_lyrics_to_lrc_format(song_lyrics: &SongLyrics, app_version: &str) -> String {
    let meta = get_lrc_lyrics_metadata(song_lyrics);
    let mut out = Vec::new();
    out.push("[re:Nemora (https://github.com/Nikenmar/Nemora)]".to_owned());
    out.push(format!("[ve:{app_version}]"));
    out.push(format!("[ti:{}]", meta.title));
    if let Some(artist) = meta.artist.filter(|s| !s.is_empty()) {
        out.push(format!("[ar:{artist}]"));
    }
    if let Some(album) = meta.album.filter(|s| !s.is_empty()) {
        out.push(format!("[al:{album}]"));
    }
    // 3.0.5 quirk preserved: `saveLyricsToLrcFile.ts` checks `typeof length === 'number'`, which is
    // always false because `getDurationFromLyricsString` returns `string | undefined`.
    if let Some(offset) = meta.offset {
        out.push(format!("[offset:{}]", format_js_number(offset)));
    }
    if let Some(copyright) = meta.copyright.filter(|s| !s.is_empty()) {
        out.push(format!("[copyright:{copyright}]"));
    }
    out.extend(get_lrc_lyric_lines_from_parsed_lyrics(&song_lyrics.lyrics.parsed_lyrics));
    out.join("\n")
}

/// Formats a [`SongLyrics`] as the LRC text stored in the core library (`toLrc` in `getSongLyrics.ts`).
pub fn to_lrc(song_lyrics: &SongLyrics) -> String {
    let meta = get_lrc_lyrics_metadata(song_lyrics);
    let mut head = vec![format!("[ti:{}]", meta.title)];
    if let Some(artist) = meta.artist.filter(|s| !s.is_empty()) {
        head.push(format!("[ar:{artist}]"));
    }
    if let Some(album) = meta.album.filter(|s| !s.is_empty()) {
        head.push(format!("[al:{album}]"));
    }
    if let Some(lang) = meta.lang.filter(|s| !s.is_empty()) {
        head.push(format!("[lang:{lang}]"));
    }
    // 3.0.5 quirk preserved: `toLrc` checks truthiness (`if (offset)`), omitting 0.
    if let Some(offset) = meta.offset
        && offset != 0.0
        && !offset.is_nan()
    {
        head.push(format!("[offset:{}]", format_js_number(offset)));
    }
    if let Some(copyright) = meta.copyright.filter(|s| !s.is_empty()) {
        head.push(format!("[copyright:{copyright}]"));
    }

    if !song_lyrics.lyrics.is_synced {
        for line in &song_lyrics.lyrics.parsed_lyrics {
            let text = match &line.original_text {
                LyricsLineText::Plain(s) => s.clone(),
                LyricsLineText::Words(words) => words.iter().map(|w| w.text.as_str()).collect::<Vec<_>>().join(" "),
            };
            head.push(text);
        }
        return head.join("\n");
    }

    head.extend(get_lrc_lyric_lines_from_parsed_lyrics(&song_lyrics.lyrics.parsed_lyrics));
    head.join("\n")
}

/// Computes the destination `.lrc` file path for `song_path_without_protocol`.
pub fn get_lrc_file_save_path(custom_lrc_dir: Option<&str>, song_path_without_protocol: &str) -> String {
    let lrc_file_name = basename(song_path_without_protocol);
    let ext = extname(lrc_file_name);
    // 3.0.5 quirk preserved: `lrcFileName.replaceAll(extname(lrcFileName), '')` removes every
    // occurrence of `ext` when non-empty, and leaves the filename unchanged when `ext` is empty.
    let stem = if ext.is_empty() { lrc_file_name.to_owned() } else { lrc_file_name.replace(ext, "") };
    let save_dir = match custom_lrc_dir {
        Some(dir) if !dir.is_empty() => dir.to_owned(),
        _ => dirname(song_path_without_protocol),
    };
    join(&save_dir, &format!("{stem}.lrc"))
}

/// Saves `song_lyrics` as an `.lrc` file via `repository` using [`APP_VERSION`], returning the path written.
pub fn save_lyrics_to_lrc_file<R: LyricsRepository + ?Sized>(
    repository: &mut R,
    song_path_without_protocol: &str,
    song_lyrics: &SongLyrics,
) -> Result<String, String> {
    save_lyrics_to_lrc_file_with_version(repository, song_path_without_protocol, song_lyrics, APP_VERSION)
}

/// Saves `song_lyrics` as an `.lrc` file with an explicit `[ve:...]` version string.
pub fn save_lyrics_to_lrc_file_with_version<R: LyricsRepository + ?Sized>(
    repository: &mut R,
    song_path_without_protocol: &str,
    song_lyrics: &SongLyrics,
    app_version: &str,
) -> Result<String, String> {
    let custom_dir = repository.custom_lrc_save_location();
    let lrc_file_path = get_lrc_file_save_path(custom_dir.as_deref(), song_path_without_protocol);
    let contents = convert_lyrics_to_lrc_format(song_lyrics, app_version);
    repository.write_text_file(&lrc_file_path, &contents)?;
    Ok(lrc_file_path)
}
