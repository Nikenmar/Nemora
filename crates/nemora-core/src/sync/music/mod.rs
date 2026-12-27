//! The music itself: files cut into pieces, pieces in the storage, files put together again.

mod layout;
pub(crate) mod pieces;

use std::collections::HashMap;
use std::io::Write;

pub use pieces::Piece;
pub(crate) use pieces::{HEAD, content_len, path_of, piece_at};

use super::Result;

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
    /// The contents of pieces that are small enough to be held, by the same.
    fn small(&mut self, ids: &[&str]) -> Result<HashMap<String, Vec<u8>>>;
    /// Writes the content of one piece as it comes.
    fn get(&mut self, id: &str, to: &mut dyn Write, watch: Watch) -> Result<()>;
}
