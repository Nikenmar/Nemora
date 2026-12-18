//! A new version, found and installed as the web build's `tauri-plugin-updater` 2.14 does it
//! (docs/gpui/06-platform-release.md, section 3): the same `latest.json` from GitHub's releases,
//! the same minisign key, the same NSIS installer started with the same arguments. The offer and
//! the download show in the update card (`layers/update.rs`), as `index.tsx` and `updateOffer.ts`
//! show them: four seconds after the start, a failure taking the card away.

use std::collections::HashMap;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::Duration;

use base64::Engine;
use gpui_kit::{App, AppContext, Entity};
use minisign_verify::{PublicKey, Signature};
use semver::Version;
use serde::Deserialize;

use crate::layers::update::{Accepted, NewVersion, Stage, UpdateCard};

/// `plugins.updater.endpoints` in `tauri.conf.json`.
pub const FEED: &str = "https://github.com/Nikenmar/Nemora/releases/latest/download/latest.json";
/// `plugins.updater.pubkey` in `tauri.conf.json`: the minisign public key file, in base64.
pub const PUBLIC_KEY: &str = "dW50cnVzdGVkIGNvbW1lbnQ6IG1pbmlzaWduIHB1YmxpYyBrZXk6IDFCMDIzNzZGMDQ4QjI5NzkKUldSNUtZc0ViemNDRzF5MVZobFFsSUR2TmRldE5KYnFydE1mY0R1Qkd3NU5qQ2lpNVNUZTlwZ1AK";
/// The version that runs.
pub const CURRENT: &str = env!("CARGO_PKG_VERSION");
/// The release's entries for this build, in the order the plugin looks for them.
const TARGETS: [&str; 2] = ["windows-x86_64-nsis", "windows-x86_64"];

/// `latest.json` in the plugin's static form.
#[derive(Deserialize)]
struct Feed {
    version: String,
    #[serde(default)]
    notes: Option<String>,
    #[serde(default)]
    pub_date: Option<String>,
    platforms: HashMap<String, Entry>,
}

#[derive(Deserialize)]
struct Entry {
    signature: String,
    url: String,
}

/// A version newer than the one that runs.
#[derive(Clone, Debug, PartialEq)]
pub struct Release {
    pub version: String,
    pub notes: String,
    pub released_at: Option<i64>,
    pub url: String,
    pub signature: String,
}

/// The release the feed offers, when it is newer than `current`. A version that is not one is an
/// error, never "up to date", as `UpdaterClient` reports it.
pub fn newer(feed: &str, current: &str) -> Result<Option<Release>, String> {
    let feed: Feed = serde_json::from_str(feed).map_err(|error| format!("the update feed: {error}"))?;
    let parse = |version: &str| Version::parse(version.trim_start_matches('v'));
    let offered = parse(&feed.version).map_err(|_| format!("the update feed's version {:?}", feed.version))?;
    let running = parse(current).map_err(|_| format!("this build's version {current:?}"))?;
    if offered <= running {
        return Ok(None);
    }
    let entry = TARGETS
        .iter()
        .find_map(|target| feed.platforms.get(*target))
        .ok_or_else(|| format!("version {} has no Windows installer", feed.version))?;
    Ok(Some(Release {
        version: feed.version.clone(),
        notes: feed.notes.unwrap_or_default(),
        released_at: feed.pub_date.as_deref().and_then(nemora_core::time::parse_iso_ms),
        url: entry.url.clone(),
        signature: entry.signature.clone(),
    }))
}

/// Whether these bytes are the release the feed announced: signed with the key, and, when the
/// signature names a version (as the Tauri CLI writes it into the trusted comment), that version.
pub fn verify(bytes: &[u8], signature: &str, public_key: &str, announced: &str) -> Result<(), String> {
    let text = |base64: &str| {
        let decoded =
            base64::engine::general_purpose::STANDARD.decode(base64.trim()).map_err(|error| error.to_string())?;
        String::from_utf8(decoded).map_err(|error| error.to_string())
    };
    let key = PublicKey::decode(&text(public_key)?).map_err(|error| format!("the public key: {error}"))?;
    let signature = Signature::decode(&text(signature)?).map_err(|error| format!("the signature: {error}"))?;
    key.verify(bytes, &signature, true).map_err(|error| format!("the installer's signature: {error}"))?;
    // Only now is the trusted comment worth reading: the global signature covers it.
    let signed = signature.trusted_comment().split('\t').find_map(|field| field.strip_prefix("version:"));
    match signed {
        Some(signed) if signed.trim_start_matches('v') != announced.trim_start_matches('v') => {
            Err(format!("the installer is signed for {signed}, the feed announced {announced}"))
        }
        _ => Ok(()),
    }
}

