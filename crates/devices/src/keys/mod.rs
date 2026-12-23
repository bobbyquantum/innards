//! Keyboard instruments.

use crate::DeviceDef;
use crate::acoustic::parts;

mod amp;
mod celesta;
mod clavi;
mod grand;
mod harpsi;
mod reeds;
mod tines;

#[cfg(test)]
mod tests;

pub const DEVICES: &[DeviceDef] = &[grand::DEF, tines::DEF, reeds::DEF, clavi::DEF, harpsi::DEF, celesta::DEF];
