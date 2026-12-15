//! `nemora_app::lyrics` against the web view's `platform/core/lyrics/**` (`tools/oracle/app-lyrics.ts`
//! and the workflow of `tools/oracle/romanize.ts`): paths, the `.lrc` text, the lyrics on screen and
//! their cache, translation with saved answers, the three romanizations, the language.

use std::cell::RefCell;

use nemora_app::{
    lyrics::{
        LyricsMessage, LyricsRepository, LyricsRequestType, LyricsSession, LyricsType, SongLyrics, StoredLyrics,
        asks_network, lrc, parse_lyrics, path_utils, to_lrc,
    },
    net::{
        FixedOnlineCheck, HttpRequest, HttpResponse, HttpTransport, MapBuildEnv, NetClient, PrivacyEntry,
        PrivacyPolicy, TransportError, translate_text,
    },
};
use serde_json::{Value, json};

const VERSION: &str = "3.0.6-stable";

fn fixture(name: &str) -> Value {
    let path = format!("{}/../../fixtures/synthetic/oracle/{name}-expected.json", env!("CARGO_MANIFEST_DIR"));
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

/// Every number as a float, and without `convertedLyrics`, a field of the parser nothing reads.
fn plain(value: &Value) -> Value {
    match value {
        Value::Number(n) => json!(n.as_f64()),
        Value::Array(items) => items.iter().map(plain).collect(),
        Value::Object(fields) => {
            fields.iter().filter(|(k, _)| *k != "convertedLyrics").map(|(k, v)| (k.clone(), plain(v))).collect()
        }
        other => other.clone(),
    }
}

fn same(ours: &impl serde::Serialize, web: &Value, what: &str) {
    assert_eq!(plain(&serde_json::to_value(ours).unwrap()), plain(web), "{what}");
}

#[derive(Default)]
struct Repository {
    folder: Option<String>,
    /// The first notice with this code fails, as an exception in the web view.
    fails_on: Option<&'static str>,
    messages: Vec<LyricsMessage>,
    written: Vec<Value>,
}

impl LyricsRepository for Repository {
    fn custom_lrc_save_location(&self) -> Option<String> {
        self.folder.clone()
    }

    fn write_text_file(&mut self, path: &str, contents: &str) -> Result<(), String> {
        self.written.push(json!({ "path": path, "contents": contents }));
        Ok(())
    }

    fn send_message(&mut self, message: LyricsMessage) -> Result<(), String> {
        if self.fails_on.take_if(|code| *code == message.message_code).is_some() {
            return Err("injected".into());
        }
        self.messages.push(message);
        Ok(())
    }
}

fn stored(value: &Value) -> Option<StoredLyrics> {
    serde_json::from_value(value.clone()).unwrap()
}

fn session(title: &str, value: &Value) -> LyricsSession {
    let mut session = LyricsSession::with_version(VERSION);
    session.found(title, LyricsType::Any, stored(value));
    session
}

#[test]
fn paths() {
    let expected = &fixture("app-lyrics")["pathUtils"];
    for case in expected["primitives"].as_array().unwrap() {
        let input = case["input"].as_str().unwrap();
        let ours = json!({
            "input": input,
            "basename": path_utils::basename(input),
            "dirname": path_utils::dirname(input),
            "extname": path_utils::extname(input),
        });
        assert_eq!(&ours, case);
    }
    for case in expected["joinCases"].as_array().unwrap() {
        let joined = path_utils::join(case["left"].as_str().unwrap(), case["right"].as_str().unwrap());
        assert_eq!(joined, case["output"], "{case}");
    }
    for case in ["stripWin32", "stripLinux"].iter().flat_map(|key| expected[key].as_array().unwrap()) {
        let path = path_utils::remove_default_app_protocol_from_file_path_for_platform(
            case["input"].as_str().unwrap(),
            case["isLinux"].as_bool().unwrap(),
        );
        assert_eq!(path, case["output"], "{case}");
    }
}

#[test]
fn lrc_text_and_file() {
    for case in fixture("app-lyrics")["lrc"].as_array().unwrap() {
        let name = case["name"].as_str().unwrap();
        let song: SongLyrics = serde_json::from_value(case["songLyrics"].clone()).unwrap();
        same(&lrc::get_lrc_lyrics_metadata(&song), &case["metadata"], name);
        same(&lrc::get_lrc_lyric_lines_from_parsed_lyrics(&song.lyrics.parsed_lyrics), &case["lrcLines"], name);
        assert_eq!(to_lrc(&song), case["toLrc"], "{name}");

        let mut repository =
            Repository { folder: case["customDir"].as_str().map(str::to_owned), ..Repository::default() };
        let path = case["songPath"].as_str().unwrap();
        lrc::save_lyrics_to_lrc_file_with_version(&mut repository, path, &song, VERSION).unwrap();
        same(&repository.written, &case["written"], name);
    }
}

#[test]
fn lyrics_on_screen() {
    let expected = &fixture("app-lyrics")["getAndReset"];
    let title = expected["track"]["songTitle"].as_str().unwrap();
    let mut session = LyricsSession::with_version(VERSION);
    for step in expected["getSteps"].as_array().unwrap() {
        let name = step["name"].as_str().unwrap();
        let request: LyricsRequestType = serde_json::from_value(step["requestType"].clone()).unwrap();
        let network = asks_network(request, step["online"].as_bool().unwrap());
        assert_eq!(network, step["ipcCalls"][0]["args"]["network"], "{name}");

        let wanted: LyricsType = serde_json::from_value(step["lyricsType"].clone()).unwrap();
        same(&session.found(title, wanted, stored(&step["stored"])), &step["result"], name);
        same(&session.lyrics(), &step["cachedAfter"], name);
    }
}

#[test]
fn reset() {
    let expected = fixture("app-lyrics");
    let cases = expected["getAndReset"]["resetCases"].as_array().unwrap();
    // The fixture took the first case's cache after all three, when it was no longer empty.
    let mut repository = Repository::default();
    let mut empty = LyricsSession::with_version(VERSION);
    same(&empty.reset(&mut repository), &cases[0]["result"], "empty");
    same(&repository.messages, &cases[0]["messages"], "empty");
    assert_eq!(empty.lyrics(), None);

    let text = cases[1]["result"]["lyrics"]["unparsedLyrics"].as_str().unwrap();
    let mut session = session(
        cases[1]["result"]["title"].as_str().unwrap(),
        &json!({ "text": text, "source": "lrclib", "synced": true }),
    );
    session.romanize(&mut Repository::default()).unwrap();
    for (case, fails_on) in [(&cases[1], None), (&cases[2], Some("RESET_CONVERTED_LYRICS_SUCCESS"))] {
        let name = case["name"].as_str().unwrap();
        let mut repository = Repository { fails_on, ..Repository::default() };
        same(&session.reset(&mut repository), &case["result"], name);
        same(&repository.messages, &case["messages"], name);
        same(&session.lyrics(), &case["cachedAfter"], name);
    }
}

/// Answers every request with one saved response.
struct Saved<'a> {
    response: HttpResponse,
    requests: &'a RefCell<Vec<HttpRequest>>,
}

