//! Nemora for Windows drawn with GPUI instead of a WebView (docs/gpui).
//!
//! The binary (`main.rs`) only reads its arguments and opens the window; everything it draws
//! lives here, so tests and the parity stand reach it the same way.

pub mod capture;
pub mod covers;
pub mod css;
pub mod data;
pub mod filter;
pub mod fonts;
pub mod geometry;
pub mod gradient;
pub mod layers;
pub mod outside;
pub mod player;
pub mod primitives;
pub mod reveal;
pub mod shell;
pub mod strings;
pub mod theme;
