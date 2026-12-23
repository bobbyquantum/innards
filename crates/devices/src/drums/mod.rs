//! Drum machines: [`kit`] plays samples, [`thump`] makes its own.

use std::sync::Arc;

use innards_engine::Patch;

use crate::DeviceDef;

mod kit;
mod thump;

pub use kit::{kit, pad};

macro_rules! kits {
    ($($id:literal),*) => {
        &[$(DeviceDef { id: $id, build: || kit::factory($id), presets: kit::presets }),*]
    };
}

pub const KITS: &[DeviceDef] = kits!["kit", "kit.tight", "kit.room", "kit.dusty", "kit.eight", "kit.nine", "kit.break", "kit.metal", "kit.glitch", "kit.perc"];

pub const MACHINES: &[DeviceDef] = &[DeviceDef { id: "thump", build: thump as fn() -> Arc<Patch>, presets: thump::presets }];

fn thump() -> Arc<Patch> {
    thump::thump()
}
