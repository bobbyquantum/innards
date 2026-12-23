//! Stock effects.
//!
//! * [`mixing`] — EQ, dynamics, level and image; [`strips`] combines them
//!   into channel, master and vocal chains
//! * [`movement`] — modulation, tape, vinyl, lo-fi
//! * [`perform`] — auto filter, stutter, mangle
//! * [`space`] — echoes and reverbs
//! * [`voice`] — tuning, harmony, vocoder, robot
//! * [`pitch`] — shifters and spectral effects
//!
//! [`parts`] holds what they share.

use std::sync::Arc;

use innards_engine::Patch;

use crate::{DeviceDef, Preset};

mod mixing;
mod movement;
pub(crate) mod parts;
mod perform;
mod pitch;
mod space;
mod strips;
mod voice;

const fn def(id: &'static str, build: fn() -> Arc<Patch>, presets: fn() -> Vec<Preset>) -> DeviceDef {
    DeviceDef { id, build, presets }
}

pub const DEVICES: &[DeviceDef] = &[
    def("eq", mixing::eq, mixing::eq_presets),
    def("comp", mixing::comp, mixing::comp_presets),
    def("glue", mixing::glue, mixing::glue_presets),
    def("limiter", mixing::limiter, mixing::limiter_presets),
    def("gate", mixing::gate, mixing::gate_presets),
    def("transient", mixing::transient, mixing::transient_presets),
    def("squash", mixing::squash, mixing::squash_presets),
    def("sat", mixing::sat, mixing::sat_presets),
    def("clip", mixing::clip, mixing::clip_presets),
    def("utility", mixing::utility, mixing::utility_presets),
    def("duck", mixing::duck, mixing::duck_presets),
    def("channel", strips::channel, strips::channel_presets),
    def("master", strips::master, strips::master_presets),
    def("chorus", movement::chorus, movement::chorus_presets),
    def("ensemble", movement::ensemble, movement::ensemble_presets),
    def("flanger", movement::flanger, movement::flanger_presets),
    def("phaser", movement::phaser, movement::phaser_presets),
    def("rotary", movement::rotary, movement::rotary_presets),
    def("tremolo", movement::tremolo, movement::tremolo_presets),
    def("tape", movement::tape, movement::tape_presets),
    def("vinyl", movement::vinyl, movement::vinyl_presets),
    def("lofi", movement::lofi, movement::lofi_presets),
    def("filter", perform::filter, perform::filter_presets),
    def("stutter", perform::stutter, perform::stutter_presets),
    def("echo", space::echo, space::echo_presets),
    def("taps", space::taps, space::taps_presets),
    def("dub", space::dub, space::dub_presets),
    def("plate", space::plate, space::plate_presets),
    def("hall", space::hall, space::hall_presets),
    def("room", space::room, space::room_presets),
    def("spring", space::spring, space::spring_presets),
    def("gated", space::gated, space::gated_presets),
    def("shimmer", space::shimmer, space::shimmer_presets),
    def("convolve", space::convolve, space::convolve_presets),
    def("cloud", space::cloud, space::cloud_presets),
    def("tune", voice::tune, voice::tune_presets),
    def("choir", voice::choir, voice::choir_presets),
    def("shift", pitch::shift, pitch::shift_presets),
    def("octaver", pitch::octaver, pitch::octaver_presets),
    def("freqshift", pitch::freqshift, pitch::freqshift_presets),
    def("vocoder", voice::vocoder, voice::vocoder_presets),
    def("freeze", pitch::freeze, pitch::freeze_presets),
    def("blur", pitch::blur, pitch::blur_presets),
    def("denoise", pitch::denoise, pitch::denoise_presets),
    def("robot", voice::robot, voice::robot_presets),
    def("vocal", strips::vocal, strips::vocal_presets),
    def("mangle", perform::mangle, perform::mangle_presets),
];

#[cfg(test)]
mod tests;
