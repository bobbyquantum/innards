//! The notes. Everything grows out of one theme: the same low note again and
//! again, and from it a leap that reaches a little higher each time: a sixth,
//! a seventh, an octave. At the very end the sixth turns major.

use crate::compose::*;
use innards_song::{Note, beats};

/// Eight bars in D minor, a quarter-note pickup first; 32 beats.
pub fn theme() -> Notes {
    mel("a3:1  | f4:2.5 e4:.5 d4:1  | e4:3 a3:1  | g4:2.5 f4:.5 e4:1  | f4:3 a3:1 \
         | a4:2 g4:.5 f4:.5 g4:1  | a4:1.5 bb4:.5 c5:2  | bb4:1.5 a4:.5 f4:1 g4:1  | e4:3")
}

/// Upside down around the point halfway between A3 and D♭5. Every minor third
/// becomes a major one: the mirror of D minor is D♭ major.
pub fn mirror(n: Notes) -> Notes {
    n.into_iter().map(|mut n| {
        n.key = 130 - n.key;
        n
    }).collect()
}

/// `steps` up or down the scale with this many flats' worth of D minor:
/// `tonic` is the pitch class of the minor key.
pub fn within(n: Notes, tonic: u8, steps: i32) -> Notes {
    const MINOR: [i32; 7] = [0, 2, 3, 5, 7, 8, 10];
    n.into_iter().map(|mut n| {
        let k = n.key as i32 - tonic as i32;
        let (oct, pc) = (k.div_euclid(12), k.rem_euclid(12));
        // A leading note counts as the seventh step.
        let at = MINOR.iter().rposition(|m| *m <= pc).unwrap_or(0) as i32;
        let to = at + steps + 7 * oct;
        n.key = (MINOR[to.rem_euclid(7) as usize] + 12 * to.div_euclid(7) + tonic as i32) as u8;
        n
    }).collect()
}

/// How a line is played: velocities along a curve of (beat, value), notes tied
/// under a slur except before the beats in `breaths`.
pub fn sung(mut n: Notes, shape: &[(f64, f32)], breaths: &[f64]) -> Notes {
    n.sort_by_key(|n| n.start);
    for n in &mut n {
        // `!` and `?` in the notation still count.
        n.vel = (curve(shape, n.start as f64 / 960.0) * n.vel / 0.75).clamp(0.02, 1.0);
    }
    for i in 0..n.len() {
        let next = n[i].end();
        let slurred = n.iter().any(|m| m.start == next) && !breaths.iter().any(|b| beats(*b) == next);
        n[i].len += if slurred { beats(0.04) } else { -beats(0.09).min(n[i].len / 5) };
    }
    n
}

pub fn curve(points: &[(f64, f32)], at: f64) -> f32 {
    let i = points.partition_point(|p| p.0 <= at);
    match (i.checked_sub(1).map(|i| points[i]), points.get(i)) {
        (Some(a), Some(b)) => a.1 + (b.1 - a.1) * ((at - a.0) / (b.0 - a.0)) as f32,
        (Some(a), None) => a.1,
        (None, Some(b)) => b.1,
        _ => 0.75,
    }
}

/// Broken chords: `chords` are (keys, beats); `order` picks from the keys and
/// starts anew with every chord.
pub fn broken(chords: &[(&str, f64)], order: &[usize], step: f64) -> Notes {
    let (mut out, mut at) = (Vec::new(), 0.0);
    for (keys, len) in chords {
        let keys: Vec<u8> = keys.split_whitespace().map(key).collect();
        for i in 0..(len / step).round() as usize {
            let k = order[i % order.len()];
            let vel = if i == 0 { 0.8 } else if i % 2 == 0 { 0.66 } else { 0.56 };
            out.push(Note::new(at + i as f64 * step, step, keys[k % keys.len()] + 12 * (k / keys.len()) as u8, vel));
        }
        at += len;
    }
    out
}

/// A drum roll: strokes a little uneven, along a curve of loudness.
pub fn roll(key: u8, from: f64, to: f64, step: f64, shape: &[(f64, f32)]) -> Notes {
    let n = ((to - from) / step).round() as usize;
    let strokes = (0..n).map(|i| {
        let t = from + i as f64 * step;
        // One hand is always a little stronger.
        Note::new(t, step, key, curve(shape, t) * if i % 2 == 0 { 1.0 } else { 0.88 })
    });
    strokes.collect::<Notes>().human(step * 0.09, 0.08, key as u64 + n as u64)
}

/// The second voice of the canon: the theme a bar later and a ninth lower.
pub fn answer(n: Notes, tonic: u8) -> Notes {
    within(n, tonic, -8)
}

// ---- harp, plucked strings and motors -----------------------------------------

pub const HARP: &[(&str, f64)] = &[
    ("bb2 f3 a3 d4 f4", 4.0),
    ("a2 e3 g3 c4 e4", 4.0),
    ("g2 d3 g3 b3 d4", 4.0),
    ("f2 d3 a3 d4 f4", 4.0),
    ("a2 f3 a3 c4 f4", 2.0),
    ("a2 e3 a3 c4 e4", 2.0),
    ("f#2 d3 a3 c4 d4", 4.0),
    ("g2 d3 bb3 d4 f4", 2.0),
    ("bb2 e3 g3 d4 e4", 2.0),
    ("a2 e3 a3 d4 e4", 2.0),
];

