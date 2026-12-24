//! Native signal processing for innards.
//!
//! Real-time rules for everything reachable from [`Kernel::process`]: no
//! allocation, no locks, no I/O, no panics; output stays finite whatever
//! comes in. See `docs/ARCHITECTURE.md`.
//!
//! Each module owns a `DEFS` table; add it to [`TABLES`] to register it.

#![allow(clippy::approx_constant, clippy::excessive_precision, clippy::needless_range_loop)]

pub mod core;
pub mod dynamics;
pub mod fft;
pub mod filter;
pub mod kernel;
pub mod math;
pub mod measure;
pub mod osc;
pub mod physical;
pub mod pitch;
pub mod sample;
pub mod sampler;
pub(crate) mod simd;
pub mod singer;
pub mod space;
pub mod spectral;
pub mod testkit;
pub mod time;
pub mod words;

pub use kernel::{
    BLOCK, Config, Kernel, KernelDef, KernelSpec, MAX_INPUTS, MAX_OUTPUTS, MakeCtx, PortDef, Rng,
    SamplePool, Zone, find, port, registry,
};
pub use sample::{MOST_WAV, Sample};

/// All kernel tables, in palette order.
pub(crate) static TABLES: &[&[KernelDef]] = &[
    core::DEFS,
    osc::DEFS,
    physical::DEFS,
    sampler::DEFS,
    singer::DEFS,
    filter::DEFS,
    dynamics::DEFS,
    time::DEFS,
    space::DEFS,
    pitch::DEFS,
    spectral::DEFS,
];

/// Pronounce the lyrics of a phrase, one string per note, as ids for the
/// singer's `syllable` port. Host thread only.
pub fn syllable_ids(words: &[&str]) -> Vec<u32> {
    singer::assign(words).iter().map(singer::intern).collect()
}

/// The same for a part of which the notes are known: each number also carries
/// how its note should be sung, planned with the whole line in view.
pub fn planned_syllables(notes: &[singer::Sung], words: &[&str]) -> Vec<u32> {
    let syllables = singer::assign(words);
    let ideas = singer::lines::plan(notes, &syllables);
    syllables.iter().zip(ideas).map(|(s, i)| i.onto(singer::intern(s))).collect()
}
