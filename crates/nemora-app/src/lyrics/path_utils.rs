//! Win32-compatible pure-string path helpers ported from
//! `apps/desktop/src/platform/core/lyrics/pathUtils.ts` and
//! `apps/desktop/src/platform/core/playlists/pathUtils.ts`.

use std::sync::LazyLock;

use regex::Regex;

static PROTOCOL_AND_QUERY: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?m)nora:[/\\]{1,2}localfiles[/\\]{1,2}|\?[A-Za-z0-9_+=&?]+$").expect("valid regex"));

fn strip_trailing_separators(value: &str) -> &str {
    value.trim_end_matches(['/', '\\'])
}

fn is_drive_only(value: &str) -> bool {
    let bytes = value.as_bytes();
    bytes.len() == 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':'
}

fn is_drive_root(value: &str) -> bool {
    let bytes = value.as_bytes();
    bytes.len() == 3 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' && matches!(bytes[2], b'/' | b'\\')
}

fn is_unc_root(value: &str) -> bool {
    let bytes = value.as_bytes();
    if bytes.len() < 5 {
        return false;
    }
    if !matches!(bytes[0], b'/' | b'\\') || !matches!(bytes[1], b'/' | b'\\') {
        return false;
    }
    let rest = &value[2..];
    // Optional single trailing slash allowed (`\\server\share` or `\\server\share\`).
    let rest = rest.strip_suffix(['/', '\\']).unwrap_or(rest);
    let mut parts = rest.split(['/', '\\']);
    let Some(host) = parts.next() else { return false };
    let Some(share) = parts.next() else { return false };
    !host.is_empty() && !share.is_empty() && parts.next().is_none()
}

/// Win32-compatible `basename`. Drive roots return an empty string.
pub fn basename(value: &str) -> &str {
    let trimmed = strip_trailing_separators(value);
    if is_drive_only(trimmed) {
        return "";
    }
    match trimmed.rfind(['/', '\\']) {
        Some(idx) => &trimmed[idx + 1..],
        None => trimmed,
    }
}

/// Win32-compatible `extname`. A dotfile like `.mp3` has no extension.
pub fn extname(value: &str) -> &str {
    let base = basename(value);
    match base.rfind('.') {
        Some(dot) if dot > 0 => &base[dot..],
        _ => "",
    }
}

/// Win32-compatible `dirname`. Drive, UNC, and rooted paths keep their root.
pub fn dirname(value: &str) -> String {
    if is_drive_only(value) || is_drive_root(value) || is_unc_root(value) {
        return value.to_owned();
    }
    let trimmed = strip_trailing_separators(value);
    if trimmed.is_empty() {
        return if value.starts_with('\\') || value.starts_with('/') { "\\".to_owned() } else { ".".to_owned() };
    }
    let Some(last_sep) = trimmed.rfind(['/', '\\']) else {
        return ".".to_owned();
    };
    let parent = &trimmed[..last_sep];
    if parent.is_empty() {
        return "/".to_owned();
    }
    if is_drive_only(parent) {
        return format!("{parent}\\");
    }
    parent.to_owned()
}

/// Pure-string win32-style join of two path parts (no OS calls).
pub fn join(left: &str, right: &str) -> String {
    format!("{}\\{right}", strip_trailing_separators(left))
}

/// Strips the legacy `nora://localfiles` prefix and query string from a song path,
/// prepending `/` when `is_linux` is true (mirroring 3.0.5 `removeDefaultAppProtocolFromFilePath`).
pub fn remove_default_app_protocol_from_file_path_for_platform(file_path: &str, is_linux: bool) -> String {
    let stripped = PROTOCOL_AND_QUERY.replace_all(file_path, "");
    if is_linux { format!("/{stripped}") } else { stripped.into_owned() }
}

/// Strips the legacy `nora://localfiles` prefix and query string using the current target OS.
pub fn remove_default_app_protocol_from_file_path(file_path: &str) -> String {
    remove_default_app_protocol_from_file_path_for_platform(file_path, cfg!(target_os = "linux"))
}
