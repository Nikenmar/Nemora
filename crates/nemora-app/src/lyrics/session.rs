//! The lyrics on screen: what the core found, parsed, and what the user then asks of them, a
//! translation, a romanization or neither (`getSongLyrics.ts`, `getTranslatedLyrics.ts`,
//! `romanizeLyrics.ts`, `convertToPinyin.ts`, `convertToRomaja.ts`, `resetLyrics.ts`, 3.0.5).
//!
//! Where lyrics come from, in which order, and what is kept is the core's
//! (`nemora_core::lyrics::get`), as in 3.0.5: the caller asks it with [`asks_network`] and hands the
//! answer to [`LyricsSession::found`].

use super::{
    lrc::{APP_VERSION, format_js_number, get_lrc_lyric_lines_from_parsed_lyrics, get_lrc_lyrics_metadata},
    parse_lyrics, pinyin,
    repository::LyricsRepository,
    romaja, romanize,
    types::{
        INSTRUMENTAL_LYRIC_IDENTIFIER, LyricsLineText, LyricsMessage, LyricsRequestType, LyricsType, SongLyrics,
        StoredLyrics, SyncedLyricsLineWord, TranslatedLyricLine,
    },
};
use crate::net::{
    similarity::is_js_whitespace,
    translate_text::{RawTranslateResponse, TranslateOutput, TranslationError},
};

const GOOGLE_TRANSLATE_COPYRIGHT: &str = " Lyrics translated using Google Translate.";

/// Whether the core may ask LRCLIB for this request.
pub fn asks_network(request: LyricsRequestType, online: bool) -> bool {
    request != LyricsRequestType::OfflineOnly && online
}

/// The core's source names as 1.x showed them.
fn source_name(source: &str) -> &str {
    match source {
        "tags" | "lrc_file" | "user" => "IN_SONG_LYRICS",
        "lrclib" => "LRCLIB",
        // Nemora no longer asks Musixmatch, but a profile may still keep lyrics it found there.
        "musixmatch" => "MUSIXMATCH",
        other => other,
    }
}

fn accepts(wanted: LyricsType, found: LyricsType) -> bool {
    wanted == LyricsType::Any
        || wanted == found
        || (wanted == LyricsType::Synced && found == LyricsType::EnhancedSynced)
}

fn js_trim(text: &str) -> &str {
    text.trim_matches(is_js_whitespace)
}

/// The lyrics last found, which translation and romanization work on.
#[derive(Debug, Clone)]
pub struct LyricsSession {
    cached: Option<SongLyrics>,
    version: String,
}

impl Default for LyricsSession {
    fn default() -> Self {
        Self::with_version(APP_VERSION)
    }
}

impl LyricsSession {
    /// A session that writes `version` into the `[ve:...]` header of translated lyrics.
    pub fn with_version(version: impl Into<String>) -> Self {
        Self { cached: None, version: version.into() }
    }

    pub fn lyrics(&self) -> Option<&SongLyrics> {
        self.cached.as_ref()
    }

    /// Puts lyrics here as they are: the user's own, once the core has saved them.
    pub fn keep(&mut self, lyrics: SongLyrics) {
        self.cached = Some(lyrics);
    }

    /// Takes the core's answer for the song called `title`. Lyrics of another kind than `wanted` are
    /// not returned, and the ones here before stay; with no answer at all they go.
    pub fn found(&mut self, title: &str, wanted: LyricsType, stored: Option<StoredLyrics>) -> Option<&SongLyrics> {
        let Some(stored) = stored else {
            self.cached = None;
            return None;
        };
        let lyrics = parse_lyrics(&stored.text);
        let words = |line: &super::LyricLine| matches!(line.original_text, LyricsLineText::Words(_));
        let kind = if !lyrics.is_synced {
            LyricsType::UnSynced
        } else if lyrics.parsed_lyrics.iter().any(words) {
            LyricsType::EnhancedSynced
        } else {
            LyricsType::Synced
        };
        if !accepts(wanted, kind) {
            return None;
        }
        self.cached = Some(SongLyrics {
            title: title.to_owned(),
            source: source_name(&stored.source).to_owned(),
            lyrics_type: kind,
            link: None,
            lyrics,
            // Found lyrics are kept in the library, so every text the core returns works offline.
            is_offline_lyrics_available: true,
        });
        self.cached.as_ref()
    }

