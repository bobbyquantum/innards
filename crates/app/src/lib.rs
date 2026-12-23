//! The studio application.
//!
//! [`desk::Desk`] holds everything behind the interface; views draw it.

pub mod audio;
pub mod cli;
pub mod desk;
pub mod fixture;
pub mod history;
pub mod library;
pub mod notes;
pub mod parts;
pub mod recovery;
mod saving;
pub mod shell;
pub mod shot;
pub mod sung;
#[cfg(test)]
mod stress;
mod take;
pub mod tape;
pub mod versions;
pub mod views;

pub use desk::{Desk, Dock, Place};
pub use shell::Shell;