/// What the installer is started with: passive, as an update, Nemora started again afterwards
/// with these arguments (`/P /UPDATE /R /ARGS`), each quoted as the plugin quotes it.
pub fn installer_arguments(again_with: &[String]) -> String {
    let mut arguments = vec!["/P".to_owned(), "/UPDATE".to_owned(), "/R".to_owned(), "/ARGS".to_owned()];
    arguments.extend(again_with.iter().map(|argument| quoted(argument)));
    arguments.join(" ")
}

/// An argument quoted when it holds a space, a tab or a slash, which NSIS would take for the
/// beginning of its own argument; quotes and the backslashes before them are escaped.
fn quoted(argument: &str) -> String {
    if !argument.is_empty() && !argument.contains([' ', '\t', '/']) {
        return argument.to_owned();
    }
    let mut out = String::from('"');
    let mut backslashes = 0;
    for char in argument.chars() {
        match char {
            '\\' => backslashes += 1,
            '"' => {
                out.extend(std::iter::repeat_n('\\', backslashes * 2 + 1));
                backslashes = 0;
            }
            _ => backslashes = 0,
        }
        out.push(char);
    }
    out.extend(std::iter::repeat_n('\\', backslashes));
    out.push('"');
    out
}

fn agent() -> ureq::Agent {
    ureq::Agent::config_builder().timeout_global(Some(Duration::from_secs(30))).build().into()
}

/// The feed's text.
pub fn fetch_feed(url: &str) -> Result<String, String> {
    let mut response = agent()
        .get(url)
        .header("Accept", "application/json")
        .call()
        .map_err(|error| format!("the update feed: {error}"))?;
    response.body_mut().read_to_string().map_err(|error| format!("the update feed: {error}"))
}

/// The installer's bytes, telling how many are here and, when the server says so, how many in all.
pub fn download(url: &str, mut progress: impl FnMut(u64, Option<u64>)) -> Result<Vec<u8>, String> {
    let agent: ureq::Agent =
        ureq::Agent::config_builder().timeout_connect(Some(Duration::from_secs(30))).build().into();
    let mut response = agent.get(url).call().map_err(|error| format!("the installer: {error}"))?;
    let total = response.body().content_length();
    let mut reader = response.body_mut().with_config().limit(u64::MAX).reader();
    let mut bytes = Vec::with_capacity(total.unwrap_or(0) as usize);
    let mut buffer = [0u8; 64 * 1024];
    loop {
        let read = reader.read(&mut buffer).map_err(|error| format!("the installer: {error}"))?;
        if read == 0 {
            break;
        }
        bytes.extend_from_slice(&buffer[..read]);
        progress(bytes.len() as u64, total);
    }
    Ok(bytes)
}

/// Where the installer is put before it runs: a folder of its own in the temporary folder, under
/// the name the release gives it.
pub fn installer_path(release: &Release) -> PathBuf {
    let name = release.url.rsplit('/').next().filter(|name| name.ends_with(".exe")).unwrap_or("Nemora-setup.exe");
    std::env::temp_dir().join(format!("Nemora-{}-updater", release.version)).join(name)
}

/// Writes the installer where it runs from.
pub fn keep(bytes: &[u8], path: &Path) -> Result<(), String> {
    let folder = path.parent().ok_or("no folder for the installer")?;
    std::fs::create_dir_all(folder).map_err(|error| format!("{}: {error}", folder.display()))?;
    std::fs::write(path, bytes).map_err(|error| format!("{}: {error}", path.display()))
}

