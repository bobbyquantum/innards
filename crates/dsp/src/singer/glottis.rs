//! The voice source: one cycle of the Liljencrants–Fant glottal flow
//! derivative, stored band-limited for every shape and pitch range so that it
//! never aliases, plus the glottal opening that gates breath noise.

use std::sync::OnceLock;

use crate::fft::Fft;

/// Voice quality axis (Fant's Rd): 0.3 pressed … 1 modal … 2.7 breathy.
pub const RD_MIN: f32 = 0.3;
pub const RD_MAX: f32 = 2.7;
const SHAPES: usize = 17;
/// Half-octave band limits: 1024, 724, 512 … 4 harmonics.
const BANDS: usize = 17;
const TOP: f32 = 1024.0;
const FLOW: usize = 256;
/// Harmonics whose level is kept for loudness estimates.
pub const LEVELS: usize = 64;
/// Phase of the glottal closure, the same for all shapes so that they
/// crossfade coherently.
const CLOSURE: f64 = 0.7;

struct Wave {
    mask: usize,
    /// One cycle plus three guard samples for interpolation.
    data: Vec<f32>,
}

struct Shape {
    bands: Vec<Wave>,
    flow: Vec<f32>,
    levels: [f32; LEVELS],
}

pub struct Glottis {
    shapes: Vec<Shape>,
}

/// Analytic LF pulse for one Rd, period 1, main excitation −1.
struct Lf {
    te: f64,
    ta: f64,
    wg: f64,
    alpha: f64,
    e0: f64,
    eps: f64,
}

impl Lf {
    fn new(rd: f64) -> Self {
        // Fant 1995: the timing parameters predicted from Rd.
        let ta = (-1.0 + 4.8 * rd) / 100.0;
        let rk = (22.4 + 11.8 * rd) / 100.0;
        let rg = rk / (4.0 * (0.11 * rd / (0.5 + 1.2 * rk) - ta));
        let tp = 0.5 / rg;
        let te = (tp * (1.0 + rk)).min(0.97);
        let ta = ta.clamp(0.003, 0.8 * (1.0 - te));
        let tb = 1.0 - te;
        // ε from ε·ta = 1 − e^(−ε·tb), by fixed-point iteration.
        let mut eps = 1.0 / ta;
        for _ in 0..60 {
            eps = (1.0 - (-eps * tb).exp()) / ta;
        }
        let ret = -((1.0 - (-eps * tb).exp()) / eps - tb * (-eps * tb).exp()) / (eps * ta);
        let wg = std::f64::consts::PI / tp;
        let open = |a: f64| {
            let e0 = -1.0 / ((a * te).exp() * (wg * te).sin());
            e0 * ((a * te).exp() * (a * (wg * te).sin() - wg * (wg * te).cos()) + wg) / (a * a + wg * wg)
        };
        // Net flow over a cycle is zero: solve for the growth rate α.
        let (mut lo, mut hi) = (-20.0, 80.0);
        for _ in 0..80 {
            let mid = 0.5 * (lo + hi);
            if open(mid) + ret > 0.0 { lo = mid } else { hi = mid }
        }
        let alpha = 0.5 * (lo + hi);
        Self {
            te,
            ta,
            wg,
            alpha,
            e0: -1.0 / ((alpha * te).exp() * (wg * te).sin()),
            eps,
        }
    }
    fn at(&self, t: f64) -> f64 {
        if t < self.te {
            self.e0 * (self.alpha * t).exp() * (self.wg * t).sin()
        } else {
            let end = (-self.eps * (1.0 - self.te)).exp();
            -((-self.eps * (t - self.te)).exp() - end) / (self.eps * self.ta)
        }
    }
}

impl Shape {
    fn new(rd: f64) -> Self {
        const N: usize = 8192;
        let lf = Lf::new(rd);
        let wave = |i: usize| lf.at((i as f64 / N as f64 - CLOSURE + lf.te).rem_euclid(1.0)) as f32;
        let mut re: Vec<f32> = (0..N).map(wave).collect();
        let mut im = vec![0.0; N];
        // Glottal opening: the integral, scaled to 0..1.
        let mut sum = 0.0f32;
        let area: Vec<f32> = re
            .iter()
            .map(|x| {
                sum += x;
                sum
            })
            .collect();
        let (lo, hi) = area.iter().fold((f32::MAX, f32::MIN), |(l, h), x| (l.min(*x), h.max(*x)));
        let flow = (0..=FLOW).map(|i| (area[(i * N / FLOW) % N] - lo) / (hi - lo)).collect();

        Fft::new(N).forward(&mut re, &mut im);
        let levels = std::array::from_fn(|h| re[h + 1].hypot(im[h + 1]) * 2.0 / N as f32);
        let bands = (0..BANDS)
            .map(|b| {
                let top = (TOP * 0.5f32.powf(b as f32 / 2.0)).round() as usize;
                // High notes read these fast: finer steps for clean interpolation.
                let n = (if top < 200 { 8 } else { 4 } * top).next_power_of_two();
                let (mut r, mut m) = (vec![0.0; n], vec![0.0; n]);
                let k = n as f32 / N as f32;
                for h in 1..=top.min(n / 2 - 1) {
                    (r[h], m[h]) = (re[h] * k, im[h] * k);
                    (r[n - h], m[n - h]) = (re[h] * k, -im[h] * k);
                }
                Fft::new(n).inverse(&mut r, &mut m);
                let first = [r[0], r[1], r[2]];
                r.extend(first);
                Wave { mask: n - 1, data: r }
            })
            .collect();
        Self { bands, flow, levels }
    }
}