impl HttpTransport for Saved<'_> {
    fn send(&self, request: &HttpRequest) -> Result<HttpResponse, TransportError> {
        self.requests.borrow_mut().push(request.clone());
        Ok(self.response.clone())
    }
}

#[test]
fn translation() {
    for case in fixture("app-lyrics")["translate"].as_array().unwrap() {
        let name = case["name"].as_str().unwrap();
        let mut session = session("Translate Track", &case["initialStored"]);
        if let Some(lines) = case["preRomanized"].as_array() {
            let mut song = session.lyrics().unwrap().clone();
            song.lyrics.is_romanized = true;
            for (line, text) in song.lyrics.parsed_lyrics.iter_mut().zip(lines) {
                line.romanized_text = serde_json::from_value(text.clone()).unwrap();
            }
            session.keep(song);
        }

        let requests = RefCell::new(Vec::new());
        let response = HttpResponse {
            status: case["response"]["status"].as_u64().unwrap() as u16,
            status_text: case["response"]["statusText"].as_str().unwrap().to_owned(),
            body: case["response"]["body"].as_str().unwrap().to_owned(),
        };
        let client = NetClient::with_parts(
            Saved { response, requests: &requests },
            FixedOnlineCheck(true),
            MapBuildEnv::new(),
            PrivacyPolicy::allow_all(),
        );
        let mut repository = Repository::default();
        let language = case["languageCode"].as_str().unwrap();
        let result = session.translate(&mut repository, language, |text, into| translate_text(&client, text, into));
        same(&result, &case["result"], name);
        same(&repository.messages, &case["messages"], name);
        same(&session.lyrics(), &case["cachedAfter"], name);

        let sent: Vec<Value> = requests
            .borrow()
            .iter()
            .map(|r| {
                assert_eq!(r.privacy, PrivacyEntry::Translation);
                json!({ "method": r.method.as_str(), "url": r.url, "headers": r.headers, "body": r.body })
            })
            .collect();
        same(&sent, &case["requests"], name);
    }
}

#[test]
fn romanization_of_the_lyrics_on_screen() {
    type Convert = fn(&mut LyricsSession, &mut Repository) -> Option<SongLyrics>;
    let app = fixture("app-lyrics");
    let japanese = fixture("romanize");
    let workflows: [(&Value, Convert); 3] = [
        (&app["convertWorkflow"]["romajaWorkflow"], |s, r| s.to_romaja(r).cloned()),
        (&app["convertWorkflow"]["pinyinWorkflow"], |s, r| s.to_pinyin(r).cloned()),
        (&japanese["romanizeWorkflow"], |s, r| s.romanize(r).cloned()),
    ];
    for (cases, convert) in workflows {
        for case in cases.as_array().unwrap() {
            let name = case["name"].as_str().unwrap();
            let title = case["cachedAfter"]["title"].as_str().unwrap_or_default();
            let mut session = session(title, &case["stored"]);
            let mut repository = Repository::default();
            let result = convert(&mut session, &mut repository);
            same(&result, &case["result"], name);
            same(&repository.messages, &case["messages"], name);
            same(&session.lyrics(), &case["cachedAfter"], name);
        }
    }
}

#[test]
fn language_of_a_text() {
    for case in fixture("app-lyrics")["languageDetection"].as_array().unwrap() {
        let ours = parse_lyrics(case["input"].as_str().unwrap()).original_language;
        assert_eq!(json!(ours), case["originalLanguage"], "{}", case["input"]);
    }
}
