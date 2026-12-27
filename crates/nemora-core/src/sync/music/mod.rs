//! The music itself: files cut into pieces, pieces in the storage, files put together again.

mod bin;
mod carry;
mod genuine;
mod layout;
pub(crate) mod pieces;
mod standing;
#[cfg(test)]
mod tests;

use std::collections::HashMap;
use std::io::Write;

pub(crate) use bin::keep_deleted;
pub use bin::{
    KEPT_FOR, Kept, clean, deleted_by_others, discard, empty, in_bin, is_there, keep_here, lacking, on_no_device,
    restore, stored,
};
pub use carry::{Carried, Coming, Folder, Pace, PlainFolder, Replace, change, safe_path, send, take};
pub(crate) use genuine::flaw;
pub use pieces::Piece;
pub(crate) use pieces::{HEAD, Recipe, content_len, path_of, piece_at};
pub(crate) use standing::keep;
#[cfg(test)]
pub(crate) use standing::note_sent;
pub use standing::{Away, Mine, Standing, Wish, look_at_files, name_of, settle, somewhere_else, standing, wanted};

use super::Result;
use crate::db::Db;

/// Lends the library for the moments it is needed, never while a file or the network is waited for.
pub type Library<'a> = &'a dyn Fn(&mut dyn FnMut(&mut Db) -> Result<()>) -> Result<()>;

/// Told how many more bytes have gone by; says whether to go on.
pub type Watch<'a> = &'a mut dyn FnMut(u64) -> bool;

/// Where the pieces are kept: beside the facts and documents of a [`Storage`](super::Storage), and
/// never in their way.
pub trait Pieces {
    /// The pieces there are, by name, each with what [`Pieces::get`] knows it by.
    fn there(&mut self) -> Result<HashMap<String, String>>;
    /// Puts pieces there as this device's, all of them or none. `false`: somebody else goes by the
    /// same name and was faster; ask what is there and try again.
    fn put(&mut self, device: &str, pieces: &[Piece], message: &str, watch: Watch) -> Result<bool>;
    /// Ways into this storage that can be used at the same time; [`Pieces::there`] was asked before.
    /// One connection over a long distance does not fill the line.
    fn lanes(&mut self) -> Vec<&mut (dyn Pieces + Send)>;
    /// The contents of pieces that are small enough to be held, by the same.
    fn small(&mut self, ids: &[&str]) -> Result<HashMap<String, Vec<u8>>>;
    /// Takes away the pieces of which `pieces` says so, by their name and the time anything was last put
    /// where they are; how many went. What was put there meanwhile stays, with all that is beside it.
    /// [`Pieces::there`] was asked before.
    fn drop(&mut self, pieces: &dyn Fn(&str, i64) -> bool, message: &str) -> Result<usize>;
    /// Writes the content of one piece as it comes.
    fn get(&mut self, id: &str, to: &mut dyn Write, watch: Watch) -> Result<()>;
}
