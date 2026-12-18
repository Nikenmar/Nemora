//! The fonts the web view uses, as static instances (`fonts/make_fonts.py`, docs/gpui R5), built
//! into the executable (`build.rs`).

use std::borrow::Cow;

use gpui_kit::App;

include!(concat!(env!("OUT_DIR"), "/fonts.rs"));

/// Text: Geologica, every weight a file of its own.
pub const SANS: &str = "Geologica";
/// Icons as the view draws them by default: Material Symbols Rounded, FILL 0, wght 300.
pub const ICONS: &str = "Material Symbols Rounded Outline";
/// Filled icons (`Icon filled`): FILL 1, wght 400.
pub const ICONS_FILLED: &str = "Material Symbols Rounded Filled";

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
