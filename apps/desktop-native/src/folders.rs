//! The music folders and those below them: how they are read, and what the user does to them.

use std::sync::Arc;

use gpui_kit::{App, SharedString, Task};
use nemora_core::settings;
use nemora_shell::folders::{Node, is_blacklisted, select, sort, trees};
use nemora_shell::native::Native;
use nemora_shell::{Host, commands, shellops};

use crate::parts::Parts;
use crate::playlists::notice;
use crate::shelf::Reader;
use crate::words::Words;

/// The order that leaves only what is in the blacklist.
pub const BLOCKED: &str = "blacklistedFolders";

/// A folder of the library with every one below it that has songs.
#[derive(Debug, Clone, PartialEq)]
pub struct Folder {
    pub path: SharedString,
    pub name: SharedString,
    /// What it is in.
    pub place: SharedString,
    /// Those below it are counted too.
    pub song_count: usize,
    /// It or one that it is in is in the blacklist.
    pub is_blocked: bool,
    /// It is in the blacklist by itself, so it can be taken out.
    pub is_listed: bool,
    /// The user added it; those below come with it.
    pub is_root: bool,
    pub folders: Vec<Arc<Folder>>,
}

impl Folder {
    fn of(node: &Node, is_root: bool, blocked: &[String]) -> Arc<Self> {
        let (place, name) = split(&node.path);
        Arc::new(Self {
            name: name.to_owned().into(),
            place: place.to_owned().into(),
            song_count: node.songs.len(),
            is_blocked: is_blacklisted(&node.path, blocked),
            is_listed: blocked.contains(&node.path),
            is_root,
            folders: node.children.values().map(|node| Self::of(node, false, blocked)).collect(),
            path: node.path.clone().into(),
        })
    }
}

/// What a path is in, and its name. A drive is its own name.
pub fn split(path: &str) -> (&str, &str) {
    match path.rsplit_once(['\\', '/']) {
        Some((place, name)) if !name.is_empty() => (place, name),
        _ => ("", path),
    }
}

/// The music folders in an order by the view's name; for [`BLOCKED`], the folders of the blacklist
/// wherever they are. 3.0.5 looked for those among the music folders, which are never in it.
pub fn all(reader: &Reader, order: &str) -> Result<Vec<Arc<Folder>>, String> {
    let (trees, blocked) = reader.db(|db| Ok((trees(db)?, settings::excluded_folders(db)?)))?;
    let mut nodes: Vec<&Node> = Vec::new();
    if order == BLOCKED {
        select(trees.iter(), &blocked, &mut nodes);
        sort(&mut nodes, "aToZ");
    } else {
        nodes.extend(&trees);
        sort(&mut nodes, order);
    }
    let is_root = |node: &Node| trees.iter().any(|tree| tree.path == node.path);
    Ok(nodes.into_iter().map(|node| Folder::of(node, is_root(node), &blocked)).collect())
}

/// The songs of these folders and of those below them, as the player knows them.
pub fn songs_of(reader: &Reader, paths: &[String]) -> Result<Vec<String>, String> {
    let trees = reader.db(trees)?;
    let mut nodes = Vec::new();
    select(trees.iter(), paths, &mut nodes);
    Ok(nodes.into_iter().flat_map(|node| node.songs.iter().cloned()).collect())
}

/// Puts these in the blacklist, takes them out, or, when it is not said, turns each the other way.
pub fn block(paths: Vec<String>, value: Option<bool>, parts: &Parts, cx: &mut App) {
    let count = paths.len();
    let block = move |host: &Native| commands::blacklist_folders(host.clone(), host.app(), paths, value);
    parts.work("the blacklist of folders", cx, block, move |done, parts, cx| {
        let id = "foldersBlacklisted";
        let said = match done {
            Ok(()) if value != Some(true) => return,
            Ok(()) => {
                let words = cx.global::<Words>().count("blacklistFolderConfirmPrompt.folderBlacklisted", count);
                notice(id, words).icon("block")
            }
            Err(error) => notice(id, error).icon("error"),
        };
        parts.tell(said, cx);
    });
}

/// Takes a music folder out of the library. Its files stay where they are.
pub fn remove(path: String, parts: &Parts, cx: &mut App) {
    let remove = move |host: &Native| commands::folders_remove(host.clone(), host.app(), path);
    parts.work("remove a music folder", cx, remove, |done, parts, cx| {
        if let Err(error) = done {
            parts.tell(notice("musicFolderRemoved", error).icon("error"), cx);
        }
    });
}

/// Adds music folders and reads the songs in them. The pages hear of it from the core.
pub fn add(paths: Vec<String>, parts: &Parts, cx: &mut App) -> Task<()> {
    let Some(added) = parts.live(cx).map(|live| live.add_folders(paths)) else { return Task::ready(()) };
    let parts = parts.clone();
    cx.spawn(async move |cx| {
        if let Ok(Err(error)) = added.recv().await {
            cx.update(|cx| parts.tell(notice("musicFoldersAdded", error).icon("error"), cx));
        }
    })
}

/// Shows the folder in the file manager.
pub fn reveal(path: &str) {
    if let Err(error) = shellops::reveal_folder_in_file_explorer(path.to_owned()) {
        log::warn!("show a folder: {error}");
    }
}

#[cfg(test)]
mod tests {
    use super::split;

    #[test]
    fn a_path_is_a_place_and_a_name() {
        assert_eq!(split(r"E:\Music\Live"), (r"E:\Music", "Live"));
        assert_eq!(split("/home/music"), ("/home", "music"));
        assert_eq!(split(r"E:\"), ("", r"E:\"));
    }
}
