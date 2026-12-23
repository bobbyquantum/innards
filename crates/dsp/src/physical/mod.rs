//! Physical models: strings, bars, membranes, tubes.
//!
//! Two families. Things that ring after being struck (bars, bells, drums,
//! piano strings, tines) are banks of tuned resonators ([`modes`]): exact
//! pitch, exact decay, unconditionally stable. Things that are plucked or
//! driven continuously (strings, bows, reeds, flutes) are waveguides
//! ([`line`]).

use crate::kernel::KernelDef;

pub mod epiano;
pub mod fingers;
pub(crate) mod line;
pub mod membrane;
pub mod modal;
pub(crate) mod modes;
pub mod piano;
pub mod soundbox;
pub mod string;
pub mod wind;

pub const DEFS: &[KernelDef] = &[
    string::DEF,
    wind::BOW,
    wind::REED,
    wind::FLUTE,
    modal::DEF,
    membrane::DEF,
    piano::DEF,
    epiano::DEF,
    fingers::DEF,
    soundbox::DEF,
];
