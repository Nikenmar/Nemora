//! The fonts the web view uses, as static instances (`fonts/make_fonts.py`, docs/gpui R5), built
//! into the executable (`build.rs`).

use std::borrow::Cow;

use gpui_kit::{App, FontFallbacks, Styled};

use crate::words::Words;

include!(concat!(env!("OUT_DIR"), "/fonts.rs"));

/// Text: Geologica, every weight a file of its own.
pub const SANS: &str = "Geologica";
/// Icons as the view draws them by default: Material Symbols Rounded, FILL 0, wght 300.
pub const ICONS: &str = "Material Symbols Rounded Outline";
/// Filled icons (`Icon filled`): FILL 1, wght 400.
pub const ICONS_FILLED: &str = "Material Symbols Rounded Filled";

/// What the view's `--font-ui` falls back to after Geologica, in its order (`styles.css`): the
/// Japanese fonts before the Chinese one, so that a character both write takes its Japanese form,
/// and symbols such as ♥ ★ ♪ come from Yu Gothic UI. Last the font WebView2 itself takes for Thai,
/// which none of them writes: Tahoma, where Windows' own fallback would give Leelawadee UI.
const FALLBACKS: [&str; 7] =
    ["Yu Gothic UI", "Meiryo UI", "Microsoft YaHei UI", "Malgun Gothic", "Segoe UI", "Nirmala UI", "Tahoma"];
/// In Simplified Chinese the Chinese font comes first (`html[lang='zh-CN']`).
const FALLBACKS_ZH_CN: [&str; 7] =
    ["Microsoft YaHei UI", "Yu Gothic UI", "Meiryo UI", "Malgun Gothic", "Segoe UI", "Nirmala UI", "Tahoma"];

/// The view's fallbacks for text in this language (R12); after them come Windows' own.
pub fn fallbacks(language: &str) -> FontFallbacks {
    let list = if language == "zh-CN" { FALLBACKS_ZH_CN } else { FALLBACKS };
    FontFallbacks::from_fonts(list.iter().map(|name| (*name).to_owned()).collect())
}

/// The view's text font, Geologica and its fallbacks in the language of the words shown, for an
/// element no other one gives its font: a window, a picture, what is dragged. In Arabic each piece
/// of text takes its own direction and, reading right to left, stands at the right
/// (`unicode-bidi: plaintext` on every element, `styles.css`).
pub fn sans<E: Styled>(mut element: E, cx: &App) -> E {
    let language = cx.try_global::<Words>().map_or("en", Words::language);
    element.text_style().font_fallbacks = Some(fallbacks(language));
    element.text_style().plaintext = Some(language == "ar");
    element.font_family(SANS)
}

/// Registers the fonts built in (every `.ttf` of `assets/fonts` at the build) with the text system;
/// returns how many.
pub fn load(cx: &mut App) -> Result<usize, String> {
    if FONTS.is_empty() {
        return Err(
            "no fonts were built in: run python apps/desktop-native/fonts/make_fonts.py and build again".to_owned()
        );
    }
    cx.text_system().add_fonts(FONTS.iter().map(|font| Cow::Borrowed(*font)).collect()).map_err(|e| e.to_string())?;
    Ok(FONTS.len())
}
