//! The view's translations in Rust (docs/gpui/04-logic-to-rust.md, L8): the i18next catalogue format
//! the view's strings are kept in, and the locale formatting of dates, numbers and lists under it.

pub mod bundled;
pub mod catalog;
pub mod intl;
mod js;
pub mod trans;

pub use catalog::{Catalog, Options, Value};
pub use trans::{Component, Own, Piece};
