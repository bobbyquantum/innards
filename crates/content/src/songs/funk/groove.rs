//! How the band sits in the beat, and how a chord chart becomes a part.

use innards_dsp::Rng;
use innards_song::{Note, beats};

use crate::compose::{Notes, chord, voice_lead};

pub const BPM: f64 = 114.0;

/// How late every second sixteenth is, as part of a sixteenth. The whole band
/// shares it: a groove is an agreement.
const SWING: f64 = 0.11;

/// One player's place in the beat: a fixed habit, not random noise.
pub struct Feel {
    /// Milliseconds behind the beat; negative pushes.
    pub late: f64,
    /// How strongly each sixteenth of the bar is played.
    pub accents: [f32; 16],
    /// Milliseconds of human error on top.
    pub loose: f64,
    pub seed: u64,
}

const FLAT: [f32; 16] = [1.0; 16];

/// A hair ahead: hats pull the band forward.
pub const HATS: Feel = Feel {
    late: -5.0,
    accents: [1.0, 0.7, 0.95, 0.78, 0.92, 0.66, 1.0, 0.82, 0.97, 0.7, 0.95, 0.76, 0.9, 0.72, 1.0, 0.86],
    loose: 1.5,
    seed: 11,
};
pub const KICK: Feel = Feel { late: 0.0, accents: FLAT, loose: 0.8, seed: 12 };
/// Behind the kick: a backbeat you can lean on.
pub const SNARE: Feel = Feel {
    late: 8.0,
    accents: [1.0, 0.9, 1.0, 0.95, 0.96, 0.9, 1.0, 1.0, 1.0, 0.85, 1.0, 0.92, 1.0, 0.9, 1.0, 1.0],
    loose: 1.5,
    seed: 13,
};
pub const BASS: Feel = Feel {
    late: 6.0,
    accents: [1.0, 0.9, 0.94, 0.92, 0.95, 0.88, 0.94, 0.97, 0.97, 0.9, 0.95, 0.92, 0.95, 0.9, 0.96, 0.93],
    loose: 1.5,
    seed: 14,
};
/// Dead on the grid: the guitar is the clock.
pub const GUITAR: Feel = Feel {
    late: 0.0,
    accents: [0.96, 0.84, 1.0, 0.9, 1.0, 0.84, 0.98, 0.92, 0.95, 0.84, 1.0, 0.9, 1.0, 0.86, 0.98, 0.94],
    loose: 1.0,
    seed: 15,
};
pub const KEYS: Feel = Feel { late: 4.0, accents: FLAT, loose: 2.0, seed: 16 };
pub const HANDS: Feel = Feel {
    late: 3.0,
    accents: [1.0, 0.8, 0.92, 0.85, 0.96, 0.8, 0.95, 0.9, 0.98, 0.8, 0.92, 0.85, 0.95, 0.82, 1.0, 0.95],
    loose: 3.0,
    seed: 17,
};
pub const HORNS: Feel = Feel { late: 3.0, accents: FLAT, loose: 1.5, seed: 18 };
/// Bows need a moment to speak, so good players start early.
pub const BOWS: Feel = Feel { late: -14.0, accents: FLAT, loose: 1.0, seed: 19 };
pub const SOLO: Feel = Feel { late: 10.0, accents: FLAT, loose: 2.0, seed: 20 };

/// Milliseconds in quarter notes.
fn ms(t: f64) -> f64 {
    t * BPM / 60_000.0
}

/// Play written notes the way one member of the band would.
pub fn play(mut notes: Notes, feel: &Feel) -> Notes {
    notes.sort_by_key(|n| (n.start, n.key));
    let mut rng = Rng::new(feel.seed);
    let step = beats(0.25);
    let (mut from, mut wobble) = (i64::MIN, 0.0);
    for n in &mut notes {
        // Notes of a chord stay together.
        if n.start != from {
            from = n.start;
            wobble = rng.bipolar() as f64 * feel.loose;
        }
        let at = (n.start + step / 2).div_euclid(step);
        let swing = if at.rem_euclid(2) == 1 { 0.25 * SWING } else { 0.0 };
        n.start = (n.start + beats(swing + ms(feel.late + wobble))).max(0);
        n.vel = (n.vel * feel.accents[at.rem_euclid(16) as usize]).clamp(0.02, 1.0);
    }
    // A slide needs the note it comes from still sounding.
    for i in 1..notes.len() {
        if notes[i].slide {
            notes[i - 1].len = notes[i].start - notes[i - 1].start;
        }
    }
    notes
}

/// Soft (`?`) notes of a bass line become ghosts: a thud without a pitch.
pub fn ghosts(mut line: Notes) -> Notes {
    for n in line.iter_mut().filter(|n| n.vel < 0.5) {
        n.vel = 0.3;
        n.len = beats(0.09);
    }
    line
}

/// Chord symbols and how many beats each lasts.
pub type Chart = &'static [(&'static str, f64)];

pub fn length(chart: Chart) -> f64 {
    chart.iter().map(|c| c.1).sum()
}