    /// Runs `step` over the lyrics here and tells the user how it went. A step that fails may have
    /// changed them already (the notice is what failed), as in 3.0.5.
    fn run<R: LyricsRepository + ?Sized>(
        &mut self,
        repository: &mut R,
        done: &str,
        failed: &str,
        step: impl FnOnce(&mut SongLyrics, &mut R) -> Result<(), String>,
    ) -> Option<&SongLyrics> {
        let lyrics = self.cached.as_mut()?;
        let result = step(lyrics, repository).and_then(|()| repository.send_message(LyricsMessage::code(done)));
        if let Err(error) = result {
            log::debug!("{failed}: {error}");
            if let Err(error) = repository.send_message(LyricsMessage::code(failed)) {
                log::warn!("the notice {failed} was not shown: {error}");
            }
            return None;
        }
        Some(lyrics)
    }

    /// Takes translations and romanization off.
    pub fn reset<R: LyricsRepository + ?Sized>(&mut self, repository: &mut R) -> Option<&SongLyrics> {
        let (done, failed) = ("RESET_CONVERTED_LYRICS_SUCCESS", "RESET_CONVERTED_LYRICS_FAILED");
        self.run(repository, done, failed, |song, _| {
            let lyrics = &mut song.lyrics;
            lyrics.is_romanized = false;
            lyrics.translated_languages = Some(Vec::new());
            lyrics.is_reset = true;
            lyrics.is_translated = false;
            for line in &mut lyrics.parsed_lyrics {
                line.romanized_text = Some(LyricsLineText::Plain(String::new()));
                line.translated_texts.clear();
            }
            Ok(())
        })
    }

    /// Adds a translation into `language` (empty: English). `translate` sends a text to the service
    /// ([`crate::net::translate_text`]) with the language to ask it for.
    pub fn translate<R: LyricsRepository + ?Sized>(
        &mut self,
        repository: &mut R,
        language: &str,
        translate: impl FnOnce(&str, &str) -> Result<TranslateOutput, TranslationError>,
    ) -> Option<&SongLyrics> {
        let version = self.version.clone();
        self.run(repository, "LYRICS_TRANSLATION_SUCCESS", "LYRICS_TRANSLATION_FAILED", |song, repository| {
            let lines: Vec<String> = song
                .lyrics
                .parsed_lyrics
                .iter()
                .map(|line| match &line.original_text {
                    LyricsLineText::Plain(text) => js_trim(text).to_owned(),
                    LyricsLineText::Words(words) => {
                        js_trim(&words.iter().map(|w| w.text.as_str()).collect::<Vec<_>>().join(" ")).to_owned()
                    }
                })
                .collect();
            let asked = if language.is_empty() { "auto" } else { language };
            let raw = translate(&lines.join("\n"), asked).map_err(|e| e.to_string())?.raw;
            let into = if language.is_empty() { "en" } else { language };
            add_translation(song, translated_lines(repository, raw, into)?, into, &version);
            Ok(())
        })
    }

    /// Writes Japanese lines in Latin letters.
    pub fn romanize<R: LyricsRepository + ?Sized>(&mut self, repository: &mut R) -> Option<&SongLyrics> {
        self.convert(repository, romanize::has_convertible_character, |text| Ok(romanize::convert_text(text)))
    }

    /// Writes Chinese lines in pinyin.
    pub fn to_pinyin<R: LyricsRepository + ?Sized>(&mut self, repository: &mut R) -> Option<&SongLyrics> {
        self.convert(repository, pinyin::has_convertible_character, |text| Ok(pinyin::convert_text(text)))
    }

    /// Writes Korean lines in Latin letters.
    pub fn to_romaja<R: LyricsRepository + ?Sized>(&mut self, repository: &mut R) -> Option<&SongLyrics> {
        self.convert(repository, romaja::has_convertible_character, |text| {
            romaja::convert_text(text).map_err(|e| e.to_string())
        })
    }

    fn convert<R: LyricsRepository + ?Sized>(
        &mut self,
        repository: &mut R,
        convertible: impl Fn(&str) -> bool,
        convert: impl Fn(&str) -> Result<String, String>,
    ) -> Option<&SongLyrics> {
        self.run(repository, "LYRICS_CONVERT_SUCCESS", "LYRICS_CONVERT_FAILED", |song, _| {
            // All of them first: a line that cannot be converted leaves the lyrics as they were.
            let converted = song
                .lyrics
                .parsed_lyrics
                .iter()
                .map(|line| converted(&line.original_text, &convertible, &convert))
                .collect::<Result<Vec<_>, _>>()?;
            for (line, text) in song.lyrics.parsed_lyrics.iter_mut().zip(converted) {
                if text != LyricsLineText::Plain(INSTRUMENTAL_LYRIC_IDENTIFIER.to_owned()) {
                    line.romanized_text = Some(text);
                }
            }
            song.lyrics.is_romanized = true;
            Ok(())
        })
    }
}

