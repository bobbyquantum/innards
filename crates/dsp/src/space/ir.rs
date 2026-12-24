//! Impulse responses: loaded from samples or imagined from a few words.

use super::parts::{BUTTERWORTH, Svf, seat};
use crate::kernel::Rng;
use crate::math::{exp2, hermite};
use crate::sample::Sample;

/// Longest response kept, in seconds.
const LONGEST: f32 = 10.0;

/// Left and right, same length.
pub(crate) type Response = [Vec<f32>; 2];

/// Resample, trim and level a recorded response.
pub(crate) fn from_sample(s: &Sample, sr: f32) -> Response {
    let step = s.sample_rate.max(1.0) / sr;
    let len = ((s.len() as f32 / step) as usize).clamp(1, (LONGEST * sr) as usize);
    let side = |x: &[f32]| -> Vec<f32> {
        let g = |i: isize| x.get(i.max(0) as usize).copied().filter(|v| v.is_finite()).unwrap_or(0.0);
        (0..len)
            .map(|i| {
                let p = i as f64 * step as f64;
                let k = p as isize;
                let t = (p - k as f64) as f32;
                if t == 0.0 { g(k) } else { hermite(g(k - 1), g(k), g(k + 1), g(k + 2), t) }
            })
            .collect()
    };
    let cut = s.seconds() > LONGEST;
    finish([side(s.left()), side(s.right())], cut, sr)
}

/// Drop the silent end, fade the last of a response that was `cut` short,
/// and scale so that steady music comes out as loud as it went in.
fn finish(mut ir: Response, cut: bool, sr: f32) -> Response {
    let top = ir.iter().flatten().fold(0.0f32, |m, v| m.max(v.abs()));
    let heard = |x: &Vec<f32>| x.iter().rposition(|v| v.abs() > 3e-5 * top).unwrap_or(0);
    let len = (heard(&ir[0]).max(heard(&ir[1])) + 1).min((LONGEST * sr) as usize);
    let fade = if cut { ((0.05 * sr) as usize).min(len / 4) } else { 0 };
    let g = (2.0 * loudness(&[1.0]) / (loudness(&ir[0]) + loudness(&ir[1])).max(1e-12)).sqrt() as f32;
    for x in &mut ir {
        x.truncate(len);
        for (i, v) in x.iter_mut().rev().enumerate() {
            *v *= g * ((i as f32 + 1.0) / (fade as f32 + 1.0)).min(1.0);
        }
    }
    ir
}

/// Energy after a filter that falls about 3 dB per octave above 300 Hz, like
/// the average spectrum of music.
fn loudness(ir: &[f32]) -> f64 {
    let mut b = [0.0f64; 2];
    // The filter needs a while to fall silent after the response.
    ir.iter()
        .chain(std::iter::repeat_n(&0.0, 1024))
        .map(|x| {
            let x = *x as f64;
            b[0] = 0.963 * b[0] + x * 0.296_516_4;
            b[1] = 0.57 * b[1] + x * 1.052_691_3;
            (b[0] + b[1] + x * 0.1848).powi(2)
        })
        .sum()
}

/// Seconds to -60 dB, estimated from when 90% and 99.9% of the energy is in.
pub(crate) fn decay_time(ir: &[f32], sr: f32) -> f32 {
    let total: f64 = ir.iter().map(|v| (*v as f64).powi(2)).sum();
    let mut left = total;
    let (mut a, mut b) = (0, ir.len());
    for (i, v) in ir.iter().enumerate() {
        if left > 0.1 * total {
            a = i;
        }
        left -= (*v as f64).powi(2);
        if left < 0.001 * total {
            b = i;
            break;
        }
    }
    (3.0 * (b.saturating_sub(a)) as f32 / sr).clamp(0.05, 60.0)
}

/// 32 levels over the length, 0..1 for -60..0 dB, for drawing.
pub(crate) fn picture(ir: &[f32]) -> [f32; 32] {
    let n = ir.len().div_ceil(32).max(1);
    let mut v = [0.0f32; 32];
    for (v, c) in v.iter_mut().zip(ir.chunks(n)) {
        *v = c.iter().map(|x| x * x).sum::<f32>().sqrt();
    }
    let top = v.iter().fold(1e-12f32, |m, x| m.max(*x));
    v.map(|x| (1.0 + 20.0 * (x / top).max(1e-9).log10() / 60.0).max(0.0))
}

