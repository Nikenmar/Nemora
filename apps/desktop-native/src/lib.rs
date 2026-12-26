//! Nemora for Windows drawn with GPUI instead of a WebView.
//!
//! The binary (`main.rs`) only reads its arguments and opens the window; everything it draws
//! lives here, so tests and the parity stand reach it the same way.

pub mod artist_pictures;
pub mod bench;
pub mod capture;
pub mod cards;
pub mod cloud;
pub mod conflicts;
pub mod covers;
pub mod css;
pub mod data;
pub mod deck;
pub mod drag;
pub mod duels;
pub mod filter;
pub mod folders;
pub mod fonts;
#[cfg(windows)]
pub mod frame;
pub mod games;
pub mod geometry;
pub mod gradient;
pub mod guessr;
pub mod layers;
pub mod look;
pub mod lyrics;
pub mod motion;
pub mod navigation;
pub mod network;
pub mod online;
pub mod online_info;
pub mod outside;
pub mod pages;
pub mod parts;
pub mod picks;
pub mod picture;
pub mod pins;
pub mod player;
pub mod playlists;
pub mod primitives;
pub mod prompts;
pub mod reveal;
pub mod search;
pub mod selection;
pub mod settings;
pub mod shapes;
pub mod shelf;
pub mod shell;
pub mod song_list;
pub mod song_menu;
pub mod songs;
pub mod sound_file;
pub mod stats;
pub mod system;
pub mod tags;
pub mod theme;
pub mod things;
pub mod tierlists;
pub mod timing;
pub mod visuals;
pub mod welcome;
pub mod words;
