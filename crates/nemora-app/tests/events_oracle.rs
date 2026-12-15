//! `nemora_app::events` against the web view's `dataUpdateBatches.ts` (3.0.5) in Node
//! (`tools/oracle/events.ts`): every data type alone and 500 random batches with every page's
//! decision, and 300 random lives of a loader.

use nemora_app::events::{Batch, DataUpdate, HomeRefresh, Loader, Run};
use serde_json::{Value, json};

fn expected() -> Value {
    let path = format!("{}/../../fixtures/synthetic/oracle/events-expected.json", env!("CARGO_MANIFEST_DIR"));
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

fn texts(value: &Value) -> Vec<String> {
    value.as_array().unwrap().iter().map(|v| v.as_str().unwrap().to_owned()).collect()
}

fn named(flags: &[(&str, bool)]) -> Vec<String> {
    flags.iter().filter(|(_, on)| *on).map(|(name, _)| (*name).to_owned()).collect()
}

fn decisions(batch: &Batch) -> Value {
    let flags = [
        ("songsStructural", batch.songs_structural),
        ("songLikes", batch.song_likes),
        ("songListening", batch.song_listening),
        ("songLyrics", batch.song_lyrics),
        ("blacklist", batch.blacklist),
        ("artists", batch.artists),
        ("albums", batch.albums),
        ("genres", batch.genres),
        ("playlistsGeneral", batch.playlists_general),
        ("playlistsCatalog", batch.playlists_catalog),
        ("playlistItems", batch.playlist_items),
        ("playlistHistory", batch.playlist_history),
        ("playlistFavorites", batch.playlist_favorites),
        ("playlistRediscover", batch.playlist_rediscover),
        ("musicFolders", batch.music_folders),
        ("queue", batch.queue),
    ];
    let sorts = [
        "aToZ",
        "dateAddedAscending",
        "allTimeMostListened",
        "allTimeLeastListened",
        "monthlyMostListened",
        "monthlyLeastListened",
    ];
    let playlists = ["History", "Favorites", "Rediscover", "p1", "p2"];
    let HomeRefresh { latest, recent, loved, recent_artists_only, loved_artists_only } = batch.refreshes_home();
    json!({
        "rawTypes": batch.kinds(),
        "targets": batch.playlist_targets,
        "flags": named(&flags),
        "songsPage": sorts.iter().filter(|s| batch.refreshes_songs(s)).collect::<Vec<_>>(),
        "playlist": playlists.iter().filter(|p| batch.refreshes_playlist(p)).collect::<Vec<_>>(),
        "playlistsPage": batch.refreshes_playlists(),
        "home": named(&[
            ("latest", latest),
            ("recent", recent),
            ("loved", loved),
            ("recentArtistsOnly", recent_artists_only),
            ("lovedArtistsOnly", loved_artists_only),
        ]),
        "artistsPage": batch.artists,
        "albumsPage": batch.albums,
        "genresPage": batch.genres,
        "currentQueue": batch.refreshes_queue(),
    })
}

#[test]
fn every_batch_refreshes_what_the_view_refreshes() {
    let data = expected();
    let cases = data["batches"].as_array().unwrap();
    assert!(cases.len() > 500);
    for case in cases {
        let updates: Vec<DataUpdate> = case["events"]
            .as_array()
            .unwrap()
            .iter()
            .map(|event| DataUpdate { kind: event["dataType"].as_str().unwrap().to_owned(), ids: texts(&event["ids"]) })
            .collect();
        let mut want = case.clone();
        want.as_object_mut().unwrap().remove("events");
        // A set: the view keeps the ids in the order they came, which nothing reads.
        if let Some(targets) = want["targets"].as_array_mut() {
            targets.sort_by(|a, b| a.as_str().cmp(&b.as_str()));
        }
        assert_eq!(decisions(&Batch::new(&updates)), want, "{updates:?}");
    }
}

#[test]
fn a_loader_lives_as_the_views() {
    let data = expected();
    for (c, steps) in data["loaders"].as_array().unwrap().iter().enumerate() {
        let mut loader = Loader::new();
        let mut runs: Vec<Run> = Vec::new();
        for (i, step) in steps.as_array().unwrap().iter().enumerate() {
            let started = match step["op"].as_str().unwrap() {
                "trigger" => loader.trigger(),
                "restart" => loader.restart(),
                "invalidate" => {
                    loader.invalidate();
                    None
                }
                "dispose" => {
                    loader.dispose();
                    None
                }
                _ => loader.finished(runs[step["run"].as_u64().unwrap() as usize]),
            };
            runs.extend(started);
            let current: Vec<usize> =
                runs.iter().enumerate().filter(|(_, run)| loader.is_current(**run)).map(|(at, _)| at).collect();
            assert_eq!(json!(runs.len()), step["started"], "loader {c} step {i} {step}");
            assert_eq!(json!(current), step["current"], "loader {c} step {i} {step}");
        }
    }
}
