//! The fonts the web view uses, as static instances (`fonts/make_fonts.py`, docs/gpui R5).

use std::borrow::Cow;
use std::path::Path;

use gpui_kit::App;

/// Text: Geologica, every weight a file of its own.
pub const SANS: &str = "Geologica";
/// Icons as the view draws them by default: Material Symbols Rounded, FILL 0, wght 300.
pub const ICONS: &str = "Material Symbols Rounded Outline";
/// Filled icons (`Icon filled`): FILL 1, wght 400.
pub const ICONS_FILLED: &str = "Material Symbols Rounded Filled";

/// Registers every `.ttf` of `assets/fonts` with the text system; returns how many.
pub fn load(cx: &mut App) -> Result<usize, String> {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("assets/fonts");
    let mut fonts: Vec<Cow<'static, [u8]>> = Vec::new();
    let entries = std::fs::read_dir(&dir)
        .map_err(|e| format!("{}: {e} (run python apps/desktop-native/fonts/make_fonts.py)", dir.display()))?;
    for entry in entries {
        let path = entry.map_err(|e| e.to_string())?.path();
        if path.extension().is_some_and(|ext| ext == "ttf") {
            fonts.push(Cow::Owned(std::fs::read(&path).map_err(|e| format!("{}: {e}", path.display()))?));
        }
    }
    if fonts.is_empty() {
        return Err(format!("no fonts in {} (run python apps/desktop-native/fonts/make_fonts.py)", dir.display()));
    }
    let count = fonts.len();
    cx.text_system().add_fonts(fonts).map_err(|e| e.to_string())?;
    Ok(count)
}
