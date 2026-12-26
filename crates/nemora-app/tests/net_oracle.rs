//! `nemora_app::net` against the web view's own code (3.0.5) in Node (`tools/oracle/net.ts`):
//! every network module, `didyoumean2` similarity replacement, MD5 `hashText`, `safeStorage`
//! encryption/decryption, Win32 path normalization/blacklist, and cache semantics verified
//! against saved service responses with no live network.

use std::cell::RefCell;

use nemora_app::net::{
    ArtworkPaths, Blacklist, DigestEncoding, FixedOnlineCheck, HashAlgorithm, HttpRequest, HttpResponse, HttpTransport,
    LastFmSongInfoError, MAIN_VITE_LAST_FM_API_KEY, MapBuildEnv, MetadataCache, NetClient, NetworkRepository,
    PaletteData, PrivacyEntry, PrivacyPolicy, SafeStorageError, SavableAlbum, SavableArtist, SavableSongData,
    SongMetadataSource, TransportError, compare, decrypt, encrypt, encrypt_with_iv, fetch_song_artworks_from_spotify,
    fetch_song_info_from_last_fm, fetch_song_metadata_from_internet_with_tz, first_closest_match,
    get_album_info_from_last_fm, get_artist_info_from_last_fm, get_artist_info_from_net, get_similar_tracks, hash_text,
    is_song_blacklisted, normalize_win32_path, scrypt_key, search_song_metadata_results_in_internet_with_tz,
    translate_text,
};
use serde_json::{Value, json};

