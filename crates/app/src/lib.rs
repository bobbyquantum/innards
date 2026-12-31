//! The studio application.
//!
//! [`desk::Desk`] holds everything behind the interface; views draw it.

#[cfg_attr(target_family = "wasm", path = "audio_web.rs")]
pub mod audio;
#[cfg(not(target_family = "wasm"))]
pub mod cli;
#[cfg(any(test, target_family = "wasm"))]
mod chirps;
#[cfg(any(test, target_family = "wasm"))]
mod delay;
pub mod desk;
pub mod early;
#[cfg(not(target_family = "wasm"))]
pub mod endings;
pub mod fixture;
pub mod gm;
mod handover;
pub mod history;
pub mod library;
pub mod links;
pub mod midi;
#[cfg(not(target_family = "wasm"))]
pub mod mishap;
pub mod news;
pub mod notes;
pub mod packs;
pub mod parts;
#[cfg(not(target_family = "wasm"))]
pub mod plugin;
pub mod recovery;
mod saving;
pub mod shell;
#[cfg(not(target_family = "wasm"))]
pub mod film;
#[cfg(not(target_family = "wasm"))]
pub mod shot;
pub mod sung;
#[cfg(test)]
mod stress;
mod take;
pub mod tape;
pub mod updates;
pub mod versions;
pub mod views;

pub use desk::{Desk, Dock, Place};
pub use shell::Shell;
pub use views::home::PICTURES;
