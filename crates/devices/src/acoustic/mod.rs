//! Acoustic instruments, modelled physically or shaped by hand.

use crate::DeviceDef;

mod bells;
mod bowed;
mod ensemble;
mod harp;
mod mallets;
pub(crate) mod parts;
mod sitar;
mod strum;
mod upright;

#[cfg(test)]
pub(crate) mod bench;
#[cfg(test)]
mod tests;

pub const DEVICES: &[DeviceDef] = &[strum::DEF, upright::DEF, bowed::DEF, ensemble::DEF, harp::DEF, sitar::DEF, mallets::DEF, bells::DEF];
