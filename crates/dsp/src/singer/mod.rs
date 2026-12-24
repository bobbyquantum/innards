//! A singing voice made only of arithmetic: English text becomes phones
//! ([`text`]), phones become movements ([`score`]), and movements drive a
//! model of the glottis ([`glottis`]) and the vocal tract ([`tract`]).
//!
//! Hosts turn lyrics into one [`Syllable`] per note with [`assign`], give
//! each a number with [`intern`] and send that to the kernel's `syllable`
//! port together with the note.

mod cords;
mod glottis;
mod kernel;
pub mod mouth;
mod numbers;
mod offline;
mod perform;
pub mod lines;
pub mod phone;
pub mod presets;
mod score;
#[cfg(test)]
mod apart;
#[cfg(test)]
mod tests;
pub mod table;
pub mod text;
mod throat;
mod tract;
pub mod ways;
mod words;

pub use kernel::{LOOK_AHEAD, phone_of};
pub use lines::{Idea, Sung};
pub use offline::{sing, sing_with};
pub use phone::Phone;
pub use presets::{CHOIR, PRESETS, Preset, preset};
pub use table::{get, intern};
pub use text::{Syllable, assign, is_read, line, split_line, syllabify};
pub use ways::{SIGNS, Sign, Way, is_marked, mark};

/// The whole singer, and the same one in three pieces with wires in between,
/// see [`mouth`].
pub const DEFS: &[crate::kernel::KernelDef] = &[kernel::DEF, words::DEF, cords::DEF, throat::DEF];
