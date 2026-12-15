use nemora_app::outside::visuals::Cache;
use serde_json::{Value, json};

#[test]
fn frames_and_shared_reads_match_the_view() {
    let cases: Vec<Value> =
        serde_json::from_str(include_str!("../../../fixtures/synthetic/oracle/visuals-expected.json")).unwrap();
    let mut cache = Cache::default();
    let mut frame = Vec::new();
    for case in cases {
        let id = case["id"].as_str().unwrap();
        let (track, request) = cache.get(id);
        assert_eq!(case["load"], request.is_some(), "{id}");
        let (other, again) = cache.get(id);
        assert!(again.is_none());
        if let Some(load) = request {
            assert!(track.result().is_none());
            assert_eq!(load.song_id, id);
            load.finish(serde_json::from_value(case["bytes"].clone()).unwrap());
        }
        let result = other.result().unwrap();
        assert_eq!(case["header"], result.map_or(Value::Null, |v| json!([v.fps, v.bands, v.frames])));
        for step in case["frames"].as_array().unwrap() {
            let factor = step["factor"].as_f64().unwrap();
            let at = step["at"].as_f64().unwrap();
            result.unwrap().frame_at(at, factor, &mut frame);
            let expected = step["frame"].as_array().unwrap();
            assert_eq!(frame.len(), expected.len());
            for (i, (actual, want)) in frame.iter().zip(expected).enumerate() {
                if want.is_null() {
                    assert!(actual.is_nan());
                } else {
                    assert_eq!(actual.to_bits(), want.as_u64().unwrap() as u32, "{id} {at} {factor} band {i}");
                }
            }
        }
    }
}
