//! An instrument of innards inside other music programs.
//!
//! * [`player`] — the instrument with its knobs, notes and presets. It knows
//!   nothing about any kind of plugin.
//! * `au` — the same as an Audio Unit, the kind of plugin that macOS brings.
//!
//! A trial: one instrument, and no window of its own. See docs/PLUGIN.md.

pub mod player;

#[cfg(target_os = "macos")]
pub mod au;
