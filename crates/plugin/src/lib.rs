//! An instrument of innards inside other music programs.
//!
//! * [`player`] — the instrument with its knobs, notes and presets. It knows
//!   nothing about any kind of plugin.
//! * `au` — the same as an Audio Unit, the kind of plugin that macOS brings.
//! * [`vst3`] — the same as a VST3, which Windows needs.
//!
//! * [`face`] — the front panel and the wiring behind it, with `view` and
//!   `window` to show them.
//!
//! A trial: only one instrument. See docs/PLUGIN.md.

pub mod face;
pub mod player;
mod view;
pub mod vst3;
mod window;

#[cfg(target_os = "macos")]
pub mod au;
