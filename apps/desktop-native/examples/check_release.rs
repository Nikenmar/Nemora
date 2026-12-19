//! Checks a release before it is published, with the code by which an installed Nemora takes it:
//! `latest.json` offers a version newer than 3.0.6, the last release of the web build, with a Windows
//! installer at the place the release will have, and that installer is signed with the key every
//! Nemora since 1.x knows.
//!
//! `cargo run --release --example check_release -- <latest.json> <installer> [<public key>]`

use std::path::Path;

use nemora_desktop_native::system::update::{PUBLIC_KEY, newer, verify};

fn main() {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let [feed, installer, key @ ..] = arguments.as_slice() else {
        eprintln!("check_release <latest.json> <installer> [<public key>]");
        std::process::exit(2);
    };
    match check(Path::new(feed), Path::new(installer), key.first().map_or(PUBLIC_KEY, String::as_str)) {
        Ok(version) => println!("{version}: 3.0.6 will offer it, and its installer is signed"),
        Err(error) => {
            eprintln!("{error}");
            std::process::exit(1);
        }
    }
}

fn check(feed: &Path, installer: &Path, key: &str) -> Result<String, String> {
    let text = std::fs::read_to_string(feed).map_err(|error| format!("{}: {error}", feed.display()))?;
    let bytes = std::fs::read(installer).map_err(|error| format!("{}: {error}", installer.display()))?;
    let release = newer(&text, "3.0.6-stable")?.ok_or("3.0.6 would not see a newer version")?;
    verify(&bytes, &release.signature, key, &release.version)?;
    let name = installer.file_name().unwrap_or_default().to_string_lossy();
    let place = format!("/releases/download/v{}/{name}", release.version);
    if !release.url.ends_with(&place) {
        return Err(format!("{} is not where {place} will be", release.url));
    }
    if release.notes.trim().is_empty() {
        return Err("the release has no notes for the update card".to_owned());
    }
    Ok(release.version)
}
