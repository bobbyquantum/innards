//! innards — a modular synthesis engine where every device is an open patch.
//!
//! Pipeline: [`Patch`] (hierarchical, editable) → [`flatten`] → [`compile`]
//! → [`Program`] (flat register machine) → hot-swapped into an [`Engine`]
//! on the audio thread by a [`Host`].

pub mod builder;
pub mod compile;
pub mod engine;
pub mod file;
pub mod flatten;
pub mod graph;
pub mod library;
pub mod prim;
pub mod program;
pub mod voices;

pub use builder::{PatchBuilder, Sig};
pub use compile::{
    CompileInfo, CompileOptions, MAX_VOICES, ParamInfo, ParamRegistry, Signal, compile,
    compile_with_info, migration_map,
};
pub use engine::{Engine, Event, EventSender, Host, ParamBank};
pub use flatten::flatten;
pub use graph::{
    Edge, Node, NodeId, NodeKind, Patch, Port, level_key, node_key, patch_at, patch_at_mut,
};
pub use prim::Prim;
pub use program::Program;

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
