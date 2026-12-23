//! The studio application.
//!
//! [`desk::Desk`] holds everything behind the interface; views draw it.

pub mod audio;
pub mod cli;
pub mod desk;
pub mod history;
pub mod library;

pub use desk::{Desk, Dock, Place};
