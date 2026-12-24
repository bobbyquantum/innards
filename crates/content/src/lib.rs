//! Generated factory samples and demo songs.
//!
//! * [`factory`] — every factory sample is a recipe in Rust, rendered on
//!   first use.
//! * [`compose`] — a small language for writing songs in code.
//! * [`fretboard`] — guitar parts as strings, frets and two hands.
//! * [`songs`] — the demos.
//! * [`promise`] — what songs of today rely on in later versions.
//! * [`report`] — "listening" by measurement: loudness, balance, spectrogram.

pub mod compose;
pub mod factory;
pub mod fretboard;
pub mod promise;
pub mod report;
pub mod songs;

pub use compose::Composer;
