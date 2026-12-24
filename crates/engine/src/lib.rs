//! innards — a modular synthesis engine where every device is an open patch.
//!
//! Pipeline: [`Patch`] (hierarchical, editable) → [`flatten`] → [`compile`]
//! → [`Program`] (flat register machine) → hot-swapped into an [`Engine`]
//! on the audio thread by a [`Host`].

pub mod builder;
mod chip;
pub mod compile;
pub mod engine;
pub mod file;
pub mod edit;
pub mod flatten;
pub mod graph;
mod layout;
pub mod library;
pub mod prim;
pub mod program;
mod reel;
pub mod tree;
pub mod voices;

pub use builder::{Chip, Feedback, PatchBuilder, Sig};
pub use compile::{
    CompileInfo, CompileOptions, MAX_VOICES, PARAM_CAPACITY, ParamInfo, ParamRegistry, Signal, Tap,
    compile, compile_with, migration_map,
};
pub use engine::{
    Clock, Engine, Event, EventSender, Host, PAST, PROBE_LEN, PROBES, ParamBank, Timed, Trouble, WATCH_LEN, WATCHES,
};
pub use edit::{Fragment, listen_at};
pub use flatten::flatten;
pub use graph::{
    Edge, Meta, Node, NodeId, NodeKind, Patch, Port, Section, View, find_by_labels, level_key,
    node_key, patch_at, patch_at_mut,
};
pub use innards_circuit as circuit;
pub use innards_dsp as dsp;
pub use layout::{layout, layout_spaced};
pub use prim::{Curve, ParamSpec, Prim, Unit};
pub use program::{Costs, Program};
pub use voices::{Hand, VoiceMode};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompileError(pub String);

impl std::fmt::Display for CompileError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for CompileError {}

#[cfg(test)]
mod tests;