fn expected() -> Value {
    let path = format!("{}/../../fixtures/synthetic/oracle/net-expected.json", env!("CARGO_MANIFEST_DIR"));
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

fn parse_saved_response(v: &Value) -> HttpResponse {
    HttpResponse {
        status: v["status"].as_u64().unwrap() as u16,
        status_text: v["statusText"].as_str().unwrap().to_owned(),
        body: v["body"].as_str().unwrap().to_owned(),
    }
}

fn request_to_json(req: &HttpRequest) -> Value {
    json!({
        "method": req.method.as_str(),
        "url": req.url,
        "headers": req.headers.iter().map(|(k, v)| json!([k, v])).collect::<Vec<_>>(),
        "body": req.body,
    })
}

/// Fake transport recording every outbound request and answering from saved JSON responses.
struct StubTransport<F> {
    handler: F,
    recorded: RefCell<Vec<HttpRequest>>,
}

impl<F> StubTransport<F>
where
    F: Fn(&HttpRequest) -> Result<HttpResponse, TransportError>,
{
    fn new(handler: F) -> Self {
        Self { handler, recorded: RefCell::new(Vec::new()) }
    }

    fn recorded(&self) -> Vec<HttpRequest> {
        self.recorded.borrow().clone()
    }
}

impl<F> HttpTransport for StubTransport<F>
where
    F: Fn(&HttpRequest) -> Result<HttpResponse, TransportError>,
{
    fn send(&self, request: &HttpRequest) -> Result<HttpResponse, TransportError> {
        self.recorded.borrow_mut().push(request.clone());
        (self.handler)(request)
    }
}

/// Fake transport that panics if any request slips past the privacy or offline gate.
struct PanicTransport;

impl HttpTransport for PanicTransport {
    fn send(&self, request: &HttpRequest) -> Result<HttpResponse, TransportError> {
        panic!("gate failed to block request: {request:?}");
    }
}

fn assert_js_json_eq(left: &Value, right: &Value, context: &str) {
    // Exact JSON equality under JavaScript's single IEEE-754 number model: `serde_json` parses
    // `42` as `PosInt(42)` while serializing Rust `f64` `42.0` as `Float(42.0)`. Both are the
    // exact same IEEE-754 double (`to_bits` identical); any 1-ULP difference still fails.
    fn eq(a: &Value, b: &Value) -> bool {
        match (a, b) {
            (Value::Null, Value::Null) => true,
            (Value::Bool(x), Value::Bool(y)) => x == y,
            (Value::Number(x), Value::Number(y)) => match (x.as_f64(), y.as_f64()) {
                (Some(xf), Some(yf)) => xf.to_bits() == yf.to_bits(),
                _ => x == y,
            },
            (Value::String(x), Value::String(y)) => x == y,
            (Value::Array(x), Value::Array(y)) => x.len() == y.len() && x.iter().zip(y).all(|(u, v)| eq(u, v)),
            (Value::Object(x), Value::Object(y)) => {
                x.len() == y.len() && x.iter().all(|(k, v)| y.get(k).is_some_and(|w| eq(v, w)))
            }
            _ => false,
        }
    }
    assert!(eq(left, right), "{context}\n  port: {left}\n  view: {right}");
}

fn assert_requests_match(label: &str, actual: &[HttpRequest], expected: &Value, expected_privacy: PrivacyEntry) {
    let actual_json: Vec<Value> = actual.iter().map(request_to_json).collect();
    assert_eq!(Value::Array(actual_json), *expected, "{label}: recorded requests differ");
    for req in actual {
        assert_eq!(req.privacy, expected_privacy, "{label}: unexpected PrivacyEntry on {}", req.url);
    }
}

/// In-memory `NetworkRepository` mirroring `makeRepo` in `tools/oracle/net.ts`.
struct TestRepo {
    songs: Vec<SavableSongData>,
    albums: Vec<SavableAlbum>,
    artists: Vec<SavableArtist>,
    blacklist: Blacklist,
    palette: PaletteData,
    set_artists_calls: usize,
    events: Vec<Value>,
    generated_palette_urls: Vec<String>,
}

impl TestRepo {
    fn from_fixture(fixture: &Value, empty_artists: bool) -> Self {
        let songs: Vec<SavableSongData> = serde_json::from_value(fixture["songs"].clone()).unwrap();
        let albums: Vec<SavableAlbum> = serde_json::from_value(fixture["albums"].clone()).unwrap();
        let artists: Vec<SavableArtist> =
            if empty_artists { Vec::new() } else { serde_json::from_value(fixture["artists"].clone()).unwrap() };
        let blacklist: Blacklist = serde_json::from_value(fixture["blacklist"].clone()).unwrap();
        let palette: PaletteData = serde_json::from_value(fixture["palette"].clone()).unwrap();
        Self {
            songs,
            albums,
            artists,
            blacklist,
            palette,
            set_artists_calls: 0,
            events: Vec::new(),
            generated_palette_urls: Vec::new(),
        }
    }

    fn state_json(&self) -> Value {
        json!({
            "setArtistsCalls": self.set_artists_calls,
            "events": self.events,
            "generatedPaletteUrls": self.generated_palette_urls,
            "artistsOnlineArtworks": self.artists.iter().map(|a| json!({
                "artistId": a.artist_id,
                "onlineArtworkPaths": a.online_artwork_paths,
            })).collect::<Vec<_>>(),
        })
    }
}

impl NetworkRepository for TestRepo {
    fn get_songs(&self) -> Vec<SavableSongData> {
        self.songs.clone()
    }

    fn get_albums(&self) -> Vec<SavableAlbum> {
        self.albums.clone()
    }

    fn get_artists(&self) -> Vec<SavableArtist> {
        self.artists.clone()
    }

    fn set_artists(&mut self, artists: Vec<SavableArtist>) {
        self.set_artists_calls += 1;
        self.artists = artists;
    }

    fn get_user_data(&self) -> Value {
        json!({})
    }

    fn get_songs_outside_library(&self) -> Vec<Value> {
        Vec::new()
    }

    fn get_blacklist(&self) -> Blacklist {
        self.blacklist.clone()
    }

    fn get_song_artwork_path(&self, song_id: &str, is_artwork_available: bool) -> ArtworkPaths {
        ArtworkPaths {
            is_default_artwork: !is_artwork_available,
            artwork_path: if is_artwork_available {
                format!("nemora://artwork/{song_id}")
            } else {
                "default://song".to_owned()
            },
            optimized_artwork_path: if is_artwork_available {
                format!("nemora://artwork/{song_id}?opt=1")
            } else {
                "default://song".to_owned()
            },
        }
    }

    fn get_artist_artwork_path(&self, artwork_name: Option<&str>) -> ArtworkPaths {
        ArtworkPaths {
            is_default_artwork: artwork_name.is_none(),
            artwork_path: match artwork_name {
                Some(name) => format!("nemora://artist/{name}"),
                None => "default://artist".to_owned(),
            },
            optimized_artwork_path: match artwork_name {
                Some(name) => format!("nemora://artist/{name}?opt=1"),
                None => "default://artist".to_owned(),
            },
        }
    }

    fn get_album_artwork_path(&self, artwork_name: Option<&str>) -> ArtworkPaths {
        ArtworkPaths {
            is_default_artwork: artwork_name.is_none(),
            artwork_path: match artwork_name {
                Some(name) => format!("nemora://album/{name}"),
                None => "default://album".to_owned(),
            },
            optimized_artwork_path: match artwork_name {
                Some(name) => format!("nemora://album/{name}?opt=1"),
                None => "default://album".to_owned(),
            },
        }
    }

    fn get_selected_palette_data(&self, palette_id: Option<&str>) -> Option<PaletteData> {
        (palette_id == Some("pal-gk")).then(|| self.palette.clone())
    }

    fn generate_palette(&mut self, image_url: &str) -> Option<PaletteData> {
        self.generated_palette_urls.push(image_url.to_owned());
        Some(PaletteData {
            palette_id: format!("gen:{image_url}"),
            dark_muted: None,
            dark_vibrant: Some(nemora_app::net::PaletteSwatch {
                hsl: [0.1, 0.5, 0.3],
                hex: "#734426".to_owned(),
                population: 42.0,
            }),
            light_muted: None,
            light_vibrant: None,
            muted: None,
            vibrant: None,
        })
    }

    fn decrypt(&self, encrypted: &str) -> Result<String, SafeStorageError> {
        Ok(encrypted.to_owned())
    }

    fn emit_data_update(&mut self, data_type: &str, data: Option<&[String]>) {
        match data {
            Some(items) => self.events.push(json!({ "dataType": data_type, "data": items })),
            None => self.events.push(json!({ "dataType": data_type })),
        }
    }
}

fn hex_to_16(hex: &str) -> [u8; 16] {
    let mut out = [0u8; 16];
    for (i, slot) in out.iter_mut().enumerate() {
        *slot = u8::from_str_radix(&hex[i * 2..i * 2 + 2], 16).unwrap();
    }
    out
}

fn build_env_from_opt(api_key: Option<&str>) -> MapBuildEnv {
    match api_key {
        Some(key) => MapBuildEnv::new().with(MAIN_VITE_LAST_FM_API_KEY, key),
        None => MapBuildEnv::new(),
    }
}

#[test]
fn hash_text_matches_oracle() {
    let data = expected();
    let cases = data["hashText"].as_array().unwrap();
    assert!(cases.len() >= 30);
    for case in cases {
        let content = case["content"].as_str().unwrap();
        let algo = match case["algo"].as_str().unwrap() {
            "md5" => HashAlgorithm::Md5,
            "sha256" => HashAlgorithm::Sha256,
            "sha512" => HashAlgorithm::Sha512,
            other => panic!("unexpected algo {other}"),
        };
        let encoding = match case["encoding"].as_str().unwrap() {
            "hex" => DigestEncoding::Hex,
            "base64" => DigestEncoding::Base64,
            other => panic!("unexpected encoding {other}"),
        };
        let got = hash_text(content, algo, encoding);
        if case["ok"].as_bool().unwrap() {
            assert_eq!(got.unwrap(), case["output"].as_str().unwrap(), "content={content:?}");
        } else {
            assert_eq!(got.unwrap_err().to_string(), case["error"].as_str().unwrap());
        }
    }
}

#[test]
fn safe_storage_key_vectors_and_failures_match_oracle() {
    let data = expected();
    let ss = &data["safeStorage"];

    for vec_case in ss["keyVectors"].as_array().unwrap() {
        let secret = vec_case["secret"].as_str().unwrap();
        let want_hex = vec_case["keyHex"].as_str().unwrap();
        let key = scrypt_key(secret).unwrap();
        let got_hex: String = key.iter().map(|b| format!("{b:02x}")).collect();
        assert_eq!(got_hex, want_hex, "scrypt key mismatch for secret={secret:?}");
    }

    for fail in ss["failures"].as_array().unwrap() {
        let name = fail["name"].as_str().unwrap();
        let secret = fail["secret"].as_str().unwrap();
        let encrypted = fail["encrypted"].as_str().unwrap();
        assert_eq!(decrypt(secret, encrypted).is_ok(), fail["decryptOk"].as_bool().unwrap(), "failure {name}");
        assert_eq!(compare(secret, "a", encrypted), fail["compareResult"].as_bool().unwrap(), "compare {name}");
    }

    // Random IV encryption produces distinct ciphertexts that roundtrip back to the plaintext.
    let ct1 = encrypt("made-up-secret", "synthetic-token-123").unwrap();
    let ct2 = encrypt("made-up-secret", "synthetic-token-123").unwrap();
    assert_ne!(ct1, ct2);
    assert_eq!(decrypt("made-up-secret", &ct1).unwrap(), "synthetic-token-123");
    assert_eq!(decrypt("made-up-secret", &ct2).unwrap(), "synthetic-token-123");
}

#[test]
fn safe_storage_roundtrips_match_oracle() {
    let data = expected();
    for rt in data["safeStorage"]["roundtrips"].as_array().unwrap() {
        let secret = rt["secret"].as_str().unwrap();
        let iv = hex_to_16(rt["ivHex"].as_str().unwrap());
        let plaintext = rt["plaintext"].as_str().unwrap();
        let want_encrypted = rt["encrypted"].as_str().unwrap();

        let got_encrypted = encrypt_with_iv(secret, plaintext, iv).unwrap();
        assert_eq!(got_encrypted, want_encrypted, "encrypt mismatch for plaintext={plaintext:?}");

        let got_decrypted = decrypt(secret, want_encrypted).unwrap();
        assert_eq!(got_decrypted, rt["decrypted"].as_str().unwrap());
    }
}

#[test]
fn safe_storage_compare_matches_oracle() {
    let data = expected();
    for rt in data["safeStorage"]["roundtrips"].as_array().unwrap() {
        let secret = rt["secret"].as_str().unwrap();
        let plaintext = rt["plaintext"].as_str().unwrap();
        let want_encrypted = rt["encrypted"].as_str().unwrap();

        assert_eq!(compare(secret, plaintext, want_encrypted), rt["compareMatch"].as_bool().unwrap());
        assert_eq!(
            compare(secret, &format!("{plaintext}!"), want_encrypted),
            rt["compareWrongPlain"].as_bool().unwrap()
        );
        assert_eq!(
            compare(secret, plaintext, &want_encrypted.to_uppercase()),
            rt["compareUpperHex"].as_bool().unwrap()
        );
    }
}

#[test]
fn didyoumean2_similarity_matches_oracle() {
    let data = expected();
    let cases = data["similarity"].as_array().unwrap();
    assert!(cases.len() >= 150);

    let mut failures = Vec::new();
    for case in cases {
        let label = case["label"].as_str().unwrap();
        let input = case["input"].as_str().unwrap();
        let names = case["names"].as_array().unwrap();
        let candidates: Vec<(usize, Option<&str>)> = names.iter().enumerate().map(|(i, v)| (i, v.as_str())).collect();
        let got = first_closest_match(input, &candidates, |(_, name)| *name).map(|(idx, _)| *idx);
        let want = case["matchedIndex"].as_u64().map(|n| n as usize);
        if got != want {
            failures.push(format!("{label}: input={input:?} names={names:?} want={want:?} got={got:?}"));
        }
    }
    assert!(
        failures.is_empty(),
        "{} of {} similarity cases differ:\n{}",
        failures.len(),
        cases.len(),
        failures.iter().take(20).cloned().collect::<Vec<_>>().join("\n")
    );
}

#[test]
fn win32_paths_and_blacklist_match_oracle() {
    let data = expected();
    for case in data["paths"]["normalized"].as_array().unwrap() {
        let input = case["input"].as_str().unwrap();
        let want = case["output"].as_str().unwrap();
        assert_eq!(normalize_win32_path(input), want, "path={input:?}");
    }
    let blacklist: Blacklist = serde_json::from_value(data["repositoryFixture"]["blacklist"].clone()).unwrap();
    for case in data["paths"]["blacklistChecks"].as_array().unwrap() {
        let song_id = case["songId"].as_str().unwrap();
        let song_path = case["songPath"].as_str().unwrap();
        let want = case["isBlacklisted"].as_bool().unwrap();
        assert_eq!(is_song_blacklisted(&blacklist, song_id, song_path), want, "song={song_id} path={song_path}");
    }
}

#[test]
fn translate_text_matches_oracle() {
    let data = expected();
    for case in data["translateText"].as_array().unwrap() {
        let name = case["name"].as_str().unwrap();
        let text = case["text"].as_str().unwrap();
        let target_language = case["targetLanguage"].as_str().unwrap();
        let saved = parse_saved_response(&case["response"]);
        let transport = StubTransport::new(move |_| Ok(saved.clone()));
        let client =
            NetClient::with_parts(transport, FixedOnlineCheck(true), MapBuildEnv::new(), PrivacyPolicy::allow_all());

        let got = translate_text(&client, text, target_language);
        assert_requests_match(name, &client.transport().recorded(), &case["requests"], PrivacyEntry::Translation);

        if case["ok"].as_bool().unwrap() {
            assert_js_json_eq(
                &serde_json::to_value(got.unwrap()).unwrap(),
                &case["value"],
                &format!("translate {name}"),
            );
        } else {
            let err = got.unwrap_err();
            if case["errorName"].as_str() == Some("TranslationError") {
                assert_eq!(err.to_string(), case["errorMessage"].as_str().unwrap(), "translate error {name}");
            }
        }
    }
}

#[test]
fn spotify_artworks_matches_oracle() {
    let data = expected();
    for case in data["spotifyArtworks"].as_array().unwrap() {
        let name = case["name"].as_str().unwrap();
        let song_id = case["spotifySongId"].as_str().unwrap();
        let saved = parse_saved_response(&case["response"]);
        let transport = StubTransport::new(move |_| Ok(saved.clone()));
        let client =
            NetClient::with_parts(transport, FixedOnlineCheck(true), MapBuildEnv::new(), PrivacyPolicy::allow_all());

        let got = fetch_song_artworks_from_spotify(&client, song_id);
        assert_requests_match(name, &client.transport().recorded(), &case["requests"], PrivacyEntry::TagSearch);
        assert_js_json_eq(&serde_json::to_value(got).unwrap(), &case["value"], &format!("spotifyArtworks {name}"));
    }
}

#[test]
fn lastfm_song_info_matches_oracle() {
    let data = expected();
    for case in data["lastFmSongInfo"].as_array().unwrap() {
        let name = case["name"].as_str().unwrap();
        let online = case["online"].as_bool().unwrap();
        let env = build_env_from_opt(case["apiKey"].as_str());
        let title = case["songTitle"].as_str().unwrap();
        let artists: Vec<String> =
            case["artistNames"].as_array().unwrap().iter().map(|v| v.as_str().unwrap().to_owned()).collect();
        let saved = parse_saved_response(&case["response"]);
        let transport = StubTransport::new(move |_| Ok(saved.clone()));
        let client = NetClient::with_parts(transport, FixedOnlineCheck(online), env, PrivacyPolicy::allow_all());

        let got = fetch_song_info_from_last_fm(&client, title, &artists);
        assert_requests_match(name, &client.transport().recorded(), &case["requests"], PrivacyEntry::Pages);

        if case["ok"].as_bool().unwrap() {
            assert_js_json_eq(
                &serde_json::to_value(got.unwrap()).unwrap(),
                &case["value"],
                &format!("lastFmSongInfo {name}"),
            );
        } else {
            let err = got.unwrap_err();
            if !online {
                assert_eq!(err, LastFmSongInfoError::NoNetworkConnection, "lastFmSongInfo {name}");
            }
        }
    }
}

#[test]
fn lastfm_artist_info_matches_oracle() {
    let data = expected();
    for case in data["lastFmArtistInfo"].as_array().unwrap() {
        let name = case["name"].as_str().unwrap();
        let online = case["online"].as_bool().unwrap();
        let env = build_env_from_opt(case["apiKey"].as_str());
        let artist_name = case["artistName"].as_str().unwrap();
        let saved = parse_saved_response(&case["response"]);
        let transport = StubTransport::new(move |_| Ok(saved.clone()));
        let client = NetClient::with_parts(transport, FixedOnlineCheck(online), env, PrivacyPolicy::allow_all());

        let got = get_artist_info_from_last_fm(&client, artist_name);
        assert_requests_match(name, &client.transport().recorded(), &case["requests"], PrivacyEntry::Pages);

        if case["ok"].as_bool().unwrap() {
            assert_js_json_eq(
                &serde_json::to_value(got.unwrap()).unwrap(),
                &case["value"],
                &format!("lastFmArtistInfo {name}"),
            );
        } else {
            assert!(got.is_err(), "lastFmArtistInfo {name} should fail");
        }
    }
}

#[test]
fn lastfm_album_info_matches_oracle() {
    let data = expected();
    for case in data["lastFmAlbumInfo"].as_array().unwrap() {
        let name = case["name"].as_str().unwrap();
        let online = case["online"].as_bool().unwrap();
        let env = build_env_from_opt(case["apiKey"].as_str());
        let album_id = case["albumId"].as_str().unwrap();
        let saved = parse_saved_response(&case["response"]);
        let repo = TestRepo::from_fixture(&data["repositoryFixture"], false);
        let transport = StubTransport::new(move |_| Ok(saved.clone()));
        let client = NetClient::with_parts(transport, FixedOnlineCheck(online), env, PrivacyPolicy::allow_all());

        let got = get_album_info_from_last_fm(&client, &repo, album_id);
        assert_requests_match(name, &client.transport().recorded(), &case["requests"], PrivacyEntry::Pages);
        assert_js_json_eq(&serde_json::to_value(got).unwrap(), &case["value"], &format!("lastFmAlbumInfo {name}"));
    }
}

#[test]
fn lastfm_similar_tracks_matches_oracle() {
    let data = expected();
    for case in data["lastFmSimilarTracks"].as_array().unwrap() {
        let name = case["name"].as_str().unwrap();
        let online = case["online"].as_bool().unwrap();
        let env = build_env_from_opt(case["apiKey"].as_str());
        let song_id = case["songId"].as_str().unwrap();
        let saved = parse_saved_response(&case["response"]);
        let repo = TestRepo::from_fixture(&data["repositoryFixture"], false);
        let transport = StubTransport::new(move |_| Ok(saved.clone()));
        let client = NetClient::with_parts(transport, FixedOnlineCheck(online), env, PrivacyPolicy::allow_all());

        let got = get_similar_tracks(&client, &repo, song_id);
        assert_requests_match(name, &client.transport().recorded(), &case["requests"], PrivacyEntry::Pages);
        assert_js_json_eq(&serde_json::to_value(got).unwrap(), &case["value"], &format!("lastFmSimilarTracks {name}"));
    }
}

#[test]
fn artist_info_from_net_matches_oracle() {
    let data = expected();
    for case in data["artistInfoFromNet"].as_array().unwrap() {
        let name = case["name"].as_str().unwrap();
        let online = case["online"].as_bool().unwrap();
        let env = build_env_from_opt(case["apiKey"].as_str());
        let empty_repo = case["emptyRepo"].as_bool().unwrap_or(false);
        let artist_id = case["artistId"].as_str().unwrap();
        let deezer_res = parse_saved_response(&case["deezerResponse"]);
        let lastfm_res = parse_saved_response(&case["lastFmResponse"]);
        let mut repo = TestRepo::from_fixture(&data["repositoryFixture"], empty_repo);

        let transport = StubTransport::new(move |req| {
            if req.url.starts_with("https://api.deezer.com/") {
                Ok(deezer_res.clone())
            } else if req.url.starts_with("http://ws.audioscrobbler.com/") {
                Ok(lastfm_res.clone())
            } else {
                panic!("unexpected URL: {}", req.url);
            }
        });
        let client = NetClient::with_parts(transport, FixedOnlineCheck(online), env, PrivacyPolicy::allow_all());

        let got = get_artist_info_from_net(&client, &mut repo, artist_id);
        assert_requests_match(name, &client.transport().recorded(), &case["requests"], PrivacyEntry::Pages);
        assert_eq!(repo.state_json(), case["repoState"], "artistInfoFromNet repoState {name}");

        if case["ok"].as_bool().unwrap() {
            assert_js_json_eq(
                &serde_json::to_value(got.unwrap()).unwrap(),
                &case["value"],
                &format!("artistInfoFromNet {name}"),
            );
        } else {
            assert!(got.is_err(), "artistInfoFromNet {name} should fail");
        }
    }
}

#[test]
fn song_metadata_search_cache_and_deezer_track_match_oracle() {
    let data = expected();
    let tz_offset = data["meta"]["tzOffsetMin"].as_i64().unwrap() as i32;
    let mut cache = MetadataCache::new();

    let searches = data["metadataSearch"].as_array().unwrap();
    let cache_probes = data["metadataCacheAfterSearch"].as_array().unwrap();
    assert_eq!(searches.len(), cache_probes.len());

    for (case, probe) in searches.iter().zip(cache_probes.iter()) {
        let name = case["name"].as_str().unwrap();
        let env = build_env_from_opt(case["apiKey"].as_str());
        let title = case["songTitle"].as_str().unwrap();
        let artists_opt: Option<Vec<String>> =
            case["songArtists"].as_array().map(|arr| arr.iter().map(|v| v.as_str().unwrap().to_owned()).collect());
        let itunes_res = parse_saved_response(&case["itunesResponse"]);
        let deezer_res = parse_saved_response(&case["deezerResponse"]);
        let lastfm_res = parse_saved_response(&case["lastFmResponse"]);

        let transport = StubTransport::new(move |req| {
            if req.url.starts_with("https://itunes.apple.com/") {
                Ok(itunes_res.clone())
            } else if req.url.starts_with("https://api.deezer.com/") {
                Ok(deezer_res.clone())
            } else if req.url.starts_with("http://ws.audioscrobbler.com/") {
                Ok(lastfm_res.clone())
            } else {
                panic!("unexpected URL: {}", req.url);
            }
        });
        let client = NetClient::with_parts(transport, FixedOnlineCheck(true), env, PrivacyPolicy::allow_all());

        let got = search_song_metadata_results_in_internet_with_tz(
            &client,
            &mut cache,
            title,
            artists_opt.as_deref(),
            tz_offset,
        );
        assert_requests_match(name, &client.transport().recorded(), &case["requests"], PrivacyEntry::TagSearch);

        if case["ok"].as_bool().unwrap() {
            assert_js_json_eq(
                &serde_json::to_value(got.unwrap()).unwrap(),
                &case["value"],
                &format!("metadataSearch {name}"),
            );
        } else {
            assert!(got.is_err(), "metadataSearch {name} should fail");
        }

        // Cache lookups must never touch the network (even with a panicking transport).
        let cache_client = NetClient::with_parts(
            PanicTransport,
            FixedOnlineCheck(false),
            MapBuildEnv::new(),
            PrivacyPolicy::deny_all(),
        );
        assert_js_json_eq(
            &serde_json::to_value(fetch_song_metadata_from_internet_with_tz(
                &cache_client,
                &cache,
                SongMetadataSource::Itunes,
                "1440857781",
                tz_offset,
            ))
            .unwrap(),
            &probe["itunesHit"],
            &format!("cache itunesHit after {name}"),
        );
        assert_js_json_eq(
            &serde_json::to_value(fetch_song_metadata_from_internet_with_tz(
                &cache_client,
                &cache,
                SongMetadataSource::Itunes,
                "does-not-exist",
                tz_offset,
            ))
            .unwrap(),
            &probe["itunesMiss"],
            &format!("cache itunesMiss after {name}"),
        );
        assert_js_json_eq(
            &serde_json::to_value(fetch_song_metadata_from_internet_with_tz(
                &cache_client,
                &cache,
                SongMetadataSource::LastFm,
                "Звезда по имени Солнце",
                tz_offset,
            ))
            .unwrap(),
            &probe["lastFmHit"],
            &format!("cache lastFmHit after {name}"),
        );
        assert_js_json_eq(
            &serde_json::to_value(fetch_song_metadata_from_internet_with_tz(
                &cache_client,
                &cache,
                SongMetadataSource::LastFm,
                "No Album Name",
                tz_offset,
            ))
            .unwrap(),
            &probe["lastFmEmptyAlbum"],
            &format!("cache lastFmEmptyAlbum after {name}"),
        );
    }

    for case in data["deezerTrackFetch"].as_array().unwrap() {
        let name = case["name"].as_str().unwrap();
        let source_id = case["sourceId"].as_str().unwrap();
        let saved = parse_saved_response(&case["response"]);
        let transport = StubTransport::new(move |_| Ok(saved.clone()));
        let client =
            NetClient::with_parts(transport, FixedOnlineCheck(true), MapBuildEnv::new(), PrivacyPolicy::allow_all());

        let got = fetch_song_metadata_from_internet_with_tz(
            &client,
            &cache,
            SongMetadataSource::Deezer,
            source_id,
            tz_offset,
        );
        assert_requests_match(name, &client.transport().recorded(), &case["requests"], PrivacyEntry::TagSearch);
        assert_js_json_eq(&serde_json::to_value(got).unwrap(), &case["value"], &format!("deezerTrackFetch {name}"));
    }
}

#[test]
fn privacy_entry_list_matches_settings_privacy_prompt() {
    // Matches `GROUPS` in apps/desktop-native/src/prompts/privacy.rs.
    let keys: Vec<&str> = PrivacyEntry::ALL.into_iter().map(PrivacyEntry::key).collect();
    assert_eq!(
        keys,
        [
            "updates",
            "lyrics",
            "pages",
            "artistPictures",
            "tagSearch",
            "translation",
            "autoEq",
            "agents",
            "spotify",
            "discord",
            "sync"
        ]
    );
    for entry in PrivacyEntry::ALL {
        assert_eq!(PrivacyEntry::from_key(entry.key()), Some(entry));
    }
    assert_eq!(PrivacyEntry::from_key("unknown"), None);
}

#[test]
fn gate_blocks_every_request_when_privacy_forbids_or_offline() {
    let data = expected();
    let env = MapBuildEnv::new().with(MAIN_VITE_LAST_FM_API_KEY, "TEST_LASTFM_KEY");

    for (online, privacy) in [(true, PrivacyPolicy::deny_all()), (false, PrivacyPolicy::allow_all())] {
        let client = NetClient::with_parts(PanicTransport, FixedOnlineCheck(online), env.clone(), privacy);
        let mut repo = TestRepo::from_fixture(&data["repositoryFixture"], false);
        let mut cache = MetadataCache::new();

        assert!(translate_text(&client, "hello", "ru").is_err());
        assert!(fetch_song_artworks_from_spotify(&client, "track123").is_none());
        assert!(fetch_song_info_from_last_fm(&client, "Song", &["Artist".to_owned()]).is_err());
        assert!(get_artist_info_from_last_fm(&client, "Кино").is_err());
        assert!(get_album_info_from_last_fm(&client, &repo, "alb-gk").is_none());
        assert!(get_similar_tracks(&client, &repo, "song-gk").is_none());
        assert!(get_artist_info_from_net(&client, &mut repo, "art-kino").is_err());
        assert!(search_song_metadata_results_in_internet_with_tz(&client, &mut cache, "Song", Some(&[]), 0).is_err());
        assert!(
            fetch_song_metadata_from_internet_with_tz(&client, &cache, SongMetadataSource::Deezer, "42", 0).is_none()
        );
    }

    // Per-entry privacy restriction blocks only the disabled category while allowing others.
    let no_translation = PrivacyPolicy::allow_all().with_entry(PrivacyEntry::Translation, false);
    let gated_client =
        NetClient::with_parts(PanicTransport, FixedOnlineCheck(true), env.clone(), no_translation.clone());
    assert!(matches!(
        translate_text(&gated_client, "hello", "en"),
        Err(nemora_app::net::TranslationError::Transport(TransportError::ForbiddenByPrivacy(
            PrivacyEntry::Translation
        )))
    ));
    assert!(no_translation.allows(PrivacyEntry::Pages));
    assert!(no_translation.allows(PrivacyEntry::TagSearch));
    assert!(!no_translation.allows(PrivacyEntry::Translation));
}

#[test]
fn pure_build_and_parse_work_without_transport_and_date_tz_is_exact() {
    use nemora_app::net::{
        UreqTransport, build_deezer_artist_search_request, build_spotify_artworks_request, build_translate_request,
        parse_deezer_artist_search_response, parse_js_date_year, parse_spotify_artworks_response,
        parse_translate_response,
    };

    // Pure build + parse without any transport (the shadow-comparison seam).
    let req = build_translate_request("Привет", "en");
    assert_eq!(req.privacy, PrivacyEntry::Translation);
    let res = HttpResponse {
        status: 200,
        status_text: "OK".to_owned(),
        body: r#"{"src":"ru","sentences":[{"trans":"Hello","orig":"Привет"}]}"#.to_owned(),
    };
    let parsed = parse_translate_response(&res).unwrap();
    assert_eq!(parsed.raw.src, "ru");
    assert_eq!(parsed.raw.sentences[0].trans, "Hello");

    let spot_req = build_spotify_artworks_request("id/1");
    assert_eq!(spot_req.privacy, PrivacyEntry::TagSearch);
    assert!(spot_req.url.ends_with("id%2F1"));
    let spot_res = HttpResponse {
        status: 200,
        status_text: "OK".to_owned(),
        body: r#"{"album":{"images":[{"url":"https://i.scdn.co/a","width":640}]}}"#.to_owned(),
    };
    let art = parse_spotify_artworks_response(&spot_res).unwrap();
    assert_eq!(art.high_res_artwork_url, "https://i.scdn.co/a");
    assert_eq!(art.low_res_artwork_url, "https://i.scdn.co/a");

    let dz_req = build_deezer_artist_search_request("Daft Punk");
    assert_eq!(dz_req.url, "https://api.deezer.com/search/artist?q=Daft+Punk");
    let dz_res =
        HttpResponse { status: 200, status_text: "OK".to_owned(), body: r#"{"data":[],"total":0}"#.to_owned() };
    assert!(parse_deezer_artist_search_response(&dz_res).is_empty());

    // Timezone-aware year parsing mirrors JavaScript `new Date(iso).getFullYear()`.
    assert_eq!(parse_js_date_year("2019-12-31T23:00:00Z", 0), Some(2019));
    assert_eq!(parse_js_date_year("2019-12-31T23:00:00Z", 120), Some(2020));
    assert_eq!(parse_js_date_year("2020-01-01", -300), Some(2019));
    assert_eq!(parse_js_date_year("2020-01-01", 0), Some(2020));
    assert_eq!(parse_js_date_year("not-a-date", 0), None);

    // Production UreqTransport and UserData policy construct cleanly without touching the network.
    let _transport = UreqTransport::new();
    let policy = PrivacyPolicy::from_user_data(&json!({}));
    for entry in PrivacyEntry::ALL {
        assert!(policy.allows(entry));
    }
}
