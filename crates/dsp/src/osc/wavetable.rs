//! Morphing wavetables without aliasing.
//!
//! A bank is 16 single-cycle frames, stored at half-octave steps of
//! bandwidth. Playback blends two frames (position) and two bandwidths, so
//! there is always content up to at least 17 kHz, never any above 24, and
//! nothing steps while the pitch moves. Banks are built from spectra the
//! first time they are used and shared by every voice.

use std::f64::consts::{PI, TAU};
use std::sync::{Arc, OnceLock};

use super::LEVEL;
use super::blep::Blep;
use super::util::{DcBlock, bi, fin};
use crate::fft::Fft;
use crate::kernel::{BLOCK, Config, Kernel, KernelDef, MakeCtx, port};
use crate::math::{hermite, sin2pi};

pub const DEF: KernelDef = KernelDef {
    kind: "wavetable",
    title: "Wavetable",
    group: "oscillator",
    doc: "Sweeps through a bank of single-cycle waves. Config text names the bank: analog, pwm, vowels, choir, organ, pipes, digital, glass, growl, sweep, bell, comb, sync, fifths, fold, fm, bits, metal, breath, reed. Several names separated by commas load several banks, picked by `bank`. Config points (x, y), if given, draw your own cycle instead.",
    inputs: &[
        port("hz", 220.0, 20.0, 8000.0, "frequency"),
        port(
            "position",
            0.3,
            0.0,
            1.0,
            "place in the bank, blended smoothly",
        ),
        port("warp", 0.0, 0.0, 1.0, "amount of the warp below"),
        port(
            "warp mode",
            0.0,
            0.0,
            3.0,
            "0 sync, 1 bend, 2 mirror, 3 fold",
        ),
        port("pm", 0.0, -2.0, 2.0, "phase modulation in cycles"),
        port("trig", 0.0, 0.0, 1.0, "restarts the cycle, band-limited"),
        port(
            "bank",
            0.0,
            0.0,
            15.0,
            "which of the banks named in the config, counting from 0",
        ),
    ],
    outputs: &["out"],
    telemetry: "position, then one cycle of the current wave (as many points as fit)",
    make: |c, cfg| Box::new(Wavetable::new(c, cfg)),
};

pub const FRAMES: usize = 16;
/// Harmonics kept at each bandwidth level; level k holds ≤ 512 / 2^(k/2).
const HARMONICS: [usize; 19] = [
    512, 362, 256, 181, 128, 90, 64, 45, 32, 22, 16, 11, 8, 5, 4, 2, 2, 1, 1,
];
const TOP: usize = HARMONICS[0];
/// Guard samples around each stored cycle for the interpolator.
const GUARD: usize = 3;

struct Level {
    size: usize,
    /// All frames, each `size + GUARD` long and starting at sample −1.
    data: Vec<f32>,
}

/// One set of waves at all bandwidths.
pub struct Bank {
    frames: usize,
    levels: Vec<Level>,
}

/// Complex amplitudes of harmonics 0..=512.
type Spectrum = Vec<(f64, f64)>;

fn level_size(h: usize) -> usize {
    match h {
        256.. => 4096,
        64.. => 2048,
        32.. => 1024,
        8.. => 512,
        _ => 256,
    }
}

impl Bank {
    fn new(frames: Vec<Spectrum>) -> Self {
        // Equal loudness, but never let a spiky frame peak above ±1.
        let frames: Vec<Spectrum> = frames
            .into_iter()
            .map(|mut s| {
                s.resize(TOP + 1, (0.0, 0.0));
                s[0] = (0.0, 0.0);
                let power: f64 = s.iter().map(|(a, b)| 0.5 * (a * a + b * b)).sum();
                let g = LEVEL as f64 / power.sqrt().max(1e-9);
                s.iter_mut().for_each(|v| *v = (v.0 * g, v.1 * g));
                s
            })
            .collect();
        let levels = HARMONICS
            .iter()
            .map(|&h| {
                let size = level_size(h);
                let fft = Fft::new(size);
                let mut data = Vec::with_capacity(frames.len() * (size + GUARD));
                let (mut re, mut im) = (vec![0.0f32; size], vec![0.0f32; size]);
                for s in &frames {
                    re.fill(0.0);
                    im.fill(0.0);
                    // x(t) = Σ a·sin + b·cos  ⇒  bin k = (b − ja)/2 · N
                    let top = h.min(size / 2 - 1);
                    for k in 1..=top {
                        let (a, b) = s[k];
                        // Soften the band edge a little against ringing.
                        let edge = k as f64 / (top + 1) as f64;
                        let fade = if h > 8 && edge > 0.9 {
                            1.0 - 3.0 * (edge - 0.9)
                        } else {
                            1.0
                        };
                        let n = 0.5 * size as f64 * fade;
                        re[k] = (b * n) as f32;
                        im[k] = (-a * n) as f32;
                        re[size - k] = re[k];
                        im[size - k] = -im[k];
                    }
                    fft.inverse(&mut re, &mut im);
                    data.push(re[size - 1]);
                    data.extend_from_slice(&re);
                    data.extend_from_slice(&re[..2]);
                }
                Level { size, data }
            })
            .collect();
        Self {
            frames: frames.len(),
            levels,
        }
    }

