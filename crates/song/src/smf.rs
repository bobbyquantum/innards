//! Standard MIDI Files: what other music programs read and write. They know
//! notes, controllers, tempo and words, but no sound: an instrument is only a
//! number from a list of 128 (“General MIDI”). Choosing the devices for these
//! numbers, and the number for a device, is up to the caller.
//!
//! [`read`] takes whatever is there and says in plain words what it had to
//! leave out. It never fails on damage that leaves some music.
//!
//! [`write`] puts down a song as it sounds: loops are played out, and what is
//! muted is missing. One MIDI track per instrument track, drums on channel 10.
//! Files have 15 channels for the others, so the sixteenth goes to a second
//! *port* (meta event 21); programs that don't know those play it on channel 1.
//!
//! A note that [slides](crate::Note::slide) becomes a note that overlaps the
//! one before by [`SLUR`], with *portamento control* (controller 84) just
//! ahead of it, which names the key it comes from. That is what the standard
//! has for it: such synths glide without striking again. Others play legato,
//! and reading the file gives back the slide.

mod read;
#[cfg(test)]
mod tests;
mod words;
mod write;

use crate::model::{Key, Lane, Marker, Note, PPQ, Tick};
use crate::tempo::TempoPoint;

pub use read::read;
pub use write::{Written, write};

/// What a MIDI file says. Times are ticks from its start.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Music {
    pub name: String,
    /// Who has the rights, or what else it begins with.
    pub about: String,
    /// Words that fit the notes of no part, for the notes about the song.
    pub words: String,
    /// Nothing if it doesn't say: then it is 120.
    pub tempo: Vec<TempoPoint>,
    pub signature: Option<(u8, u8)>,
    pub key: Option<Key>,
    pub markers: Vec<Marker>,
    pub parts: Vec<Part>,
    /// What couldn't be taken along, as sentences for the user.
    pub remarks: Vec<String>,
}

/// What one instrument plays.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Part {
    /// Empty if the file has none that means only this part.
    pub name: String,
    pub voice: Voice,
    pub gain_db: f32,
    pub pan: f32,
    /// By start and key.
    pub notes: Vec<Note>,
    pub lanes: Vec<Lane>,
}

/// An instrument as General MIDI knows them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Voice {
    /// 0 to 127; for drums which kit it is.
    pub program: u8,
    pub drums: bool,
}

/// How long a note goes on into the one that slides away from it.
pub const SLUR: Tick = PPQ / 96;

/// The last moment that is read or written: 19 hours at 120. Files can't say
/// more than twice that from one event to the next.
const LATEST: Tick = 1 << 27;

/// The volume that General MIDI starts with is 0 dB here.
const USUAL_VOLUME: f32 = 100.0;
/// Quieter than this is silence, as on the faders.
const SILENCE: f32 = -60.0;
/// Widest pitch bend in semitones, as for [`crate::Target::Bend`].
const WIDEST: f32 = 12.0;

/// Volume (controller 7) and expression (11) as dB, by the curve that General
/// MIDI recommends.
fn level(volume: f32, expression: f32) -> f32 {
    let x = volume / USUAL_VOLUME * expression / 127.0;
    if x <= 0.0 { SILENCE } else { (40.0 * x.log10()).clamp(SILENCE, 12.0) }
}

/// The same backwards, `less` dB quieter.
fn volume(db: f32, less: f32) -> u8 {
    if db <= SILENCE { 0 } else { (USUAL_VOLUME * 10f32.powf((db - less) / 40.0)).round().clamp(0.0, 127.0) as u8 }
}

/// What the highest volume of 127 stands for, in dB.
fn loudest() -> f32 {
    40.0 * (127.0 / USUAL_VOLUME).log10()
}

/// 64 is the middle, although it isn't.
fn pan(v: f32) -> f32 {
    if v >= 64.0 { (v - 64.0) / 63.0 } else { (v - 64.0) / 64.0 }
}

fn pan_value(x: f32) -> u8 {
    (64.0 + x * if x >= 0.0 { 63.0 } else { 64.0 }).round().clamp(0.0, 127.0) as u8
}

/// A bend as a share of its range, −1..1.
fn bent(v: u16) -> f32 {
    let x = v as f32 - 8192.0;
    if x > 0.0 { x / 8191.0 } else { x / 8192.0 }
}

fn bend_value(x: f32) -> u16 {
    (8192.0 + x * if x > 0.0 { 8191.0 } else { 8192.0 }).round().clamp(0.0, 16383.0) as u16
}

/// Controllers that this module knows.
mod cc {
    pub const BANK: u8 = 0;
    pub const WHEEL: u8 = 1;
    pub const DATA: u8 = 6;
    pub const VOLUME: u8 = 7;
    pub const PAN: u8 = 10;
    pub const EXPRESSION: u8 = 11;
    pub const FINE_DATA: u8 = 38;
    pub const PEDAL: u8 = 64;
    pub const GLIDE_FROM: u8 = 84;
    /// Which setting `DATA` is for; `NRPN` are a maker's own.
    pub const NRPN: [u8; 2] = [98, 99];
    pub const RPN: [u8; 2] = [100, 101];
    pub const SOUND_OFF: u8 = 120;
    pub const RESET: u8 = 121;
    pub const NOTES_OFF: u8 = 123;
}

/// Kinds of meta events.
mod meta {
    pub const TEXT: u8 = 0x01;
    pub const RIGHTS: u8 = 0x02;
    pub const NAME: u8 = 0x03;
    pub const INSTRUMENT: u8 = 0x04;
    pub const LYRIC: u8 = 0x05;
    pub const MARKER: u8 = 0x06;
    pub const PORT: u8 = 0x21;
    pub const END: u8 = 0x2f;
    pub const TEMPO: u8 = 0x51;
    pub const SIGNATURE: u8 = 0x58;
    pub const KEY: u8 = 0x59;
    /// For what only one program understands. Ours begin with [`super::OURS`].
    pub const PRIVATE: u8 = 0x7f;
}

/// Ahead of a key and the exact lyric of the note there: the plain words are
/// for other programs, and don't say how to sing them. 7D is free for all.
const OURS: &[u8] = &[0x7d, b'i', b'n', b'n'];
