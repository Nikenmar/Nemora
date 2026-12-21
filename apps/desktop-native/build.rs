//! The resources of the executable: the icon GPUI gives the window, the taskbar and the tray take
//! (resource 1, `LoadImageW(module, 1)` in gpui_platform_windows), and the version Windows shows
//! for the file ("Open with", the task manager), as the web build's executable carries them. And the
//! fonts `fonts/make_fonts.py` makes, built in, so that an installed Nemora has them wherever it is.

use std::path::{Path, PathBuf};

fn main() {
    let crate_dir = PathBuf::from(std::env::var_os("CARGO_MANIFEST_DIR").expect("cargo sets CARGO_MANIFEST_DIR"));
    let icon = crate_dir.join("../desktop/src-tauri/icons/icon.ico");
    println!("cargo:rerun-if-changed={}", icon.display());
    println!("cargo:rerun-if-changed=build.rs");
    let out = PathBuf::from(std::env::var_os("OUT_DIR").expect("cargo sets OUT_DIR"));
    fonts(&crate_dir.join("assets/fonts"), &out);
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let rc = out.join("nemora.rc");
    std::fs::write(&rc, resources(&icon, &std::env::var("CARGO_PKG_VERSION").unwrap_or_default()))
        .expect("the resource script is written");
    embed_resource::compile(&rc, embed_resource::NONE).manifest_optional().expect("the resources are compiled");
}

/// The resource script: the icon by its whole path, and the version as `3,0,5,0`. The company is the
/// publisher the installer names, from the identifier `com.cmrdevs.nemora`, as on the web build.
fn resources(icon: &Path, version: &str) -> String {
    let icon = std::path::absolute(icon).unwrap_or_else(|_| icon.to_owned());
    let icon = icon.display().to_string().replace('\\', "\\\\");
    let mut numbers = version.split(['.', '-', '+']).map_while(|part| part.parse::<u16>().ok()).collect::<Vec<_>>();
    numbers.resize(4, 0);
    let numbers = numbers.iter().map(u16::to_string).collect::<Vec<_>>().join(",");
    format!(
        r#"1 ICON "{icon}"

1 VERSIONINFO
FILEVERSION {numbers}
PRODUCTVERSION {numbers}
FILEOS 0x40004
FILETYPE 0x1
BEGIN
  BLOCK "StringFileInfo"
  BEGIN
    BLOCK "040904b0"
    BEGIN
      VALUE "FileDescription", "Nemora"
      VALUE "ProductName", "Nemora"
      VALUE "CompanyName", "cmrdevs"
      VALUE "FileVersion", "{version}"
      VALUE "ProductVersion", "{version}"
      VALUE "OriginalFilename", "nemora.exe"
    END
  END
  BLOCK "VarFileInfo"
  BEGIN
    VALUE "Translation", 0x409, 1200
  END
END
"#
    )
}

/// `$OUT_DIR/fonts.rs`: `FONTS`, every `.ttf` of the folder built in by `include_bytes!`, in the
/// order of their names. Without the folder it is empty, and Nemora says how to make it when it starts.
fn fonts(folder: &Path, out: &Path) {
    println!("cargo:rerun-if-changed={}", folder.display());
    let mut files: Vec<PathBuf> = std::fs::read_dir(folder)
        .map(|entries| entries.filter_map(|entry| Some(entry.ok()?.path())).collect())
        .unwrap_or_default();
    files.retain(|path| path.extension().is_some_and(|extension| extension == "ttf"));
    files.sort();
    if files.is_empty() {
        println!("cargo:warning=no fonts in {}: run python apps/desktop-native/fonts/make_fonts.py", folder.display());
    }
    let list: String = files
        .iter()
        .map(|path| {
            let path = std::path::absolute(path).unwrap_or_else(|_| path.clone());
            format!("    include_bytes!({:?}),\n", path.display().to_string())
        })
        .collect();
    std::fs::write(out.join("fonts.rs"), format!("pub static FONTS: &[&[u8]] = &[\n{list}];\n"))
        .expect("the font list is written");
}