    /// A single hand-drawn cycle.
    fn drawn(points: &[[f32; 2]]) -> Self {
        let mut pts: Vec<[f32; 2]> = points
            .iter()
            .map(|p| [fin(p[0], 0.0, 1.0), bi(p[1], 4.0)])
            .collect();
        pts.sort_by(|a, b| a[0].total_cmp(&b[0]));
        let at = |x: f64| {
            let x = x as f32;
            let k = pts.partition_point(|p| p[0] <= x);
            let n = pts.len();
            let (a, b) = (pts[(k + n - 1) % n], pts[k % n]);
            let (ax, bx) = (
                if k == 0 { a[0] - 1.0 } else { a[0] },
                if k == n { b[0] + 1.0 } else { b[0] },
            );
            let t = if bx > ax { (x - ax) / (bx - ax) } else { 0.0 };
            (a[1] + (b[1] - a[1]) * t) as f64
        };
        Self::new(vec![analyse(at)])
    }

    #[inline(always)]
    fn read(&self, level: usize, frame: usize, p: f32) -> f32 {
        let l = &self.levels[level];
        let x = p * l.size as f32;
        let i = (x as usize).min(l.size - 1);
        let at = frame * (l.size + GUARD) + i;
        match l.data.get(at..at + 4) {
            Some(d) => hermite(d[0], d[1], d[2], d[3], x - i as f32),
            None => 0.0,
        }
    }

    /// Bandwidth level (fractional) for a phase increment.
    #[inline(always)]
    fn level_for(inc: f32) -> f32 {
        (2.0 * (crate::math::log2(inc.abs().max(1e-6)) + 10.0)).clamp(0.0, 17.0)
    }

    /// Value at phase `p` (0..1) and frame position `pos`, for a playback
    /// speed of `inc` cycles per sample.
    #[inline(always)]
    pub fn at(&self, p: f32, pos: f32, inc: f32) -> f32 {
        let x = Self::level_for(inc);
        let lo = x.ceil();
        let keep = if x <= 0.0 { 1.0 } else { lo - x };
        let lo = lo as usize;
        let f = pos * (self.frames - 1) as f32;
        let fi = (f as usize).min(self.frames - 1);
        let ff = f - fi as f32;
        let fj = (fi + 1).min(self.frames - 1);
        let row = |l| {
            let a = self.read(l, fi, p);
            a + (self.read(l, fj, p) - a) * ff
        };
        // `keep` may be 0 when exactly on a level: level x itself fits.
        let keep = if lo as f32 == x { 1.0 } else { keep };
        let b = row(lo + 1);
        b + (row(lo) - b) * keep
    }
}

/// Spectrum of a waveform given as a function of phase.
fn analyse(f: impl Fn(f64) -> f64) -> Spectrum {
    const N: usize = 16_384;
    let mut re: Vec<f32> = (0..N).map(|i| f(i as f64 / N as f64) as f32).collect();
    let mut im = vec![0.0; N];
    Fft::new(N).forward(&mut re, &mut im);
    let k = 2.0 / N as f64;
    (0..=TOP)
        .map(|h| (-im[h] as f64 * k, re[h] as f64 * k))
        .collect()
}

/// Spectrum from (amplitude, phase in cycles) per harmonic.
fn harmonics(f: impl Fn(f64) -> (f64, f64)) -> Spectrum {
    (0..=TOP)
        .map(|h| {
            if h == 0 {
                return (0.0, 0.0);
            }
            let (a, ph) = f(h as f64);
            (a * (TAU * ph).cos(), a * (TAU * ph).sin())
        })
        .collect()
}

/// Gaussian bump on a log-frequency axis; `width` in octaves.
fn bump(h: f64, centre: f64, width: f64) -> f64 {
    let d = (h / centre).log2() / width;
    (-0.5 * d * d).exp()
}