/// Starts the installer; Nemora is to quit right after, as the plugin's does.
pub fn start_installer(path: &Path, arguments: &str) -> Result<(), String> {
    use windows::Win32::UI::Shell::ShellExecuteW;
    use windows::Win32::UI::WindowsAndMessaging::SW_SHOW;
    use windows::core::{HSTRING, w};

    let (file, parameters) = (HSTRING::from(path.as_os_str()), HSTRING::from(arguments));
    // SAFETY: the strings outlive the call.
    let started = unsafe { ShellExecuteW(None, w!("open"), &file, &parameters, None, SW_SHOW) };
    if started.0 as isize <= 32 {
        return Err(format!("the installer did not start ({})", started.0 as isize));
    }
    Ok(())
}

/// Looks for a new version four seconds after the start, offers it in the card, and once the user
/// accepts it fetches, checks and starts its installer, then quits; a failure takes the card away,
/// and the next start offers the version again.
pub fn offer(card: Entity<UpdateCard>, cx: &mut App) {
    cx.spawn(async move |cx| {
        cx.background_executor().timer(Duration::from_secs(4)).await;
        let found = cx.background_spawn(async { fetch_feed(FEED).and_then(|feed| newer(&feed, CURRENT)) }).await;
        let release = match found {
            Ok(Some(release)) => release,
            Ok(None) => return,
            Err(error) => return log::warn!("no update: {error}"),
        };
        cx.update(|cx| {
            let version = NewVersion {
                version: release.version.clone(),
                current: CURRENT.to_owned(),
                notes: release.notes.clone(),
                released_at: release.released_at,
            };
            card.update(cx, |card, cx| card.offer(version, cx));
            cx.subscribe(&card, move |card, _: &Accepted, cx| install(release.clone(), card, cx)).detach();
        });
    })
    .detach();
}

/// Fetches the installer with the card telling how far, checks it, starts it and quits.
fn install(release: Release, card: Entity<UpdateCard>, cx: &mut App) {
    let (told, heard) = async_channel::unbounded::<(u64, Option<u64>)>();
    let fetched = cx.background_spawn(async move {
        let bytes = download(&release.url, |done, total| {
            let _ = told.try_send((done, total));
        })?;
        verify(&bytes, &release.signature, PUBLIC_KEY, &release.version)?;
        let path = installer_path(&release);
        keep(&bytes, &path)?;
        Ok::<_, String>(path)
    });
    cx.spawn(async move |cx| {
        while let Ok((done, total)) = heard.recv().await {
            card.update(cx, |card, cx| card.reach(Stage::Downloading { done, total }, cx));
        }
        let path = match fetched.await {
            Ok(path) => path,
            Err(error) => {
                log::error!("the update failed: {error}");
                return card.update(cx, |card, cx| card.dismiss(cx));
            }
        };
        card.update(cx, |card, cx| card.reach(Stage::Installing, cx));
        let again: Vec<String> = std::env::args().skip(1).collect();
        match start_installer(&path, &installer_arguments(&again)) {
            // The player keeps where it stopped as Nemora quits (`Deck`), before the installer
            // closes what is left of it.
            Ok(()) => cx.update(|cx| cx.quit()),
            Err(error) => {
                log::error!("the update failed: {error}");
                card.update(cx, |card, cx| card.dismiss(cx));
            }
        }
    })
    .detach();
}

#[cfg(test)]
mod tests {
    use super::{Release, installer_arguments, newer, verify};

    /// A key and a signature made for the tests with `tauri signer` (`9.1.0-stable` signed into it).
    const KEY: &str = "dW50cnVzdGVkIGNvbW1lbnQ6IG1pbmlzaWduIHB1YmxpYyBrZXk6IEVERTkxN0U4NERCNTZFQkMKUldTOGJyVk42QmZwN1pYME1CMjV3Tk41UzBxSFAvTzV2c1NJYVh2d3hWVy93eDJjUTJLNnNoU2IK";
    const SIGNATURE: &str = "dW50cnVzdGVkIGNvbW1lbnQ6IHNpZ25hdHVyZSBmcm9tIHRhdXJpIHNlY3JldCBrZXkKUlVTOGJyVk42QmZwN1pkUDNLZEJFNkxtY05iVVhQL0lJd0dwN2FEd3kzMU9VZWJkYTViM2ltTHRJMHRKKzBRaEw2NWhvVUpSSkdkSnJId1ltOC9mMGE2aGU2RlNxZi90TGd3PQp0cnVzdGVkIGNvbW1lbnQ6IHRpbWVzdGFtcDoxNzk3NTg4MzkwCWZpbGU6c2V0dXAuZXhlCXZlcnNpb246OS4xLjAtc3RhYmxlCms2cXRwdVdzUWNmTVIwVGdVYVZoOTRjbTQ2bXBsWXJGbXFhdDRiajg4ZWp0M0pNYkM2aHVnVlI3ZnBCRjlMQmoxUExpMElRdmxLQ2tsQk5zSkpiWUNBPT0K";
    const SIGNED: &[u8] = b"Nemora test installer bytes\n";

