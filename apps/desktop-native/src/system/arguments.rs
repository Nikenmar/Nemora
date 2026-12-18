//! What Nemora does with the arguments of a start, its own or a later one's
//! (`platform/shell/singleInstance.ts`): a `nemora://auth` link is a sign-in coming back, and the
//! first argument that is a music file Nemora reads is played.

use std::path::{Path, PathBuf};

use nemora_core::scan::SUPPORTED_EXTENSIONS;

/// The music file among `args` to play: the first with a music extension that is a file. A relative
/// path is read from `folder`, where that start was made (the web build read it from its own).
pub fn file_to_open(folder: &Path, args: &[String]) -> Option<PathBuf> {
    args.iter().map(|arg| folder.join(arg)).find(|path| is_music(path) && path.is_file())
}

/// A sign-in coming back to Nemora (`nemora://auth…`).
pub fn sign_in(args: &[String]) -> Option<&str> {
    args.iter().map(String::as_str).find(|arg| arg.to_lowercase().starts_with("nemora://auth"))
}

/// Whether Nemora reads files with this name's extension.
pub fn is_music(path: &Path) -> bool {
    path.extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| SUPPORTED_EXTENSIONS.iter().any(|known| known.eq_ignore_ascii_case(extension)))
}

#[cfg(test)]
mod tests {
    use super::{file_to_open, is_music, sign_in};
    use std::path::Path;

    #[test]
    fn the_first_music_file_is_opened() {
        let folder = std::env::temp_dir().join(format!("nemora-args-{}", std::process::id()));
        std::fs::create_dir_all(folder.join("songs")).unwrap();
        std::fs::write(folder.join("songs").join("one.FLAC"), b"").unwrap();
        std::fs::write(folder.join("cover.jpg"), b"").unwrap();
        let args = ["nemora.exe", "cover.jpg", "missing.mp3", r"songs\one.FLAC"].map(String::from);
        assert_eq!(file_to_open(&folder, &args), Some(folder.join(r"songs\one.FLAC")));
        assert_eq!(file_to_open(&folder, &args[..2]), None);
        // A whole path stays as it is, wherever the start was made.
        let whole = folder.join("songs").join("one.FLAC").display().to_string();
        assert_eq!(file_to_open(Path::new(r"C:\"), std::slice::from_ref(&whole)), Some(whole.into()));
        std::fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn music_is_known_by_its_extension() {
        assert!(is_music(Path::new("a.opus")) && is_music(Path::new("b.M4A")));
        assert!(!is_music(Path::new("c.txt")) && !is_music(Path::new("flac")));
    }

    #[test]
    fn a_sign_in_comes_back_as_a_link() {
        let args = ["nemora.exe", "NEMORA://auth?token=1"].map(String::from);
        assert_eq!(sign_in(&args), Some("NEMORA://auth?token=1"));
        assert_eq!(sign_in(&args[..1]), None);
    }
}