/// Piecewise-linear lookup along a list, `t` in 0..1.
fn along(list: &[f64], t: f64) -> f64 {
    let x = t * (list.len() - 1) as f64;
    let i = (x as usize).min(list.len() - 2);
    list[i] + (list[i + 1] - list[i]) * (x - i as f64)
}

fn mix(a: &Spectrum, b: &Spectrum, t: f64) -> Spectrum {
    a.iter()
        .zip(b)
        .map(|(a, b)| (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t))
        .collect()
}

/// Fixed pseudo-random value in 0..1 per harmonic.
fn dice(seed: u64, h: f64) -> f64 {
    super::util::hash(seed.wrapping_mul(0x51_7cc1_b727), h as i64) as f64 * 0.5 + 0.5
}

/// First three formants of A E I O U, relative to a 110 Hz voice.
fn vowel(h: f64, t: f64, sharp: f64) -> f64 {
    let hz = h * 110.0;
    let f1 = along(&[270.0, 390.0, 730.0, 570.0, 300.0], t);
    let f2 = along(&[2290.0, 1990.0, 1090.0, 840.0, 870.0], t);
    let f3 = along(&[3010.0, 2550.0, 2440.0, 2410.0, 2240.0], t);
    let r = |f: f64, bw: f64, g: f64| g / (1.0 + ((hz - f) / (bw * sharp)).powi(2));
    r(f1, 90.0, 1.0) + r(f2, 110.0, 0.55) + r(f3, 170.0, 0.32) + r(3600.0, 300.0, 0.12) + 0.004
}

type Maker = fn(f64) -> Spectrum;

fn saw_wave() -> Spectrum {
    harmonics(|h| (1.0 / h, 0.0))
}

