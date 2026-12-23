//! Devices made of simulated electronics. Open one, open the circuit node
//! inside it, change a resistor while it plays.
//!
//! * [`amps`] — guitar and bass amplifiers

use std::sync::Arc;

use innards_engine::Patch;

use crate::{DeviceDef, Preset};

mod amps;
mod parts;

const fn def(id: &'static str, build: fn() -> Arc<Patch>, presets: fn() -> Vec<Preset>) -> DeviceDef {
    DeviceDef { id, build, presets }
}

pub const DEVICES: &[DeviceDef] = &[
    def("crunchamp", amps::crunch, amps::crunch_presets),
    def("highgain", amps::highgain, amps::highgain_presets),
];

#[cfg(test)]
mod bench;
#[cfg(test)]
mod tests;