/// D♭ major with borrowed colours, on its way to D.
pub const MIRROR_CHORDS: &[(&str, f64)] = &[
    ("ab3 db4 f4 ab4", 4.0),
    ("gb3 bb3 db4 gb4", 4.0),
    ("gb3 bb3 eb4 gb4", 4.0),
    ("f3 ab3 c4 f4", 4.0),
    ("f3 bb3 db4 f4", 4.0),
    ("g3 bb3 db4 f4", 4.0),
    ("ab3 c4 eb4 ab4", 2.0),
    ("gb3 bb3 db4 eb4", 2.0),
    ("gb3 ab3 db4 eb4", 2.0),
    ("f#3 a3 d4 f#4", 2.0),
];
pub const MIRROR_BASS: &str = "f2:1.5 f2 f2:1 | eb2:1.5 eb2 bb1:1 | b1:1.5 b1 gb2:1 | bb1:1.5 bb1 f2:1 \
     | gb2:1.5 gb2 db2:1 | g2:1.5 g2 eb2:1 | ab2:1.5 ab2 ab2:1 | ab2:1.5 ab2:.5 a2:1.5 a2:.5";

pub const CANON_CHORDS: &[(&str, f64)] = &[
    ("d3 a3 d4 f4", 4.0),
    ("e3 a3 c4 e4", 4.0),
    ("d3 g3 bb3 d4", 2.0),
    ("e3 g3 c4 e4", 2.0),
    ("d3 f3 bb3 d4", 4.0),
    ("e3 a3 c4 e4", 2.0),
    ("e3 g3 c4 e4", 2.0),
    ("f3 a3 c4 f4", 4.0),
    ("d3 g3 bb3 d4", 4.0),
    ("e3 a3 d4 e4", 2.0),
    ("e3 a3 c#4 e4", 2.0),
];

/// Over the pedal: every bar lies a step higher and rubs harder against the A.
pub const PEDAL_CHORDS: &[(&str, f64)] = &[
    ("d3 a3 d4 f4", 4.0),
    ("e3 a3 c#4 e4", 4.0),
    ("d3 g3 bb3 d4", 4.0),
    ("f3 bb3 db4 f4", 4.0),
    ("f3 a3 d4 f4", 4.0),
    ("g3 bb3 eb4 g4", 4.0),
    ("g3 bb3 d4 g4", 4.0),
    ("bb3 d4 f4 bb4", 2.0),
    ("bb3 db4 f4 bb4", 2.0),
    ("a3 c#4 g4 bb4", 4.0),
];

pub const PEAK_F: &[(&str, f64)] = &[
    ("f3 ab3 c4 f4", 4.0),
    ("f3 ab3 db4 f4", 4.0),
    ("f3 bb3 db4 f4", 4.0),
    ("e3 ab3 db4 e4", 4.0),
    ("eb3 ab3 c4 eb4", 2.0),
    ("eb3 g3 bb3 eb4", 2.0),
    ("eb3 ab3 c4 eb4", 2.0),
    ("eb3 gb3 b3 eb4", 2.0),
    ("f3 bb3 db4 f4", 2.0),
    ("f3 g3 c4 f4", 2.0),
    ("f3 g3 c4 f4", 2.0),
    ("e3 g3 c4 e4", 2.0),
];
pub const PEAK_A: &[(&str, f64)] = &[
    ("e3 a3 c4 e4", 4.0),
    ("e3 g3 b3 e4", 4.0),
    ("f3 a3 d4 f4", 2.0),
    ("d3 g3 b3 d4", 2.0),
    ("f3 a3 c4 f4", 4.0),
    ("e3 g3 b3 e4", 2.0),
    ("d3 g3 b3 d4", 2.0),
    ("e3 g3 c4 e4", 4.0),
    ("f3 a3 d4 f4", 2.0),
    ("f3 a3 c4 f4", 2.0),
    ("e3 a3 d4 e4", 2.0),
    ("e3 a3 c#4 e4", 2.0),
];
pub const PEAK_D: &[(&str, f64)] = &[
    ("f#3 a3 d4 f#4", 4.0),
    ("e3 a3 d4 e4", 4.0),
    ("g3 b3 d4 g4", 4.0),
    ("f#3 a3 d4 f#4", 4.0),
];

/// Chords as held notes, one voice per key.
pub fn held(chords: &[(&str, f64)], from: usize) -> Notes {
    let (mut out, mut at): (Notes, f64) = (Vec::new(), 0.0);
    for (keys, len) in chords {
        for k in keys.split_whitespace().skip(from).map(key) {
            // Common tones stay down.
            match out.iter_mut().find(|n| n.key == k && n.end() == beats(at)) {
                Some(n) => n.len += beats(*len),
                None => out.push(Note::new(at, *len, k, 0.75)),
            }
        }
        at += len;
    }
    out
}

/// The orchestra's drums: `X` full arm … `-` tap, on sixteenths.
pub fn taiko(low: &str, high: &str, small: &str) -> Notes {
    grid(low, 41, 0.25).with(grid(high, 43, 0.25)).with(grid(small, 45, 0.25))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_mirror_of_minor_is_major() {
        let m = mirror(theme());
        const D_FLAT_MAJOR: [u8; 7] = [1, 3, 5, 6, 8, 10, 0];
        assert!(m.iter().all(|n| D_FLAT_MAJOR.contains(&(n.key % 12))), "{m:?}");
        assert_eq!(m[0].key, key("db5"));
    }

    /// The canon must not clash: strong beats are consonant.
    #[test]
    fn the_canon_works() {
        let (a, b) = (theme().up(12), answer(theme().up(12), 2).at(4.0));
        assert_eq!(b[0].key, key("g3"));
        let at = |v: &Notes, t: i64| v.iter().find(|n| n.start <= t && t < n.end()).map(|n| n.key as i32);
        for beat in 5..32 {
            if let (Some(x), Some(y)) = (at(&a, beats(beat as f64)), at(&b, beats(beat as f64))) {
                let apart = (x - y).rem_euclid(12);
                assert!(![1, 11, 6].contains(&apart), "beat {beat}: {x} against {y}");
            }
        }
    }
}
