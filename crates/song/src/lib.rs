//! Songs: the project model, and the engine that plays it.
//!
//! * [`model`] — what the user edits. Plain immutable-style data with `Arc`s,
//!   so a snapshot for undo is one cheap clone.
//! * [`tempo`] — ticks ↔ seconds.
//! * [`score`] — the model compiled into sorted events, audio regions and
//!   automation the audio thread can read.
//! * [`rig`] — the audio thread: transport, tracks, mixer, worker threads.
//! * [`studio`] — the host side. [`Studio::sync`] makes the rig match a
//!   project, whatever changed.
//! * [`render`](mod@render) — offline bounce through the same rig.
//! * [`file`] — songs on disk, each in one file or in a folder.

mod course;
mod ear;
pub mod file;
mod joints;
pub mod links;
pub mod model;
pub mod pedal;
pub mod pins;
mod pool;
pub mod pack;
pub mod render;
pub mod rig;
pub mod score;
pub mod smf;
pub mod studio;
pub mod tempo;
mod trail;
pub mod zip;

pub use model::{
    param_specs,
    AudioClip, Clip, Content, Device, Group, Key, Lane, Marker, Note, PPQ, Point, Project, SCALES, Send,
    Strip, Target, Tick, Track, TrackKind, beats,
};
pub use ear::EarSender;
pub use links::{Control, Sends};
pub use render::{Files, Outcome, Part, RenderOptions, Rendered, Rendering, render, render_into};
#[cfg(target_family = "wasm")]
pub use pool::help;
pub use pool::Flush;
pub use rig::{AudioSide, MAX_FRAMES};
pub use innards_engine::Event;
pub use model::{MASTER, NOTE_NAMES, note_name, proper_name};
pub use studio::{LiveSender, Meter, Recorded, Studio, side_chain_loops, silent_patch};
pub use tempo::{TempoMap, TempoPoint};

#[cfg(test)]
mod tests;
#[cfg(test)]
mod torture;
