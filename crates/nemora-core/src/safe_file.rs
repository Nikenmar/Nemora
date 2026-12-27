//! Changing a user's music file without ever leaving it half written.
//!
//! The file itself is never edited: a crash, a full disk or a power cut in the middle would ruin it.
//! The change goes into a copy, the copy must still hold the same audio and be on the disk, and only
//! then does it take the file's place.

use std::ffi::OsString;
use std::fs::File;
use std::path::{Path, PathBuf};

use crate::error::{Error, Result};
use crate::identity::identify_path;

/// What a copy beside a song is called after the song; the scan does not take it for one.
pub(crate) const SUFFIX: &str = ".nemora-tmp";

fn failed(path: &Path, e: impl std::fmt::Display) -> Error {
    Error::Tags(format!("{}: {e}", path.display()))
}

fn copy_beside(path: &Path) -> PathBuf {
    let mut name: OsString = path.file_name().unwrap_or_default().to_owned();
    name.push(SUFFIX);
    path.with_file_name(name)
}

/// Applies `change` to the file at `path`: to a copy beside it, which replaces the file in one
/// rename. On any failure the file stays as it was and the copy is removed.
pub fn change(path: &Path, change: impl FnOnce(&Path) -> Result<()>) -> Result<()> {
    // A rename would replace a read-only file all the same; the user has said it is not to change.
    if std::fs::metadata(path)?.permissions().readonly() {
        return Err(failed(path, "the file is read-only; it was left as it was"));
    }
    // A link stays one: the file it names is what changes.
    let named = std::fs::symlink_metadata(path)?.is_symlink().then(|| std::fs::canonicalize(path)).transpose()?;
    let path = named.as_deref().unwrap_or(path);
    let copy = copy_beside(path);
    changed_copy(path, &copy, change)?;
    std::fs::rename(&copy, path).map_err(|e| {
        let _ = std::fs::remove_file(&copy);
        e.into()
    })
}

/// Makes `copy` a copy of `path` with `change` applied, its bytes on the disk. A copy whose audio is
/// not that of `path` is refused. On any failure there is no copy; `path` is only read.
pub fn changed_copy(path: &Path, copy: &Path, change: impl FnOnce(&Path) -> Result<()>) -> Result<()> {
    let done = (|| {
        std::fs::copy(path, copy)?;
        change(copy)?;
        if identify_path(copy).map_err(|e| failed(path, e))? != identify_path(path).map_err(|e| failed(path, e))? {
            return Err(failed(path, "the audio changed while writing the tags; the file was left as it was"));
        }
        // The power can go at any moment: the copy's bytes reach the disk before its name replaces the
        // file, or a cut right after could leave the name on a file that is not all there.
        File::options().write(true).open(copy)?.sync_all()?;
        Ok(())
    })();
    if done.is_err() {
        let _ = std::fs::remove_file(copy);
    }
    done
}
