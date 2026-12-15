//! Google Translate lyrics call (`apps/desktop/src/platform/core/net/translateText.ts`).
//!
//! Uses Google's `translate_a/single` `dj=1` endpoint via HTTP POST (`PrivacyEntry::Translation`).

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use thiserror::Error;

use super::build_env::BuildEnv;
use super::client::{
    HttpRequest, HttpResponse, HttpTransport, NetClient, PrivacyEntry, TransportError, build_url_with_query,
    encode_form_body,
};
use super::is_online::OnlineCheck;

const ENDPOINT: &str = "https://translate.googleapis.com/translate_a/single";

/// One translated sentence entry from Google Translate's `dj=1` response.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TranslatedSentence {
    pub trans: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub orig: Option<String>,
    /// Preserves additional fields (such as `backend`) returned on sentence objects.
    #[serde(flatten)]
    pub extra: BTreeMap<String, Value>,
}

/// Decomposed Google Translate response payload (`RawTranslateResponse`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RawTranslateResponse {
    /// Detected source language (or `"auto"` when the server omits or sends a non-string `src`).
    pub src: String,
    pub sentences: Vec<TranslatedSentence>,
}

/// Return shape of `translateText`: `{ raw: RawTranslateResponse }`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TranslateOutput {
    pub raw: RawTranslateResponse,
}

/// Failure from Google Translate (`TranslationError`).
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum TranslationError {
    #[error(transparent)]
    Transport(#[from] TransportError),
    #[error("Google Translate responded {status} {status_text}")]
    HttpStatus { status: u16, status_text: String },
    #[error("Google Translate returned a body that is not JSON")]
    InvalidJson(String),
    #[error("Google Translate returned no sentences")]
    NoSentences,
}

/// Builds the Google Translate POST request (pure; accounted under [`PrivacyEntry::Translation`]).
pub fn build_request(text: &str, target_language: &str) -> HttpRequest {
    let tl = if target_language.is_empty() { "auto" } else { target_language };
    let url = build_url_with_query(
        ENDPOINT,
        None,
        &[("client", "gtx"), ("dt", "t"), ("dj", "1"), ("sl", "auto"), ("tl", tl)],
    );
    let headers =
        vec![("Content-Type".to_owned(), "application/x-www-form-urlencoded;charset=utf-8".to_owned())];
    let body = encode_form_body(&[("q", text)]);
    HttpRequest::post(url, headers, body, PrivacyEntry::Translation)
}

/// Parses a Google Translate HTTP response (pure).
pub fn parse_response(response: &HttpResponse) -> Result<TranslateOutput, TranslationError> {
    if !response.is_ok() {
        return Err(TranslationError::HttpStatus {
            status: response.status,
            status_text: response.status_text.clone(),
        });
    }
    let payload: Value =
        serde_json::from_str(&response.body).map_err(|e| TranslationError::InvalidJson(e.to_string()))?;
    let Some(obj) = payload.as_object() else {
        return Err(TranslationError::NoSentences);
    };
    let Some(raw_sentences) = obj.get("sentences").and_then(Value::as_array) else {
        return Err(TranslationError::NoSentences);
    };
    let src = obj.get("src").and_then(Value::as_str).unwrap_or("auto").to_owned();
    let mut sentences = Vec::new();
    for entry in raw_sentences {
        // Keep only objects carrying a string `trans`, dropping trailing metadata/null entries.
        let Some(entry_obj) = entry.as_object() else { continue };
        if !entry_obj.get("trans").is_some_and(Value::is_string) {
            continue;
        }
        if let Ok(parsed) = serde_json::from_value::<TranslatedSentence>(entry.clone()) {
            sentences.push(parsed);
        }
    }
    Ok(TranslateOutput { raw: RawTranslateResponse { src, sentences } })
}

/// Translates `text` to `target_language` through `client` (enforcing the privacy and online gate).
pub fn translate_text<T: HttpTransport, O: OnlineCheck, E: BuildEnv>(
    client: &NetClient<T, O, E>,
    text: &str,
    target_language: &str,
) -> Result<TranslateOutput, TranslationError> {
    let request = build_request(text, target_language);
    let response = client.send(&request)?;
    parse_response(&response)
}
