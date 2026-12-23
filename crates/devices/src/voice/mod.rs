//! Instruments that sing the words written on their notes.
//!
//! * [`singer`] — one voice, finished like a record; `singer.live` answers
//!   at once for playing by hand
//! * [`choral`] — a section or a whole choir, chords welcome
//! * [`popvox`] — a tuned pop lead with harmonies, doubles and echo throws
//! * [`talkbox`] — a synth that speaks
//!
//! All of them are built around the `singer` kernel, which sings with
//! look-ahead: it needs to know a note 0.24 s before it sounds, so that
//! consonants come before the beat and the vowel lands on it. The mixer
//! compensates that delay. [`parts`] holds what they share.

use crate::DeviceDef;

mod choral;
mod parts;
mod popvox;
mod singer;
mod talkbox;

#[cfg(test)]
mod tests;

pub const DEVICES: &[DeviceDef] = &[singer::DEF, singer::LIVE, choral::DEF, popvox::DEF, talkbox::DEF];