/// Description of an imagined place.
#[derive(Clone, Debug)]
struct Place {
    /// Decay times around 125 Hz, 500 Hz, 2 kHz and 8 kHz.
    decay: [f32; 4],
    /// Level of the same bands in the tail.
    colour: [f32; 4],
    /// Seconds before the first reflection, and until the tail is dense.
    gap: f32,
    build: f32,
    /// Level of the distinct first reflections against the tail.
    early: f32,
    /// Fraction of samples that carry sound: 1 is smooth, 0.001 is leaves.
    density: f32,
    /// Resonances: (Hz, seconds, level).
    modes: &'static [(f32, f32, f32)],
    /// Distinct echoes of the whole place: (seconds, level).
    echoes: &'static [(f32, f32)],
}

const NOWHERE: Place = Place {
    decay: [1.6, 1.5, 1.2, 0.6],
    colour: [0.9, 1.0, 0.8, 0.5],
    gap: 0.012,
    build: 0.02,
    early: 0.5,
    density: 1.0,
    modes: &[],
    echoes: &[],
};

/// Resonances of a small metal tin, a pipe of 1.2 m, and a tiled room.
const TIN: &[(f32, f32, f32)] = &[
    (620.0, 0.16, 1.0), (934.0, 0.13, 0.8), (1480.0, 0.15, 1.0), (1890.0, 0.09, 0.6), (2510.0, 0.12, 0.8),
    (3170.0, 0.08, 0.7), (4240.0, 0.07, 0.5), (5630.0, 0.05, 0.4), (7110.0, 0.04, 0.3),
];
const PIPE: &[(f32, f32, f32)] = &[
    (71.5, 0.9, 0.6), (214.0, 1.0, 1.0), (358.0, 0.9, 0.9), (500.0, 0.8, 0.8), (644.0, 0.7, 0.7), (787.0, 0.6, 0.6),
    (930.0, 0.5, 0.5), (1073.0, 0.45, 0.4), (1216.0, 0.4, 0.35), (1502.0, 0.3, 0.3),
];
const TILES: &[(f32, f32, f32)] = &[(118.0, 0.7, 0.5), (164.0, 0.6, 0.5), (233.0, 0.6, 0.4), (331.0, 0.5, 0.3)];
const TUNNEL: &[(f32, f32, f32)] = &[(43.0, 3.0, 0.5), (61.0, 2.8, 0.5), (87.0, 2.6, 0.4), (124.0, 2.2, 0.3)];

