//! Reverbs.

mod cloud;
mod convolve;
mod hall;
mod ir;
mod nonlin;
mod parts;
mod plate;
pub mod quality;
mod room;
mod shimmer;
mod spring;
mod tank;

use crate::kernel::KernelDef;

pub const DEFS: &[KernelDef] = &[
    plate::DEF,
    hall::DEF,
    room::DEF,
    shimmer::DEF,
    spring::DEF,
    nonlin::DEF,
    convolve::DEF,
    cloud::DEF,
];

#[cfg(test)]
mod tests;
