//! Electrical circuits: schematic model and real-time solver.
//!
//! [`model`] is what the schematic editor edits and files store. The solver
//! turns it into equations and runs it at audio rate.

pub mod model;

pub use model::{Circuit, Part, PartKind, PortInfo, Wire};