/// First match wins, so more specific names come first.
fn known(word: &str) -> Option<Place> {
    let p = NOWHERE;
    Some(match word {
        "cathedral" | "dome" | "basilica" => Place { decay: [6.8, 6.2, 4.4, 1.7], colour: [0.8, 1.0, 0.75, 0.35], gap: 0.028, build: 0.11, early: 0.25, ..p },
        "church" | "chapel" | "abbey" => Place { decay: [3.4, 3.3, 2.6, 1.2], gap: 0.018, build: 0.05, early: 0.35, ..p },
        "hall" | "concert" | "theatre" | "theater" | "opera" => Place { decay: [2.6, 2.2, 1.8, 0.9], gap: 0.02, build: 0.035, early: 0.6, ..p },
        "chamber" | "studio" => Place { decay: [1.1, 1.3, 1.2, 0.7], gap: 0.005, build: 0.008, early: 0.5, ..p },
        "room" | "bedroom" | "kitchen" | "office" => Place { decay: [0.5, 0.42, 0.35, 0.22], gap: 0.003, build: 0.004, early: 0.9, ..p },
        "closet" | "booth" | "car" | "box" => Place { decay: [0.16, 0.10, 0.07, 0.05], colour: [1.2, 1.0, 0.6, 0.4], gap: 0.001, build: 0.001, early: 1.0, ..p },
        "bathroom" | "shower" | "tiles" => Place { decay: [0.7, 0.9, 1.1, 0.8], colour: [0.7, 0.9, 1.1, 0.9], gap: 0.002, build: 0.004, early: 0.9, modes: TILES, ..p },
        "stairwell" | "stairs" | "staircase" => Place { decay: [2.4, 2.6, 2.1, 1.0], gap: 0.006, build: 0.03, early: 0.9, echoes: &[(0.031, 0.5), (0.063, 0.35), (0.094, 0.25)], ..p },
        "warehouse" | "factory" | "hangar" | "garage" => Place { decay: [4.2, 3.6, 2.3, 0.9], gap: 0.022, build: 0.06, early: 0.6, echoes: &[(0.12, 0.35)], ..p },
        "stadium" | "arena" => Place { decay: [3.8, 3.2, 2.0, 0.7], gap: 0.05, build: 0.15, early: 0.3, echoes: &[(0.21, 0.5), (0.43, 0.3), (0.66, 0.15)], ..p },
        "tunnel" | "subway" | "underpass" => Place { decay: [5.2, 4.2, 2.6, 1.0], colour: [1.2, 1.0, 0.6, 0.3], gap: 0.008, build: 0.05, early: 0.8, modes: TUNNEL, echoes: &[(0.019, 0.7), (0.038, 0.5), (0.057, 0.4), (0.076, 0.3)], ..p },
        "cave" | "cavern" | "grotto" => Place { decay: [3.0, 3.8, 2.4, 0.8], colour: [1.1, 1.0, 0.6, 0.25], gap: 0.015, build: 0.09, early: 0.5, density: 0.2, ..p },
        "tin" | "can" | "bucket" | "metal" => Place { decay: [0.05, 0.12, 0.18, 0.09], colour: [0.2, 0.8, 1.0, 0.7], gap: 0.0004, build: 0.0005, early: 0.8, modes: TIN, ..p },
        "pipe" | "tube" | "well" | "drain" => Place { decay: [0.8, 0.9, 0.6, 0.25], colour: [0.5, 0.5, 0.35, 0.2], gap: 0.003, build: 0.01, early: 0.4, modes: PIPE, echoes: &[(0.007, 0.7), (0.014, 0.5), (0.021, 0.35)], ..p },
        // Trunks and leaves scatter highs more than lows and never merge
        // into a smooth tail.
        "forest" | "woods" | "jungle" | "trees" => Place { decay: [0.5, 0.9, 1.5, 1.2], colour: [0.25, 0.6, 1.0, 0.7], gap: 0.014, build: 0.12, early: 0.15, density: 0.006, ..p },
        "canyon" | "mountain" | "mountains" | "valley" => Place { decay: [1.6, 1.8, 1.3, 0.5], colour: [0.8, 1.0, 0.6, 0.2], gap: 0.09, build: 0.2, early: 0.1, density: 0.05, echoes: &[(0.42, 0.8), (0.91, 0.5), (1.47, 0.32), (2.2, 0.18)], ..p },
        "underwater" | "ocean" | "submarine" => Place { decay: [4.5, 2.6, 0.7, 0.2], colour: [1.3, 0.9, 0.12, 0.02], gap: 0.006, build: 0.08, early: 0.2, ..p },
        "space" | "void" | "heaven" | "dream" => Place { decay: [7.0, 9.0, 9.0, 5.0], colour: [0.5, 0.9, 1.0, 0.7], gap: 0.05, build: 0.6, early: 0.0, ..p },
        "plate" => Place { decay: [1.6, 2.1, 2.0, 1.4], colour: [0.7, 1.0, 1.0, 0.9], gap: 0.0, build: 0.003, early: 0.0, ..p },
        _ => return None,
    })
}

/// FNV-1a, so that an unknown word always means the same place.
fn hash(word: &str) -> u64 {
    word.bytes().fold(0xcbf2_9ce4_8422_2325, |h, b| (h ^ b as u64).wrapping_mul(0x100_0000_01b3))
}