/// Every bank: its name and how to make the frame at position 0..1.
const BANKS: &[(&str, Maker)] = &[
    ("analog", |t| {
        let odd = |h: f64| (h as i64 % 2) as f64;
        let shapes = [
            harmonics(|h| (if h == 1.0 { 1.0 } else { 0.0 }, 0.0)),
            harmonics(|h| {
                let sign = if h as i64 % 4 == 1 { 0.0 } else { 0.5 };
                (odd(h) * 1.2 / (h * h), sign)
            }),
            saw_wave(),
            harmonics(|h| (odd(h) * 1.6 / h, 0.0)),
            harmonics(|h| (2.0 * (PI * h * 0.12).sin().abs() / h, 0.0)),
        ];
        let x = t * 4.0;
        let i = (x as usize).min(3);
        mix(&shapes[i], &shapes[i + 1], x - i as f64)
    }),
    ("pwm", |t| {
        let w = 0.5 - 0.46 * t;
        // Centred on the pulse, so widths morph without the edges cancelling.
        harmonics(|h| (2.0 * (PI * h * w).sin() / h, 0.25))
    }),
    ("vowels", |t| {
        harmonics(|h| (vowel(h, t, 1.0) / h.powf(0.35), 0.0))
    }),
    ("choir", |t| {
        harmonics(|h| {
            let air = 0.03 * bump(h, 45.0, 0.8);
            (
                (vowel(h, 1.0 - t, 1.7) / h.powf(0.7) + air) * (0.6 + 0.8 * dice(3, h)),
                dice(4, h),
            )
        })
    }),
    ("organ", |t| {
        // Drawbars 16' 5⅓' 8' 4' 2⅔' 2' 1⅗' 1⅓' 1', pulled one after another.
        const BAR: [f64; 9] = [1.0, 3.0, 2.0, 4.0, 6.0, 8.0, 10.0, 12.0, 16.0];
        const ORDER: [f64; 9] = [0.0, 0.3, 0.0, 0.12, 0.22, 0.4, 0.72, 0.6, 0.5];
        harmonics(|h| {
            let a = BAR
                .iter()
                .zip(ORDER)
                .filter(|(b, _)| **b == h)
                .map(|(_, o)| {
                    if o == 0.0 {
                        1.0
                    } else {
                        ((t - o) * 5.0 + 0.5).clamp(0.0, 1.0)
                    }
                })
                .sum::<f64>();
            // Tonewheel leakage keeps it from sounding sterile.
            (a + 0.004 / h, dice(5, h) * 0.25)
        })
    }),
    ("pipes", |t| {
        harmonics(|h| {
            let odd = (h as i64 % 2) as f64;
            let flute = (odd + 0.12) * (-(h - 1.0) * 0.9).exp();
            let principal = (-(h - 1.0) * 0.28).exp();
            let mixture = [3.0, 4.0, 6.0, 8.0, 12.0, 16.0, 24.0]
                .iter()
                .map(|m| {
                    if (h / m).fract() == 0.0 {
                        (-(h / m - 1.0) * 1.1).exp() * 0.35
                    } else {
                        0.0
                    }
                })
                .sum::<f64>();
            let a = if t < 0.5 {
                flute + (principal - flute) * 2.0 * t
            } else {
                principal + mixture * (2.0 * t - 1.0)
            };
            (a, dice(6, h) * 0.3)
        })
    }),
    ("digital", |t| {
        // Eight key waves of sparse strong harmonics, crossfaded.
        let x = t * 7.0;
        let i = (x as u64).min(6);
        let key = |n: u64| {
            harmonics(|h| {
                let on = dice(100 + n, h) > 0.45 + 0.4 * (h / 40.0).min(1.0) || h == 1.0;
                let a = if on && h < 90.0 {
                    dice(200 + n, h) / h.powf(0.55)
                } else {
                    0.0
                };
                (a, 0.25 * dice(7, h).round())
            })
        };
        mix(&key(i), &key(i + 1), x - i as f64)
    }),
    ("glass", |t| {
        harmonics(|h| {
            let set = [
                (1.0, 1.0),
                (4.0, 0.7),
                (9.0, 0.5),
                (11.0, 0.35),
                (16.0, 0.42),
                (23.0, 0.3),
                (29.0, 0.2),
                (37.0, 0.18),
                (47.0, 0.12),
            ];
            let a: f64 = set
                .iter()
                .enumerate()
                .filter(|(_, (n, _))| *n == h)
                .map(|(k, (_, a))| {
                    a * (0.25 + 1.2 * (PI * (t * 1.6 + k as f64 * 0.37)).sin().powi(2))
                })
                .sum();
            (a, dice(8, h))
        })
    }),
    ("growl", |t| {
        let k = 0.15 + 1.1 * t;
        analyse(|p| {
            let m = (TAU * p).sin()
                + 0.6 * (TAU * 2.0 * p + 1.0).sin() * t
                + 0.35 * (TAU * 3.0 * p).sin();
            let body = (TAU * (p + k * m)).sin();
            (body * (1.5 + 2.5 * t)).tanh() + 0.25 * (1.0 - 2.0 * p)
        })
    }),
    ("sweep", |t| {
        let c = 1.5 * (64.0f64 / 1.5).powf(t);
        harmonics(|h| {
            let low = 1.0 / (1.0 + (h / c).powi(4)).sqrt();
            ((low + 5.0 * bump(h, c, 0.16)) / h.powf(0.85), 0.0)
        })
    }),
    ("bell", |t| {
        // Harmonics nearest to a church bell's partials, two octaves up.
        let set = [
            (1.0, 0.35),
            (2.0, 0.8),
            (4.0, 1.0),
            (5.0, 0.75),
            (6.0, 0.5),
            (8.0, 0.9),
            (11.0, 0.45),
            (12.0, 0.4),
            (16.0, 0.35),
            (21.0, 0.28),
            (27.0, 0.2),
            (33.0, 0.15),
            (40.0, 0.1),
        ];
        harmonics(|h| {
            let a: f64 = set
                .iter()
                .filter(|(n, _)| *n == h)
                .map(|(n, a)| a * (-(n - 1.0) * 0.12 * (1.0 - t)).exp())
                .sum();
            (a, dice(9, h))
        })
    }),
    ("comb", |t| {
        // Two saws sliding apart: the hollow sweep of a flanged oscillator.
        let d = 0.5 - 0.47 * t;
        harmonics(|h| ((PI * h * d).cos() / h, 0.0))
    }),
    ("sync", |t| {
        let r = 1.0 + 7.0 * t;
        analyse(|p| {
            let s = (p * r).fract();
            // Fades each slave cycle in towards the reset, softening it.
            (1.0 - 2.0 * s) * (1.0 - 0.35 * p)
        })
    }),
    ("fifths", |t| {
        // Root on harmonic 2, fifth on 3, then octave and tenth join.
        harmonics(|h| {
            let v = |n: f64, g: f64| {
                if (h / n).fract() == 0.0 {
                    g * n / h
                } else {
                    0.0
                }
            };
            let up = |from: f64| ((t - from) * 3.0).clamp(0.0, 1.0);
            let a = v(2.0, 1.0)
                + v(3.0, 0.8 * up(-0.1))
                + v(4.0, 0.7 * up(0.3))
                + v(5.0, 0.6 * up(0.6));
            (a * (0.35 + 0.65 * t).powf((h / 8.0).min(3.0)), 0.0)
        })
    }),
    ("fold", |t| {
        let g = 0.25 + 3.2 * t;
        analyse(|p| ((TAU * p).sin() * g * PI * 0.5 + 0.35 * t).sin())
    }),
    ("fm", |t| {
        let i = 1.3 * t;
        analyse(|p| {
            (TAU * (p + i * (TAU * 2.0 * p).sin() + 0.25 * i * (TAU * 7.0 * p).sin() * t)).sin()
        })
    }),
    ("bits", |t| {
        let steps = (48.0 * (3.0f64 / 48.0).powf(t)).round();
        let depth = 16.0 * (1.5f64 / 16.0).powf(t);
        analyse(|p| {
            let q = (p * steps).floor() / steps;
            let x = (TAU * q).sin() * 0.7 + (TAU * 3.0 * q).sin() * 0.3;
            (x * depth).round() / depth
        })
    }),
    ("metal", |t| {
        harmonics(|h| {
            let n = h as u64;
            let prime = n > 1
                && (2..n)
                    .take_while(|d| d * d <= n)
                    .all(|d| !n.is_multiple_of(d));
            let a = if h == 1.0 {
                0.6
            } else if prime {
                (0.3 + dice(11, h)) * bump(h, 5.0 * 8.0f64.powf(t), 1.3)
            } else {
                0.05 * bump(h, 20.0, 1.5)
            };
            (a, dice(12, h))
        })
    }),
    ("breath", |t| {
        let c = 3.0 * 20.0f64.powf(t);
        harmonics(|h| {
            let a = (0.2 + dice(13, h)) * bump(h, c, 0.9) / h.sqrt() * 2.0;
            (a + if h == 1.0 { 0.35 } else { 0.0 }, dice(14, h))
        })
    }),
    ("reed", |t| {
        harmonics(|h| {
            let odd = h as i64 % 2 == 1;
            let even = 0.05 + 0.95 * t;
            let a = if odd { 1.0 } else { even };
            let nasal = 1.0 + 2.5 * bump(h, 7.0 + 6.0 * t, 0.35) + 1.2 * bump(h, 22.0, 0.3);
            (a * nasal / h.powf(1.35 - 0.35 * t), 0.0)
        })
    }),
];

