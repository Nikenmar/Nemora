//! The colour port against the web view's own answers (`tools/oracle/color.ts`, on copies of
//! 3.0.5's `coverTone.ts`, `accentPalette.ts`, `framePalette.ts`, `coverLight.ts`): 200 generated
//! covers, every accent preset in both themes, 123 cover accents and 83 stored palettes. Colours
//! must match to the 8-bit unit; the accent's hue and vividness to 1e-9.

use nemora_core::color::{
    ACCENT_PRESETS, AccentId, AccentTokens, CoverAccent, FRAME_SHADES, Rgb, Theme, accent_tokens, cover_accent_tokens,
    cover_glow, cover_tone, css_rgb,
};
use nemora_core::palette::{Palette, Swatch};
use serde_json::Value;

fn load() -> Value {
    let path = format!("{}/../../fixtures/synthetic/oracle/color-expected.json", env!("CARGO_MANIFEST_DIR"));
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

fn base64(text: &str) -> Vec<u8> {
    let value = |c: u8| match c {
        b'A'..=b'Z' => c - b'A',
        b'a'..=b'z' => c - b'a' + 26,
        b'0'..=b'9' => c - b'0' + 52,
        b'+' => 62,
        b'/' => 63,
        _ => panic!("not base64: {c}"),
    };
    let bytes: Vec<u8> = text.bytes().filter(|&c| c != b'=').collect();
    let mut out = Vec::with_capacity(bytes.len() * 3 / 4);
    for chunk in bytes.chunks(4) {
        let n = chunk.iter().enumerate().fold(0u32, |n, (i, &c)| n | (value(c) as u32) << (18 - 6 * i));
        out.extend_from_slice(&n.to_be_bytes()[1..chunk.len()]);
    }
    out
}

fn rgb(v: &Value) -> Rgb {
    let a = v.as_array().unwrap();
    [0, 1, 2].map(|i| a[i].as_u64().unwrap() as u8)
}

fn tokens(v: &Value) -> AccentTokens {
    AccentTokens {
        accent: rgb(&v["accent"]),
        accent_hover: rgb(&v["accent-hover"]),
        accent_soft: rgb(&v["accent-soft"]),
        echo: rgb(&v["echo"]),
    }
}

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() <= 1e-9 * a.abs().max(1.0)
}

#[test]
fn cover_tones_match_the_view() {
    let data = load();
    let covers = data["covers"].as_array().unwrap();
    assert_eq!(covers.len(), 200);
    let mut failures = Vec::new();
    for (n, case) in covers.iter().enumerate() {
        let pixels = base64(case["pixels"].as_str().unwrap());
        assert_eq!(pixels.len(), 32 * 32 * 4);
        let ours = cover_tone(&pixels);
        let theirs = &case["tone"];
        let same = match (&ours, theirs.is_null()) {
            (None, true) => true,
            (Some(tone), false) => {
                css_rgb(tone.primary) == theirs["primary"]
                    && css_rgb(tone.secondary) == theirs["secondary"]
                    && css_rgb(tone.light) == theirs["light"]
                    && close(tone.accent.hue, theirs["accent"]["hue"].as_f64().unwrap())
                    && close(tone.accent.vividness, theirs["accent"]["vividness"].as_f64().unwrap())
            }
            _ => false,
        };
        if !same {
            failures.push(format!("cover {n} ({}): ours {ours:?}, view {theirs}", case["kind"]));
        }
    }
    assert!(failures.is_empty(), "{} of 200 differ:\n{}", failures.len(), failures.join("\n"));
}

#[test]
fn preset_accents_match_the_view() {
    let data = load();
    let accents = data["accents"].as_array().unwrap();
    assert_eq!(accents.len(), ACCENT_PRESETS.len());
    for case in accents {
        let id: AccentId = serde_json::from_value(case["id"].clone()).unwrap();
        for (theme, key) in [(Theme::Light, "light"), (Theme::Dark, "dark")] {
            assert_eq!(accent_tokens(id, theme), tokens(&case[key]), "{id:?} {key}");
        }
    }
}

#[test]
fn cover_accents_match_the_view() {
    let data = load();
    let mut failures = Vec::new();
    for case in data["coverAccents"].as_array().unwrap() {
        let cover: CoverAccent = serde_json::from_value(case["cover"].clone()).unwrap();
        for (theme, key) in [(Theme::Light, "light"), (Theme::Dark, "dark")] {
            let ours = cover_accent_tokens(cover, theme);
            if ours != tokens(&case[key]) {
                failures.push(format!("{cover:?} {key}: ours {ours:?}, view {}", case[key]));
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn frame_shades_match_the_view() {
    let data = load();
    let shades = data["frameShades"].as_array().unwrap();
    assert_eq!(shades.len(), FRAME_SHADES.len());
    for (case, (id, shade)) in shades.iter().zip(FRAME_SHADES) {
        assert_eq!(serde_json::to_value(id).unwrap(), case["id"]);
        assert_eq!(shade, rgb(&case["rgb"]));
    }
}

#[test]
fn glows_match_the_view() {
    let data = load();
    let swatch = |v: &Value| {
        v.as_object().map(|_| Swatch { hex: v["hex"].as_str().unwrap().to_owned(), hsl: [0.0; 3], population: 1 })
    };
    let mut failures = Vec::new();
    for case in data["palettes"].as_array().unwrap() {
        let p = &case["palette"];
        let palette = Palette {
            dark_vibrant: swatch(&p["DarkVibrant"]),
            vibrant: swatch(&p["Vibrant"]),
            muted: swatch(&p["Muted"]),
            ..Palette::default()
        };
        let ours = cover_glow(&palette).map(css_rgb);
        let theirs = case["glow"].as_str().map(str::to_owned);
        if ours != theirs {
            failures.push(format!("{p}: ours {ours:?}, view {theirs:?}"));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
