//! Delays, modulation effects, tape, vinyl and buffer tricks.

mod chorus;
mod echo;
mod ensemble;
mod flanger;
mod instep;
mod lofi;
mod looper;
mod multitap;
pub(crate) mod parts;
mod phaser;
mod rotary;
mod stutter;
mod tape;
mod tapestop;
mod tremolo;
mod vinyl;

use crate::kernel::KernelDef;

pub const DEFS: &[KernelDef] = &[
    echo::DEF,
    multitap::DEF,
    chorus::DEF,
    ensemble::DEF,
    flanger::DEF,
    phaser::DEF,
    rotary::DEF,
    tremolo::DEF,
    tape::DEF,
    vinyl::DEF,
    lofi::DEF,
    stutter::DEF,
    instep::DEF,
    tapestop::DEF,
    looper::DEF,
];

#[cfg(test)]
mod tests;