fn invented(word: &str) -> Place {
    let mut r = Rng::new(hash(word));
    let mid = 0.3 * 20f32.powf(r.unit());
    let mut p = NOWHERE;
    p.decay = [mid * (0.6 + r.unit()), mid, mid * (0.5 + 0.6 * r.unit()), mid * (0.15 + 0.6 * r.unit())];
    p.colour = std::array::from_fn(|_| 0.3 + r.unit());
    p.gap = 0.002 + 0.04 * r.unit() * r.unit();
    p.build = 0.004 * 40f32.powf(r.unit());
    p.early = r.unit();
    p.density = if r.unit() < 0.3 { 0.01 + 0.1 * r.unit() } else { 1.0 };
    p.modes = [&[][..], TIN, PIPE, TILES, TUNNEL][r.next_u32() as usize % 5];
    p
}

/// Build the place described by `text`.
fn describe(text: &str) -> Place {
    let text = text.to_lowercase();
    let words: Vec<&str> = text.split(|c: char| !(c.is_alphanumeric() || c == '.')).filter(|w| !w.is_empty()).collect();
    let (mut time, mut bright, mut seconds) = (1.0f32, 1.0f32, None);
    let mut place = None;
    let mut unknown = None;
    for w in &words {
        match *w {
            "huge" | "giant" | "vast" | "endless" => time *= 1.7,
            "big" | "large" | "long" => time *= 1.35,
            "small" | "little" | "short" => time *= 0.6,
            "tiny" => time *= 0.35,
            "dark" | "warm" | "old" | "soft" => bright *= 0.55,
            "bright" | "glass" | "ice" | "marble" => bright *= 1.6,
            _ => {
                if let Some(s) = w.trim_end_matches('s').parse::<f32>().ok().filter(|s| *s > 0.0) {
                    // "infinity" is a number, too.
                    seconds = Some(s.clamp(0.02, LONGEST));
                } else if place.is_none() {
                    place = known(w);
                    unknown = unknown.or(Some(*w));
                }
            }
        }
    }
    let mut p = place.unwrap_or_else(|| unknown.map_or(NOWHERE, invented));
    if let Some(s) = seconds {
        time = s / p.decay[1];
    }
    for (i, d) in p.decay.iter_mut().enumerate() {
        let tilt = bright.powf(i as f32 / 3.0);
        *d = (*d * time * tilt).clamp(0.02, LONGEST);
    }
    p.colour[3] *= bright;
    p.gap *= time.sqrt();
    p.build *= time.sqrt();
    p
}

/// Synthesise the response of a described place.
pub(crate) fn imagine(text: &str, sr: f32) -> Response {
    let p = describe(text);
    let mut rng = Rng::new(hash(text));
    let slowest = p.decay.iter().fold(0.0f32, |m, d| m.max(*d));
    let echo = p.echoes.iter().fold(0.0f32, |m, e| m.max(e.0));
    let len = ((p.gap + 3.0 * p.build + 1.1 * slowest + echo).min(LONGEST) * sr) as usize;
    let gap = (p.gap * sr) as usize;
    let mut ir = tail(&p, len.max(64), gap, sr, &mut rng);
    ring(&p, &mut ir, gap, sr, &mut rng);

    // Level of the diffuse part so far, against which the rest is set.
    let energy: f32 = ir[0].iter().map(|v| v * v).sum();
    reflect(&p, &mut ir, energy.sqrt(), sr, &mut rng);
    let dry = ir.clone();
    for &(t, g) in p.echoes {
        let at = (t * sr) as usize;
        for (y, x) in ir.iter_mut().zip(&dry) {
            for i in at..y.len() {
                y[i] += g * x[i - at];
            }
        }
    }
    finish(ir, true, sr)
}

/// Noise in four bands, each with its own decay.
fn tail(p: &Place, len: usize, gap: usize, sr: f32, rng: &mut Rng) -> Response {
    let mut out = [vec![0.0; len], vec![0.0; len]];
    // Crossovers between 125 Hz, 500 Hz, 2 kHz and 8 kHz.
    let mut split = [Svf::default(); 3];
    for (s, hz) in split.iter_mut().zip([250.0, 1000.0, 4000.0]) {
        s.set(hz, BUTTERWORTH, sr);
    }
    let fall = p.decay.map(|d| exp2(-9.965_784 / (d * sr)));
    let mut level = p.colour;
    // Sparse noise needs taller pulses for the same energy.
    let (sparse, tall) = (p.density < 1.0, (1.0 / p.density).sqrt());
    for i in 0..len - gap.min(len - 1) {
        let t = i as f32 / sr;
        let mut noise = || {
            if sparse {
                if rng.unit() < p.density { rng.bipolar() * tall } else { 0.0 }
            } else {
                rng.bipolar()
            }
        };
        let x = [noise(), noise()];
        let onset = 1.0 - (-(t + 0.5 / sr) / p.build.max(1e-4)).exp();
        let a = split[1].tick(x);
        let low = split[0].tick(a.low);
        let high = split[2].tick(a.high);
        for c in 0..2 {
            let v = level[0] * low.low[c] + level[1] * low.high[c] + level[2] * high.low[c] + level[3] * high.high[c];
            out[c][(i + gap).min(len - 1)] = v * onset;
        }
        for (l, f) in level.iter_mut().zip(fall) {
            *l *= f;
        }
    }
    out
}

