//! Acoustic instruments, modelled physically or shaped by hand.

use crate::DeviceDef;

mod bells;
mod bowed;
mod contrabass;
mod ensemble;
mod harp;
mod horns;
mod mallets;
pub(crate) mod parts;
mod sitar;
mod steel;
mod strum;
mod upright;
mod wind;

#[cfg(test)]
pub(crate) mod bench;
#[cfg(test)]
mod tests;

pub const DEVICES: &[DeviceDef] = &[strum::DEF, steel::DEF, upright::DEF, contrabass::DEF, bowed::DEF, ensemble::DEF, wind::DEF, horns::DEF, harp::DEF, sitar::DEF, mallets::DEF, bells::DEF];
#[cfg(test)]
mod neck_tests;