/// Names accepted in the config text, in menu order.
pub fn bank_names() -> impl Iterator<Item = &'static str> {
    BANKS.iter().map(|(n, _)| *n)
}

/// The shared bank called `name`; unknown names get "analog". Builds it on
/// first use, so not for the audio thread.
pub fn bank(name: &str) -> Arc<Bank> {
    static CACHE: [OnceLock<Arc<Bank>>; BANKS.len()] = [const { OnceLock::new() }; BANKS.len()];
    let name = name.trim();
    let i = BANKS
        .iter()
        .position(|(n, _)| n.eq_ignore_ascii_case(name))
        .unwrap_or(0);
    CACHE[i]
        .get_or_init(|| {
            let frame = |k: usize| (BANKS[i].1)(k as f64 / (FRAMES - 1) as f64);
            Arc::new(Bank::new((0..FRAMES).map(frame).collect()))
        })
        .clone()
}

#[derive(Clone, Copy, PartialEq)]
enum Warp {
    Sync,
    Bend,
    Mirror,
    Fold,
}

/// What is being played: a bank and how it is bent.
#[derive(Clone, Copy, PartialEq)]
struct Source {
    bank: usize,
    warp: Warp,
}

struct Wavetable {
    /// Never empty.
    banks: Vec<Arc<Bank>>,
    sr: f32,
    p: f32,
    pm: f32,
    now: Source,
    /// Wave folder memory (first-order antiderivative antialiasing).
    fold: f32,
    /// How much of the wave is folded: 1 in that mode, after a short blend.
    /// `None` before the first frame, which begins where it should be.
    folded: Option<f32>,
    /// Blend after a change of bank or warp mode: the old one and its
    /// remaining weight.
    from: Source,
    fade: f32,
    blep: Blep,
    dc: DcBlock,
    pos: f32,
    trig: super::util::Edge,
}

/// Phase bending: a Möbius map of the circle, smooth everywhere, that races
/// through the middle of the cycle and dwells at its ends.
#[inline(always)]
fn bend(p: f32, k: f32) -> f32 {
    let (s, c) = (sin2pi(0.5 * p), sin2pi(0.5 * p + 0.25));
    let q = (s).atan2(c * k) * std::f32::consts::FRAC_1_PI;
    if q < 0.0 { 0.0 } else { q.min(0.999_999) }
}

