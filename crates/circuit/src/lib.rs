//! Electrical circuits: schematic model and real-time solver.
//!
//! [`model`] is what the schematic editor edits and files store. The solver
//! turns it into equations and runs it at audio rate.

#![allow(clippy::needless_range_loop)]

mod device;
mod mna;
pub mod model;
pub mod net;
mod oversample;
pub mod solver;
pub mod stock;

pub use mna::pot_ohms;
pub use model::{Circuit, Part, PartKind, PortInfo, Pt, Wire};
pub use net::{Netlist, Warning, nets};
pub use solver::{CircuitSim, NewtonStats};
