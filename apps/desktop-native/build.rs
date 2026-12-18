//! The resources of the executable: the icon GPUI gives the window, the taskbar and the tray take
//! (resource 1, `LoadImageW(module, 1)` in gpui_platform_windows), and the version Windows shows
//! for the file ("Open with", the task manager), as the web build's executable carries them.

use std::path::{Path, PathBuf};

fn main() {
    let crate_dir = PathBuf::from(std::env::var_os("CARGO_MANIFEST_DIR").expect("cargo sets CARGO_MANIFEST_DIR"));
    let icon = crate_dir.join("../desktop/src-tauri/icons/icon.ico");
    println!("cargo:rerun-if-changed={}", icon.display());
    println!("cargo:rerun-if-changed=build.rs");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let out = PathBuf::from(std::env::var_os("OUT_DIR").expect("cargo sets OUT_DIR"));
    let rc = out.join("nemora.rc");
    std::fs::write(&rc, resources(&icon, &std::env::var("CARGO_PKG_VERSION").unwrap_or_default()))
        .expect("the resource script is written");
    embed_resource::compile(&rc, embed_resource::NONE).manifest_optional().expect("the resources are compiled");
}

/// The resource script: the icon by its whole path, and the version as `3,0,5,0`.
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