impl Wavetable {
    fn new(c: &MakeCtx, cfg: &Config) -> Self {
        let banks = if cfg.points.len() >= 2 {
            vec![Arc::new(Bank::drawn(&cfg.points))]
        } else {
            cfg.text
                .as_deref()
                .unwrap_or("analog")
                .split(',')
                .map(|n| bank(n.trim()))
                .collect()
        };
        let start = Source {
            bank: 0,
            warp: Warp::Sync,
        };
        Self {
            banks,
            sr: c.sample_rate,
            p: 0.0,
            pm: 0.0,
            now: start,
            fold: 0.0,
            folded: None,
            from: start,
            fade: 0.0,
            blep: Blep::new(),
            dc: DcBlock::new(c.sample_rate),
            pos: 0.0,
            trig: super::util::Edge::default(),
        }
    }

    /// The warped wave at phase `p`, moving `inc` cycles per sample.
    #[inline(always)]
    fn value(&self, from: Source, p: f32, inc: f32, w: f32) -> f32 {
        let pos = self.pos;
        let bank = &self.banks[from.bank];
        if w <= 0.0 {
            return bank.at(p, pos, inc);
        }
        match from.warp {
            Warp::Sync => {
                let r = 1.0 + 7.0 * w;
                let q = p * r;
                bank.at(q - q.floor(), pos, inc * r)
            }
            Warp::Bend => {
                let k = crate::math::exp2(3.5 * w);
                let q = bend(p, k);
                // Local speed of the bent phase, by its derivative.
                let (s, c) = (sin2pi(0.5 * p), sin2pi(0.5 * p + 0.25));
                // …with room for the steepness changing within the kernel.
                bank.at(q, pos, 1.4 * inc * k / (s * s + k * k * c * c))
            }
            Warp::Mirror => {
                let q = (1.0 - (2.0 * p - 1.0).abs()).min(0.999_999);
                let a = bank.at(p, pos, inc);
                a + (bank.at(q, pos, 2.0 * inc) - a) * w
            }
            // Leaves headroom for the harmonics folding adds.
            Warp::Fold => bank.at(p, pos, inc * (1.0 + 2.0 * w)),
        }
    }

    /// Correct the corner at the end of the cycle. Only sync (a jump) and
    /// mirror (a bend) have one.
    fn corner(&mut self, i: usize, ago: f32, p0: f32, p1: f32, inc: f32, w: f32) {
        let e = 0.25 * inc.abs().min(0.1);
        let at = |s: &Self, p: f32| s.value(s.now, p.clamp(0.0, 0.999_999), inc, w);
        let before = at(self, p0);
        let after = at(self, p1);
        self.blep.step(i, ago, after - before);
        let slope0 = (before - at(self, p0 - e)) / e * inc.abs();
        let slope1 = (at(self, p1 + e) - after) / e * inc.abs();
        self.blep.kink(i, ago, slope1 - slope0);
    }
}

impl Kernel for Wavetable {
    fn process(&mut self, inp: &[&[f32]], out: &mut [&mut [f32]]) {
        let n = out[0].len();
        let mut folded = [0.0; BLOCK];
        for i in 0..n {
            let f = bi(inp[0][i] / self.sr, 0.45);
            let pm = bi(inp[4][i], 1000.0);
            let dpm = pm - self.pm;
            self.pm = pm;
            let inc = f + (dpm - dpm.round());
            let speed = if inc.abs() > 1e-7 { inc } else { 1e-7 };
            self.pos = fin(inp[1][i], 0.0, 1.0);
            let w = fin(inp[2][i], 0.0, 1.0);
            let mode = match fin(inp[3][i], 0.0, 3.0).round() as u32 {
                0 => Warp::Sync,
                1 => Warp::Bend,
                2 => Warp::Mirror,
                _ => Warp::Fold,
            };
            let last = (self.banks.len() - 1) as f32;
            let want = Source {
                bank: fin(inp[6][i], 0.0, last).round() as usize,
                warp: mode,
            };
            if want != self.now && self.fade <= 0.0 {
                self.from = self.now;
                self.now = want;
                self.fade = 1.0;
            }
            let goal = (self.now.warp == Warp::Fold) as u8 as f32;
            let (is, step) = (self.folded.unwrap_or(goal), 1.0 / (0.004 * self.sr));
            folded[i] = is + (goal - is).clamp(-step, step);
            self.folded = Some(folded[i]);
            let e = self.p + inc;
            if w > 0.0
                && matches!(self.now.warp, Warp::Sync | Warp::Mirror)
                && !(0.0..1.0).contains(&e)
            {
                let ago = if e >= 1.0 {
                    (e - 1.0) / speed
                } else {
                    e / speed
                };
                let (p0, p1) = if e >= 1.0 {
                    (0.999_999, 0.0)
                } else {
                    (0.0, 0.999_999)
                };
                self.corner(i, ago, p0, p1, speed, w);
            } else if self.now.warp == Warp::Mirror && w > 0.0 && (self.p < 0.5) != (e < 0.5) {
                let ago = (e - 0.5) / speed;
                self.corner(i, ago, 0.499_99, 0.500_01, speed, w);
            }
            self.p = e - e.floor();
            if self.p >= 1.0 {
                self.p = 0.0;
            }
            if self.trig.rise(inp[5][i]) {
                let to = pm - pm.floor();
                self.corner(i, 0.0, self.p, to.min(0.999_999), speed, w);
                self.p = to.min(0.999_999);
            }
            let mut y = self.value(self.now, self.p, inc, w);
            if self.fade > 0.0 {
                let old = self.value(self.from, self.p, inc, w);
                y += (old - y) * self.fade;
                self.fade -= 1.0 / (0.004 * self.sr);
            }
            self.blep.naive(i, y);
        }
        for i in 0..n {
            let x = self.blep.ready(i);
            let w = fin(inp[2][i], 0.0, 1.0);
            let x0 = self.fold;
            self.fold = x;
            let y = match folded[i] {
                much if much <= 0.0 || w <= 0.0 => x,
                much if much >= 1.0 => fold(x0, x, w),
                much => x + (fold(x0, x, w) - x) * much,
            };
            // Banks have no dc, warping them makes some.
            out[0][i] = self.dc.next(y);
        }
        self.blep.advance(n);
    }