/// A line with every convertible part converted; empty when there is none.
fn converted(
    line: &LyricsLineText,
    convertible: &impl Fn(&str) -> bool,
    convert: &impl Fn(&str) -> Result<String, String>,
) -> Result<LyricsLineText, String> {
    let one = |text: &str| -> Result<String, String> {
        let text = if convertible(text) { convert(text)? } else { text.to_owned() };
        Ok(js_trim(&text).replace('\n', ""))
    };
    Ok(match line {
        LyricsLineText::Plain(text) if convertible(text) => LyricsLineText::Plain(one(text)?),
        LyricsLineText::Words(words) if words.iter().any(|word| convertible(&word.text)) => LyricsLineText::Words(
            words
                .iter()
                .map(|word| Ok(SyncedLyricsLineWord { text: one(&word.text)?, ..word.clone() }))
                .collect::<Result<_, String>>()?,
        ),
        _ => LyricsLineText::Plain(String::new()),
    })
}

/// The service's answer, a text a line. It answers a text already in the language asked for with
/// one sentence for all of it, which is told to the user and cut into lines.
fn translated_lines<R: LyricsRepository + ?Sized>(
    repository: &mut R,
    raw: RawTranslateResponse,
    into: &str,
) -> Result<Vec<String>, String> {
    let mut lines: Vec<String> = raw.sentences.into_iter().map(|sentence| sentence.trans).collect();
    if raw.src == into {
        let language = serde_json::json!({ "language": into });
        repository.send_message(LyricsMessage::with_data("LYRICS_TRANSLATION_TO_SAME_SOURCE_LANGUAGE", language))?;
        if let [only] = lines.as_slice() {
            lines = only.split('\n').map(str::to_owned).collect();
        }
    }
    Ok(lines)
}

/// Puts the translated lines beside the original ones, as 3.0.5 does: through an LRC text of all of
/// it, parsed again. That is why lyrics without times come back with every line at 0:00.
fn add_translation(song: &mut SongLyrics, translated: Vec<String>, into: &str, version: &str) {
    let meta = get_lrc_lyrics_metadata(song);
    for (line, text) in song.lyrics.parsed_lyrics.iter_mut().zip(translated) {
        let text = js_trim(&text);
        if text != INSTRUMENTAL_LYRIC_IDENTIFIER && line.original_text != LyricsLineText::Plain(text.to_owned()) {
            line.translated_texts.push(TranslatedLyricLine {
                lang: into.to_owned(),
                text: LyricsLineText::Plain(text.replace('\n', "")),
            });
        }
    }

    let mut lrc = vec![
        "[re:Nora (https://github.com/Sandakan/Nora)]".to_owned(),
        format!("[ve:{version}]"),
        format!("[ti:{}]", meta.title),
    ];
    let tags = [("ar", meta.artist), ("al", meta.album), ("lang", meta.lang), ("length", meta.length)];
    lrc.extend(tags.into_iter().filter_map(|(tag, value)| value.map(|value| format!("[{tag}:{value}]"))));
    lrc.extend(meta.offset.map(|offset| format!("[offset:{}]", format_js_number(offset))));
    lrc.extend(meta.copyright.map(|copyright| {
        let added = if copyright.contains(GOOGLE_TRANSLATE_COPYRIGHT) { "" } else { GOOGLE_TRANSLATE_COPYRIGHT };
        format!("[copyright:{copyright}.{added}]")
    }));
    lrc.extend(get_lrc_lyric_lines_from_parsed_lyrics(&song.lyrics.parsed_lyrics));

    let mut lyrics = parse_lyrics(&lrc.join("\n"));
    let mut romanized = song.lyrics.parsed_lyrics.iter_mut().map(|line| line.romanized_text.take());
    for line in &mut lyrics.parsed_lyrics {
        line.romanized_text = romanized.next().flatten();
    }
    lyrics.is_romanized = song.lyrics.is_romanized;
    song.lyrics = lyrics;
}
