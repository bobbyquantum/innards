//! Instruments that play recordings. Each has a builder that takes any
//! samples from the project's pool, and stock versions with factory sounds.
//!
//! * [`sampler`] — notes spread over the keys
//! * [`slices`] — a loop cut into hits
//! * [`grains`] — a cloud of crumbs
//! * [`deck`] — a tape loop

use crate::DeviceDef;

mod deck;
mod grains;
mod multi;
pub(crate) mod parts;
mod slices;

pub use deck::deck;
pub use grains::grains;
pub use multi::{Character, PLAIN, sampler, spread, with_character};
pub use slices::slices;

pub const DEVICES: &[DeviceDef] = &[
    DeviceDef { id: "sampler", build: multi::keys, presets: multi::keys_presets },
    DeviceDef { id: "sampler.choir", build: multi::choir, presets: multi::choir_presets },
    DeviceDef { id: "sampler.strings", build: multi::strings, presets: multi::strings_presets },
    DeviceDef { id: "sampler.brass", build: multi::brass, presets: multi::brass_presets },
    DeviceDef { id: "sampler.stabs", build: multi::stabs, presets: multi::stab_presets },
    DeviceDef { id: "sampler.upright", build: multi::upright, presets: multi::upright_presets },
    DeviceDef { id: "sampler.flute", build: multi::flute, presets: multi::flute_presets },
    DeviceDef { id: "sampler.guitar", build: multi::guitar, presets: multi::guitar_presets },
    DeviceDef { id: "sampler.hits", build: multi::hits, presets: multi::hits_presets },
    DeviceDef { id: "sampler.chops", build: multi::chops, presets: multi::chops_presets },
    DeviceDef { id: "slices", build: || slices("slices", "factory/loops/break/brickwork 96"), presets: slices::presets },
    DeviceDef { id: "grains", build: || grains("grains", "factory/textures/vowels"), presets: grains::presets },
    DeviceDef { id: "deck", build: || deck("deck", "factory/loops/melody/felt letters 90"), presets: deck::presets },
];
