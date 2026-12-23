//! Devices made of simulated electronics. Open one, open the circuit node
//! inside it, change a resistor while it plays.
//!
//! * [`amps`] — guitar and bass amplifiers
//! * [`drums`] — a drum machine
//! * [`filter`] — four analogue filters in one
//! * [`pedals`] — overdrive, distortion, fuzzes, wah, phaser, ring modulator
//! * [`strips`] — valve and transistor colour, compressor
//! * [`synth`] — a mono synthesizer

use std::sync::Arc;

use innards_engine::Patch;

use crate::{DeviceDef, Preset};

mod amps;
mod drums;
mod filter;
mod parts;
mod pedals;
mod strips;
mod synth;

const fn def(id: &'static str, build: fn() -> Arc<Patch>, presets: fn() -> Vec<Preset>) -> DeviceDef {
    DeviceDef { id, build, presets }
}

pub const DEVICES: &[DeviceDef] = &[
    def("cleanamp", amps::clean, amps::clean_presets),
    def("crunchamp", amps::crunch, amps::crunch_presets),
    def("highgain", amps::highgain, amps::highgain_presets),
    def("bassamp", amps::bass, amps::bass_presets),
    def("breadboard", drums::breadboard, drums::breadboard_presets),
    def("overdrive", pedals::overdrive, pedals::overdrive_presets),
    def("distortion", pedals::distortion, pedals::distortion_presets),
    def("germanium", pedals::germanium, pedals::germanium_presets),
    def("silicon", pedals::silicon, pedals::silicon_presets),
    def("octavefuzz", pedals::octavefuzz, pedals::octavefuzz_presets),
    def("wah", pedals::wah, pedals::wah_presets),
    def("fetphaser", pedals::fetphaser, pedals::fetphaser_presets),
    def("ringmod", pedals::ringmod, pedals::ringmod_presets),
    def("valves", strips::valves, strips::valves_presets),
    def("transistors", strips::transistors, strips::transistors_presets),
    def("fetcomp", strips::fetcomp, strips::fetcomp_presets),
    def("circuitfilter", filter::circuitfilter, filter::circuitfilter_presets),
    def("laddermono", synth::laddermono, synth::laddermono_presets),
];

#[cfg(test)]
mod bench;
#[cfg(test)]
mod tests;