    fn feed(version: &str) -> String {
        serde_json::json!({
            "version": version,
            "notes": "What is new",
            "pub_date": "2026-12-14T12:00:00.000Z",
            "platforms": {
                "windows-x86_64": { "signature": "plain", "url": "https://example.com/plain.exe" },
                "windows-x86_64-nsis": { "signature": "nsis", "url": "https://example.com/Nemora_9.1.0_x64-setup.exe" },
            }
        })
        .to_string()
    }

    #[test]
    fn a_newer_version_is_offered_with_its_nsis_installer() {
        let release = newer(&feed("9.1.0-stable"), "3.0.5-stable").unwrap().unwrap();
        assert_eq!(
            release,
            Release {
                version: "9.1.0-stable".to_owned(),
                notes: "What is new".to_owned(),
                released_at: nemora_core::time::parse_iso_ms("2026-12-14T12:00:00.000Z"),
                url: "https://example.com/Nemora_9.1.0_x64-setup.exe".to_owned(),
                signature: "nsis".to_owned(),
            }
        );
        assert_eq!(newer(&feed("3.0.5-stable"), "3.0.5-stable"), Ok(None));
        assert_eq!(newer(&feed("3.0.4"), "3.0.5-stable"), Ok(None));
        assert!(newer(&feed("next"), "3.0.5-stable").is_err());
    }

    #[test]
    fn only_the_signed_installer_of_the_announced_version_is_taken() {
        assert_eq!(verify(SIGNED, SIGNATURE, KEY, "9.1.0-stable"), Ok(()));
        assert!(verify(b"Other bytes\n", SIGNATURE, KEY, "9.1.0-stable").is_err());
        // An older release's signature under a newer version number.
        assert!(verify(SIGNED, SIGNATURE, KEY, "9.2.0-stable").is_err());
        // Nemora's own key did not sign it.
        assert!(verify(SIGNED, SIGNATURE, super::PUBLIC_KEY, "9.1.0-stable").is_err());
    }

    #[test]
    fn the_feed_and_the_installer_come_over_http() {
        use std::io::{BufRead, BufReader, Write};

        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let served = std::thread::spawn(move || {
            for _ in 0..2 {
                let (mut stream, _) = listener.accept().unwrap();
                let mut reader = BufReader::new(stream.try_clone().unwrap());
                let mut request = String::new();
                reader.read_line(&mut request).unwrap();
                while reader.read_line(&mut String::new()).unwrap() > 2 {}
                let body =
                    if request.contains("/latest.json") { feed("9.1.0-stable").into_bytes() } else { SIGNED.to_vec() };
                let head = format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len());
                stream.write_all(head.as_bytes()).unwrap();
                stream.write_all(&body).unwrap();
            }
        });
        let feed = super::fetch_feed(&format!("http://{address}/latest.json")).unwrap();
        assert_eq!(newer(&feed, "3.0.5-stable").unwrap().unwrap().version, "9.1.0-stable");
        let mut told = Vec::new();
        let bytes =
            super::download(&format!("http://{address}/setup.exe"), |done, total| told.push((done, total))).unwrap();
        assert_eq!(bytes, SIGNED);
        let length = SIGNED.len() as u64;
        assert_eq!(told.last(), Some(&(length, Some(length))));
        assert_eq!(verify(&bytes, SIGNATURE, KEY, "9.1.0-stable"), Ok(()));
        served.join().unwrap();
    }

    #[test]
    fn the_installer_is_told_what_the_plugin_tells_it() {
        assert_eq!(installer_arguments(&[]), "/P /UPDATE /R /ARGS");
        let again = ["--autostart".to_owned(), r"E:\My Music\a.flac".to_owned()];
        assert_eq!(installer_arguments(&again), r#"/P /UPDATE /R /ARGS --autostart "E:\My Music\a.flac""#);
    }
}
