//! The view's `UserData` (`nemora_app::user_data`) with the music folders, which the shell's scan
//! owns: the core's folder list as 1.x `FolderStructure`s.

use nemora_core::db::Db;
use serde_json::Value;

pub use nemora_app::user_data::{is_quiet_key, set, set_quiet_if_changed};

/// The view's user data, music folders included.
pub fn get(db: &Db) -> nemora_core::Result<Value> {
    let mut out = nemora_app::user_data::get(db)?;
    out["musicFolders"] = Value::Array(music_folders(db)?);
    Ok(out)
}

/// The music folders as 1.x `FolderStructure`s, with every subfolder that holds songs.
pub fn music_folders(db: &Db) -> nemora_core::Result<Vec<Value>> {
    Ok(crate::folders::trees(db)?.iter().map(crate::folders::structure).collect())
}