/// Add the place's resonances.
fn ring(p: &Place, ir: &mut Response, gap: usize, sr: f32, rng: &mut Rng) {
    let energy: f32 = ir[0].iter().map(|v| v * v).sum();
    for &(hz, seconds, level) in p.modes {
        // A mode with amplitude a holds a²·T/27.6·sr of energy.
        let a = 0.5 * level * (energy * 27.6 / (seconds * sr) / p.modes.len() as f32).sqrt();
        let fall = exp2(-9.965_784 / (seconds * sr));
        for side in ir.iter_mut() {
            let phase = rng.unit();
            let detuned = hz * (1.0 + 0.004 * rng.bipolar());
            let mut g = a * 1.6;
            for (i, v) in side.iter_mut().skip(gap).enumerate() {
                *v += g * crate::math::sin2pi((detuned as f64 * i as f64 / sr as f64).fract() as f32 + phase);
                g *= fall;
                if g < 1e-7 {
                    break;
                }
            }
        }
    }
}

/// First reflections: distinct, panned, thinning out into the tail.
fn reflect(p: &Place, ir: &mut Response, level: f32, sr: f32, rng: &mut Rng) {
    const COUNT: usize = 22;
    let span = (4.0 * p.gap + 2.0 * p.build).max(0.004);
    for i in 0..COUNT {
        let x = (i as f32 + rng.unit()) / COUNT as f32;
        let at = ((p.gap + span * x * x.sqrt()) * sr) as usize;
        let g = seat(rng.bipolar()).map(|g| g * p.early * level * 0.45 * (1.0 - 0.8 * x));
        let sign = if rng.unit() < 0.5 { -1.0 } else { 1.0 };
        for (side, g) in ir.iter_mut().zip(g) {
            // Each bounce is a short smear rather than a click.
            let mut v = sign * g;
            for s in side.iter_mut().skip(at).take(40) {
                *s += v * 0.45;
                v *= 0.55;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::quality::band_rt60;
    use super::*;

    #[test]
    fn places_differ_as_their_names_say() {
        let sr = 48_000.0;
        let rt = |t: &str, hz: f32| band_rt60(&imagine(t, sr)[0], hz, sr);
        for (name, hz, want) in [("cathedral", 500.0, 6.2), ("chamber", 500.0, 1.3), ("car", 1000.0, 0.09), ("bright hall 3s", 500.0, 3.0)] {
            let got = rt(name, hz);
            println!("{name}: {got:.2} s at {hz} Hz");
            assert!((got / want - 1.0).abs() < 0.3, "{name}: {got} s, wanted {want}");
        }
        assert!(rt("dark hall", 6000.0) < 0.75 * rt("hall", 6000.0));
        assert_eq!(imagine("grandma's attic", sr), imagine("grandma's attic", sr));
        assert_ne!(imagine("zorp", sr)[0].len(), imagine("blip", sr)[0].len());
        for t in ["", "tin can", "forest", "tunnel", "canyon", "pipe", "underwater", "void", "?!", "0s", "9999 s room", "infinity", "inf", "infinity pool", "tunnel 1e9", "tunnel 1e-30"] {
            let ir = imagine(t, sr);
            assert!(ir[0].len() == ir[1].len() && ir.iter().flatten().all(|v| v.is_finite()), "{t}");
            assert!(ir[0].iter().any(|v| v.abs() > 1e-3), "{t} is silent");
        }
    }
}
