//! Core logic for RustOptima.
//!
//! Ground rules that every module follows:
//! - Nothing here reads or writes the game's memory or injects into it.
//!   We only touch the game's own config files, Steam launch options and
//!   documented Windows settings.
//! - Every change is snapshotted before it is written and can be undone.

pub mod bench;
pub mod config_file;
pub mod error;
pub mod game;
pub mod history;
pub mod settings;
pub mod system;
pub mod tweaks;

pub use error::{Error, Result};