/// Which stored wave to read; changes at control rate.
#[derive(Clone, Copy, Default)]
pub struct Tone {
    shape: usize,
    mix: f32,
    band: usize,
}

impl Glottis {
    /// The shared tables, built the first time a singer is made.
    pub fn shared() -> &'static Glottis {
        static G: OnceLock<Glottis> = OnceLock::new();
        G.get_or_init(|| Glottis {
            shapes: (0..SHAPES)
                .map(|i| Shape::new((RD_MIN + (RD_MAX - RD_MIN) * i as f32 / (SHAPES - 1) as f32) as f64))
                .collect(),
        })
    }

    pub fn tone(rd: f32, hz: f32, sr: f32) -> Tone {
        let x = (rd.clamp(RD_MIN, RD_MAX) - RD_MIN) / (RD_MAX - RD_MIN) * (SHAPES - 1) as f32;
        let shape = (x as usize).min(SHAPES - 2);
        // Harmonics that fit below Nyquist (or 22 kHz, nobody hears more).
        let fit = (0.5 * sr).min(22_000.0) / hz.max(1.0);
        let band = (2.0 * crate::math::log2(TOP / fit)).ceil().clamp(0.0, (BANDS - 1) as f32) as usize;
        Tone {
            shape,
            mix: x - shape as f32,
            band,
        }
    }

    /// Flow derivative and glottal opening at `phase` (0..1).
    #[inline]
    pub fn read(&self, t: Tone, phase: f32) -> (f32, f32) {
        let (a, b) = (&self.shapes[t.shape], &self.shapes[t.shape + 1]);
        let (wa, wb) = (&a.bands[t.band], &b.bands[t.band]);
        let n = wa.mask + 1;
        let p = phase * n as f32;
        let i = (p as usize) & wa.mask;
        let f = p - i as f32;
        // Interpolate the two shapes sample by sample, then in time.
        let g = |k: usize| wa.data[i + k] + (wb.data[i + k] - wa.data[i + k]) * t.mix;
        let before = (i + wa.mask) & wa.mask;
        let y0 = wa.data[before] + (wb.data[before] - wa.data[before]) * t.mix;
        let e = crate::math::hermite(y0, g(0), g(1), g(2), f);
        let q = phase * FLOW as f32;
        let j = (q as usize).min(FLOW - 1);
        let o = a.flow[j] + (a.flow[j + 1] - a.flow[j]) * (q - j as f32);
        (e, o)
    }

    /// Amplitudes of the first harmonics for this shape.
    pub fn levels(&self, t: Tone) -> &[f32; LEVELS] {
        &self.shapes[t.shape + (t.mix > 0.5) as usize].levels
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pulses_are_shaped_like_lf() {
        let g = Glottis::shared();
        let mut last = f32::MAX;
        for rd in [0.4, 1.0, 1.7, 2.6] {
            let t = Glottis::tone(rd, 100.0, 48_000.0);
            let n = 4800;
            let w: Vec<(f32, f32)> = (0..n).map(|i| g.read(t, i as f32 / n as f32)).collect();
            // Deepest point at the closure, no DC, opening within 0..1.
            let at = (0..n).min_by(|a, b| w[*a].0.total_cmp(&w[*b].0)).unwrap();
            assert!((at as f32 / n as f32 - 0.7).abs() < 0.02, "rd {rd}: closure at {at}");
            assert!((w.iter().map(|x| x.0).sum::<f32>() / n as f32).abs() < 1e-3);
            assert!(w.iter().all(|x| (-1e-3..=1.001).contains(&x.1)));
            // Breathier shapes have weaker overtones.
            let l = g.levels(t);
            let tilt = l[15] / l[0];
            assert!(tilt < last, "rd {rd}: tilt {tilt}");
            last = tilt;
        }
    }
}