/// (start, length, keys) of every chord, voice-led around `center`.
fn voiced(chart: Chart, center: u8, rootless: bool) -> Vec<(f64, f64, Vec<u8>)> {
    let names: Vec<&str> = chart.iter().map(|c| c.0).collect();
    let mut at = 0.0;
    let mut out = Vec::new();
    for ((sym, len), mut keys) in chart.iter().zip(voice_lead(&names, center)) {
        // The bass has the root; big chords do without it.
        let root = chord(sym.split('/').next().unwrap_or(sym)).1[0];
        if rootless && keys.len() > 4 {
            keys.retain(|k| k % 12 != root);
        }
        out.push((at, *len, keys));
        at += len;
    }
    out
}

/// A chart in rhythm, one pattern of sixteenths per bar, repeating. `X x o`
/// strike loud to soft, `-` is a ghost stroke, `_` holds, `.` rests, `>`
/// strikes the *next* beat's chord early.
pub fn comp(chart: Chart, center: u8, rootless: bool, bars: &[&str]) -> Notes {
    let chords = voiced(chart, center, rootless);
    let total = (length(chart) * 4.0) as usize;
    let mut out: Notes = Vec::new();
    let mut last = 0;
    for step in 0..total {
        let bar = bars[step / 16 % bars.len()].as_bytes();
        assert_eq!(bar.len(), 16, "a bar has sixteen steps");
        let c = bar[step % 16];
        let at = step as f64 * 0.25;
        let (vel, ahead) = match c {
            b'X' => (0.95, 0.0),
            b'x' => (0.78, 0.0),
            b'>' => (0.88, 1.0),
            b'o' => (0.6, 0.0),
            b'-' => (0.3, 0.0),
            b'_' => {
                out[last..].iter_mut().for_each(|n| n.len += beats(0.25));
                continue;
            }
            b'.' => continue,
            _ => panic!("`{}` in a comping pattern", c as char),
        };
        let look = (at + ahead).min(length(chart) - 0.25);
        let Some((_, _, keys)) = chords.iter().rev().find(|c| c.0 <= look) else { continue };
        last = out.len();
        out.extend(keys.iter().map(|k| Note::new(at, 0.21, *k, vel)));
    }
    out
}

/// Whole chords, held `gate` of their length.
pub fn hold(chart: Chart, center: u8, gate: f64, vel: f32) -> Notes {
    voiced(chart, center, false)
        .into_iter()
        .flat_map(|(at, len, keys)| keys.into_iter().map(move |k| Note::new(at, len * gate, k, vel)))
        .collect()
}

/// Two-handed keyboard funk: the left thumb on roots, the right hand on the
/// third and seventh. `R r` root, `O` octave, `C c` the two chord tones, `-`
/// ghost, `_` hold, `.` rest.
pub fn hambone(chart: Chart, bars: &[&str]) -> Notes {
    let mut at = 0.0;
    let mut out: Notes = Vec::new();
    let mut last = 0;
    for (sym, len) in chart {
        let (_, tones) = chord(sym);
        let low = crate::compose::nearest(tones[0], 51.0);
        let guide: Vec<u8> = [1, 3.min(tones.len() - 1)].map(|i| crate::compose::nearest(tones[i], 64.0)).into();
        for i in 0..(len * 4.0) as usize {
            let step = (at * 4.0) as usize + i;
            let (keys, vel): (Vec<u8>, f32) = match bars[step / 16 % bars.len()].as_bytes()[step % 16] {
                b'R' => (vec![low], 0.95),
                b'r' => (vec![low], 0.7),
                b'O' => (vec![low + 12], 0.9),
                b'C' => (guide.clone(), 0.98),
                b'c' => (guide.clone(), 0.72),
                b'-' => (vec![low], 0.28),
                b'_' => {
                    out[last..].iter_mut().for_each(|n| n.len += beats(0.25));
                    continue;
                }
                _ => continue,
            };
            last = out.len();
            out.extend(keys.iter().map(|k| Note::new(step as f64 * 0.25, 0.17, *k, vel)));
        }
        at += len;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::compose::mel;

    #[test]
    fn players_keep_their_place() {
        let written = mel("e1:.25 e1 e1 e1~");
        let bass = play(written.clone(), &BASS);
        let hats = play(written.clone(), &HATS);
        assert!((1..4).all(|i| hats[i].start < bass[i].start));
        // The offbeat sixteenth swings, the eighth doesn't.
        assert!(bass[1].start - written[1].start > bass[2].start - written[2].start + 15);
        assert_eq!(bass[2].end(), bass[3].start);
    }

    #[test]
    fn charts_in_rhythm() {
        let c: Chart = &[("Em9", 4.0), ("A13", 4.0)];
        let n = comp(c, 64, true, &["x_-............>"]);
        // Four notes each: three strokes a bar, the root left to the bass.
        assert_eq!(n.len(), 24);
        assert_eq!(n[0].len, beats(0.21) + beats(0.25));
        assert!(n.iter().all(|n| n.start >= beats(3.75) || n.key % 12 != 4));
        assert!(n[8..12].iter().any(|n| n.key % 12 == 1), "the push already has A13's third");
    }
}
