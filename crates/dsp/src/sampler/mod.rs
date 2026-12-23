//! Multi-sample playback, drums, slicing, granular, tape; and the offline
//! edits that prepare samples for them.

use crate::kernel::KernelDef;

pub mod edit;
pub mod granular;
pub(crate) mod player;
pub(crate) mod read;
pub mod tape;

pub use edit::{detect_slices, fade, find_loop, normalize, reverse, trim, trim_silence};

pub const DEFS: &[KernelDef] = &[player::SAMPLER, player::SLICER, granular::DEF, tape::DEF];
