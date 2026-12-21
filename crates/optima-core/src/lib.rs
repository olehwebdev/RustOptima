//! Core logic for RustOptima.
//!
//! Ground rules that every module follows:
//! - Nothing here reads or writes the game's memory or injects into it.
//!   We only touch the game's own config files, Steam launch options and
//!   documented Windows settings.
//! - Every change is snapshotted before it is written and can be undone.

pub mod activity;
pub mod bench;
pub mod capture;
pub mod config_file;
pub mod error;
pub mod game;
pub mod graphics;
pub mod health;
pub mod history;
pub mod launch_options;
pub mod optimize;
pub mod recorder;
pub mod scan;
pub mod session;
pub mod settings;
pub mod store;
pub mod system;
pub mod tweaks;
pub mod vdf;
pub mod windows;

pub use error::{Error, Result};