    fn reset(&mut self) {
        self.p = 0.0;
        self.pm = 0.0;
        self.fold = 0.0;
        self.folded = None;
        self.fade = 0.0;
        self.blep.clear();
        self.dc.clear();
        self.trig = Default::default();
    }

    fn telemetry(&self, out: &mut [f32]) -> usize {
        let Some((first, wave)) = out.split_first_mut() else {
            return 0;
        };
        *first = self.pos;
        let k = 1.0 / wave.len().max(1) as f32;
        for (i, y) in wave.iter_mut().enumerate() {
            *y = self.banks[self.now.bank].at(i as f32 * k, self.pos, k * 0.5);
        }
        out.len()
    }
}

/// Sine wave folder averaged over the step from `a` to `b`.
#[inline(always)]
fn fold(a: f32, b: f32, w: f32) -> f32 {
    let mid = 0.5 * (a + b);
    // Cycles per unit: up to about 1.6 quarter turns at RMS level.
    let k = 0.25 * (0.35 + 1.3 * w) / LEVEL;
    let d = b - a;
    let s = if d.abs() < 4e-3 {
        sin2pi(k * mid)
    } else {
        (sin2pi(k * a + 0.25) - sin2pi(k * b + 0.25)) / (std::f32::consts::TAU * k * d)
    };
    let blend = (4.0 * w).min(1.0);
    mid + (s * LEVEL * 1.414_2 - mid) * blend
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::SamplePool;
    use crate::osc::measure::*;
    use crate::testkit::*;
    const SR: f32 = 48_000.0;

    fn wt(name: &str, inputs: &[(&str, &[f32])], n: usize) -> Vec<f32> {
        let cfg = Config {
            text: Some(name.into()),
            ..Default::default()
        };
        let mut k = make("wavetable", &cfg, SR, &SamplePool::default());
        run("wavetable", k.as_mut(), inputs, n).remove(0)
    }

    #[test]
    fn every_bank_is_clean_level_and_alive() {
        for name in bank_names() {
            let mut brightness = vec![];
            for pos in [0.0, 0.37, 0.72, 1.0] {
                let mut worst = -200.0f32;
                for hz in [55.0f32, 441.7, 1318.5, 3520.0] {
                    let x = wt(name, &[("hz", &[hz]), ("position", &[pos])], 40_000);
                    worst = worst.max(alias_db(&x[1000..], hz, SR));
                    if hz == 55.0 {
                        let l = db(rms(&x[1000..]));
                        assert!((-15.0..-11.0).contains(&l), "{name}@{pos}: {l} dB");
                        let (bin, a) = spectrum(&x[1000..], SR);
                        let (num, den) = a.iter().enumerate().fold((0.0, 0.0), |(n, d), (i, v)| {
                            (n + v * v * (i as f32 * bin), d + v * v)
                        });
                        brightness.push(num / den);
                        assert!(peak(&x) < 1.6, "{name}@{pos} peak {}", peak(&x));
                    }
                }
                assert!(worst < -65.0, "{name}@{pos}: alias {worst}");
            }
            println!("{name}: centroids {brightness:.0?}");
        }
        assert!(bank_names().count() >= 16);
    }

    #[test]
    fn warps_are_clean() {
        for (mode, name, limit) in [
            (0.0, "sync", -55.0),
            (1.0, "bend", -45.0),
            (2.0, "mirror", -45.0),
            (3.0, "fold", -45.0),
        ] {
            for hz in [110.0f32, 441.7, 1318.5] {
                let x = wt(
                    "analog",
                    &[
                        ("hz", &[hz]),
                        ("position", &[0.5]),
                        ("warp", &[0.63]),
                        ("warp mode", &[mode]),
                    ],
                    40_000,
                );
                let (a, l) = (alias_db(&x[1000..], hz, SR), db(rms(&x[1000..])));
                println!("{name} {hz}: alias {a:.0}, level {l:.1}");
                assert!(a < limit, "{name} {hz}: {a}");
                assert!((-16.0..-9.0).contains(&l));
            }
        }
    }

    #[test]
    fn in_tune_and_sweeps_smoothly() {
        for note in (24..=108).step_by(12) {
            let hz = crate::math::note_to_hz(note as f32);
            let c = cents_off(&wt("sweep", &[("hz", &[hz])], 48_000), hz, SR);
            assert!(c.abs() < 0.2, "{note}: {c}");
        }
        // A sine swept over every bandwidth level must stay a sine.
        let hz: Vec<f32> = (0..96_000)
            .map(|i| 30.0 * (i as f32 / 96_000.0 * 9.0).exp2())
            .collect();
        let x = wt("analog", &[("hz", &hz), ("position", &[0.0])], 96_000);
        for c in x[2000..].chunks(4000) {
            assert!((db(rms(c)) + 12.0).abs() < 0.4);
        }
        // Switching the warp mode doesn't click.
        let mode: Vec<f32> = (0..20_000).map(|i| (i / 5000) as f32).collect();
        let x = wt(
            "analog",
            &[
                ("position", &[0.0]),
                ("warp mode", &mode),
                ("warp", &[0.5]),
                ("hz", &[80.0]),
            ],
            20_000,
        );
        assert!(max_step(&x) < 0.25, "{}", max_step(&x));
        // Nor to the folder, which bends much of the wave at 0.9, and back.
        let mode: Vec<f32> = (0..20_000).map(|i| if (i / 4980) % 2 == 1 { 3.0 } else { 2.0 }).collect();
        let step = |mode: &[f32]| max_step(&wt("analog", &[("position", &[0.0]), ("warp mode", mode), ("warp", &[0.9]), ("hz", &[80.0])], 20_000)[1000..]);
        let (step, usual) = (step(&mode), step(&[2.0]).max(step(&[3.0])));
        println!("switching the folder: step {step:.3}, without switching {usual:.3}");
        assert!(step < 1.3 * usual, "{step} against {usual}");
    }

    #[test]
    fn banks_can_be_switched_while_playing() {
        let pick: Vec<f32> = (0..20_000).map(|i| (i / 5000) as f32).collect();
        let x = wt(
            "analog, organ, choir",
            &[("position", &[0.0]), ("bank", &pick), ("hz", &[80.0])],
            20_000,
        );
        // Each stretch is the bank of that name (from 3 on, the last one).
        let mut steepest = 0.0f32;
        for (k, name) in ["analog", "organ", "choir", "choir"].iter().enumerate() {
            let alone = wt(name, &[("position", &[0.0]), ("hz", &[80.0])], 20_000);
            let at = k * 5000 + 1200..(k + 1) * 5000;
            let off = x[at.clone()]
                .iter()
                .zip(&alone[at])
                .map(|(a, b)| (a - b).abs())
                .fold(0.0, f32::max);
            assert!(off < 0.02, "{name}: {off}");
            steepest = steepest.max(max_step(&alone));
        }
        // No jump at the switch that the waves don't have themselves.
        assert!(
            max_step(&x) < 1.05 * steepest,
            "{} against {steepest}",
            max_step(&x)
        );
    }

    #[test]
    fn draws_your_own_wave() {
        let cfg = Config {
            points: vec![[0.0, -1.0], [0.5, 1.0], [1.0, -1.0]],
            ..Default::default()
        };
        let mut k = make("wavetable", &cfg, SR, &SamplePool::default());
        let x = run("wavetable", k.as_mut(), &[("hz", &[200.0])], 20_000).remove(0);
        // A triangle: third harmonic 1/9 of the first.
        let r = tone(&x[2000..], 600.0, SR) / tone(&x[2000..], 200.0, SR);
        assert!((r - 1.0 / 9.0).abs() < 0.005, "{r}");
    }
}
