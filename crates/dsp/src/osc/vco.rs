//! The analog-style oscillator.

use super::LEVEL;
use super::blep::Blep;
use super::util::{bi, fin, hash, lane_seed, sine};
use crate::kernel::{BLOCK, Kernel, KernelDef, MakeCtx, port};

pub const DEF: KernelDef = KernelDef {
    kind: "osc",
    title: "Oscillator",
    group: "oscillator",
    doc: "Analog-style oscillator without audible aliasing. `out` morphs sine, triangle, saw, pulse at constant loudness; the separate waves are full scale (±1) for modulation and sync. Rising zero crossings on `sync` restart the cycle.",
    inputs: &[
        port("hz", 220.0, 20.0, 8000.0, "frequency"),
        port(
            "shape",
            2.0,
            0.0,
            3.0,
            "0 sine, 1 triangle, 2 saw, 3 pulse, and everything between",
        ),
        port("width", 0.5, 0.02, 0.98, "pulse width"),
        port(
            "fm",
            0.0,
            -4.0,
            4.0,
            "linear FM: frequency × (1 + fm), through zero",
        ),
        port("pm", 0.0, -2.0, 2.0, "phase modulation in cycles"),
        port(
            "sync",
            0.0,
            -1.0,
            1.0,
            "hard sync: restarts when this rises through zero",
        ),
        port(
            "drift",
            0.1,
            0.0,
            1.0,
            "slow random detuning, up to ±12 cents",
        ),
    ],
    outputs: &["out", "sine", "triangle", "saw", "pulse", "phase"],
    telemetry: "phase (0..1), frequency in Hz",
    make: |c, _| Box::new(Vco::new(c)),
};

/// Slow wandering detune, one new target every ~0.4 s, smoothly joined.
#[derive(Clone)]
pub(crate) struct Drift {
    seed: u64,
    n: i64,
    t: f32,
    step: f32,
    ratio: f32,
    count: u32,
}

impl Drift {
    pub fn new(seed: u64, sr: f32) -> Self {
        Self {
            seed,
            n: 0,
            t: 0.0,
            step: 32.0 * 2.7 / sr,
            ratio: 1.0,
            count: 0,
        }
    }
    /// Frequency factor; `amount` 1 wanders within ±12 cents.
    #[inline(always)]
    pub fn next(&mut self, amount: f32) -> f32 {
        if self.count == 0 {
            self.count = 32;
            self.t += self.step;
            if self.t >= 1.0 {
                self.t -= 1.0;
                self.n += 1;
            }
            let (a, b) = (hash(self.seed, self.n), hash(self.seed, self.n + 1));
            let s = self.t * self.t * (3.0 - 2.0 * self.t);
            self.ratio = 1.0 + (a + (b - a) * s) * fin(amount, 0.0, 1.0) * 0.007;
        }
        self.count -= 1;
        self.ratio
    }
}

struct Vco {
    sr: f32,
    seed: u64,
    p: f32,
    p0: f32,
    pm: f32,
    pw: f32,
    sync: f32,
    hz: f32,
    drift: Drift,
    /// sine, triangle, saw, pulse
    b: [Blep; 4],
}

#[inline(always)]
fn tri(p: f32) -> f32 {
    let t = p + 0.25;
    let t = t - (t >= 1.0) as u8 as f32;
    1.0 - 4.0 * (t - 0.5).abs()
}
#[inline(always)]
fn saw(p: f32) -> f32 {
    2.0 * p - 2.0 * (p >= 0.5) as u8 as f32
}
#[inline(always)]
fn pulse(p: f32, w: f32) -> f32 {
    if p < w { 1.0 } else { -1.0 }
}
/// Triangle slope per cycle.
#[inline(always)]
fn tri_slope(p: f32) -> f32 {
    if (0.25..0.75).contains(&p) { -4.0 } else { 4.0 }
}
#[inline(always)]
fn wrap(p: f32) -> f32 {
    let p = p - p.floor();
    if p >= 1.0 { 0.0 } else { p }
}

/// Gains of sine, triangle, saw, pulse for a morph position, such that every
/// pure shape has the same RMS.
#[inline(always)]
fn morph(shape: f32) -> [f32; 4] {
    const G: [f32; 4] = [LEVEL * 1.414_2, LEVEL * 1.732, LEVEL * 1.732, LEVEL];
    let s = fin(shape, 0.0, 3.0);
    let mut w = [0.0; 4];
    for (k, w) in w.iter_mut().enumerate() {
        *w = (1.0 - (s - k as f32).abs()).max(0.0) * G[k];
    }
    w
}

impl Vco {
    fn new(c: &MakeCtx) -> Self {
        let seed = lane_seed(c);
        let p0 = if c.lane == 0 {
            0.0
        } else {
            hash(seed, -1) * 0.5 + 0.5
        };
        Self {
            sr: c.sample_rate,
            seed,
            p: wrap(p0),
            p0: wrap(p0),
            pm: 0.0,
            pw: 0.5,
            sync: 0.0,
            hz: 0.0,
            drift: Drift::new(seed, c.sample_rate),
            b: std::array::from_fn(|_| Blep::new()),
        }
    }

    /// Move the phase by `delta` during the part `t0..t1` of the sample that
    /// ends at frame `i`, correcting every corner passed on the way.
    #[inline(always)]
    fn advance(&mut self, i: usize, delta: f32, t0: f32, t1: f32, pw: f32) {
        let (p, e) = (self.p, self.p + delta);
        let span = t1 - t0;
        let rate = if span > 1e-6 { delta / span } else { 0.0 };
        let ago = |level: f32| 1.0 - (t0 + (level - p) / delta * span);
        let bend = 8.0 * rate.abs();
        // Corners sit at quarters; only look closer when one was passed.
        if (p * 4.0).floor() != (e * 4.0).floor() {
            let back = delta < 0.0;
            let passed = |l: f32| {
                if back {
                    p >= l && e < l
                } else {
                    p < l && e >= l
                }
            };
            for l in [-0.75, 0.25, 1.25] {
                if passed(l) {
                    self.b[1].kink(i, ago(l), -bend);
                }
            }
            for l in [-0.25, 0.75, 1.75] {
                if passed(l) {
                    self.b[1].kink(i, ago(l), bend);
                }
            }
            for l in [-0.5, 0.5, 1.5] {
                if passed(l) {
                    self.b[2].step(i, ago(l), if back { 2.0 } else { -2.0 });
                }
            }
        }
        let next = wrap(e);
        // The pulse's falling edge also moves when the width is modulated.
        let (was, is) = (pulse(p, self.pw), pulse(next, pw));
        if was != is {
            let wrapped = !(0.0..1.0).contains(&e);
            let at = if wrapped {
                let l = if e < 0.0 { 0.0 } else { 1.0 };
                (l - p) / delta
            } else {
                let rel = delta - (pw - self.pw);
                if rel.abs() > 1e-9 {
                    (self.pw - p) / rel
                } else {
                    1.0
                }
            };
            self.b[3].step(i, 1.0 - (t0 + fin(at, 0.0, 1.0) * span), is - was);
        }
        self.pw = pw;
        self.p = next;
    }

    /// Jump to phase `to`, `ago` samples before frame `i`.
    fn restart(&mut self, i: usize, ago: f32, to: f32, rate: f32) {
        let p = self.p;
        let (s0, s1) = (sine(p), sine(to));
        let (c0, c1) = (sine(p + 0.25), sine(to + 0.25));
        self.b[0].step(i, ago, s1 - s0);
        self.b[0].kink(i, ago, std::f32::consts::TAU * rate * (c1 - c0));
        self.b[1].step(i, ago, tri(to) - tri(p));
        self.b[1].kink(i, ago, rate * (tri_slope(to) - tri_slope(p)));
        self.b[2].step(i, ago, saw(to) - saw(p));
        self.b[3].step(i, ago, pulse(to, self.pw) - pulse(p, self.pw));
        self.p = to;
    }
}

/// Pulse width that leaves the edges room to be drawn, for a phase that
/// moves by `delta` a sample.
#[inline(always)]
fn width(w: f32, delta: f32) -> f32 {
    let room = (1.2 * delta.abs()).clamp(0.02, 0.45);
    fin(w, room, 1.0 - room)
}

impl Vco {
    /// Without sync and phase modulation: first the phase, looking closer
    /// only when it passes a corner, then all waves from it.
    fn run_free(&mut self, inp: &[&[f32]], out: &mut [&mut [f32]], n: usize) {
        let mut delta = [0.0; BLOCK];
        for (d, amount) in delta[..n].iter_mut().zip(inp[6]) {
            *d = self.drift.next(*amount);
        }
        let mut pw = [0.0; BLOCK];
        for i in 0..n {
            let hz = fin(inp[0][i], 0.0, 0.45 * self.sr) * delta[i];
            delta[i] = bi(hz * (1.0 + bi(inp[3][i], 64.0)) / self.sr, 0.45);
            pw[i] = width(inp[2][i], delta[i]);
        }
        self.hz = delta[n - 1] * self.sr;
        let phase = &mut *out[5];
        for i in 0..n {
            let e = self.p + delta[i];
            // Within a quarter nothing bends or jumps but the pulse.
            if (self.p * 4.0).floor() == (e * 4.0).floor() && pulse(self.p, self.pw) == pulse(e, pw[i]) {
                (self.p, self.pw) = (e, pw[i]);
            } else {
                self.advance(i, delta[i], 0.0, 1.0, pw[i]);
            }
            phase[i] = self.p;
        }
        let [b_sine, b_tri, b_saw, b_pulse] = &mut self.b;
        for (y, p) in b_sine.naive_block(n).iter_mut().zip(&*phase) {
            *y += sine(*p);
        }
        for (y, p) in b_tri.naive_block(n).iter_mut().zip(&*phase) {
            *y += tri(*p);
        }
        for (y, p) in b_saw.naive_block(n).iter_mut().zip(&*phase) {
            *y += saw(*p);
        }
        for ((y, p), w) in b_pulse.naive_block(n).iter_mut().zip(&*phase).zip(&pw) {
            *y += pulse(*p, *w) - (2.0 * w - 1.0);
        }
    }

    /// Emit the mix and the single waves.
    fn finish(&mut self, shape: &[f32], steady: bool, out: &mut [&mut [f32]]) {
        let n = out[0].len();
        for k in 0..4 {
            self.b[k].finish(out[k + 1]);
        }
        let [mix, a, b, c, d, ..] = out else { return };
        if steady {
            let w = morph(shape[0]);
            for i in 0..n {
                mix[i] = w[0] * a[i] + w[1] * b[i] + w[2] * c[i] + w[3] * d[i];
            }
        } else {
            for i in 0..n {
                let w = morph(shape[i]);
                mix[i] = w[0] * a[i] + w[1] * b[i] + w[2] * c[i] + w[3] * d[i];
            }
        }
    }
}

impl Kernel for Vco {
    fn process_steady(&mut self, steady: u32, inp: &[&[f32]], out: &mut [&mut [f32]]) {
        let n = out[0].len();
        let (pm, sync) = (bi(inp[4][0], 1000.0), bi(inp[5][0], 1e6));
        if steady & 0b11_0000 != 0b11_0000 || pm != self.pm || self.sync <= 0.0 && sync > 0.0 || n > BLOCK {
            return self.process(inp, out);
        }
        self.sync = sync;
        self.run_free(inp, out, n);
        self.finish(inp[1], steady >> 1 & 1 == 1, out);
    }
    fn process(&mut self, inp: &[&[f32]], out: &mut [&mut [f32]]) {
        let n = out[0].len();
        for i in 0..n {
            let hz = fin(inp[0][i], 0.0, 0.45 * self.sr) * self.drift.next(inp[6][i]);
            let f = bi(hz * (1.0 + bi(inp[3][i], 64.0)) / self.sr, 0.45);
            self.hz = f * self.sr;
            let pm = bi(inp[4][i], 1000.0);
            let dpm = pm - self.pm;
            self.pm = pm;
            let delta = f + (dpm - dpm.round());
            let pw = width(inp[2][i], delta);
            let sync = bi(inp[5][i], 1e6);
            if self.sync <= 0.0 && sync > 0.0 {
                let t = fin(self.sync / (self.sync - sync), 0.0, 0.999);
                self.advance(i, delta * t, 0.0, t, self.pw + (pw - self.pw) * t);
                self.restart(i, 1.0 - t, wrap(pm), delta);
                self.advance(i, delta * (1.0 - t), t, 1.0, pw);
            } else {
                self.advance(i, delta, 0.0, 1.0, pw);
            }
            self.sync = sync;
            let p = self.p;
            self.b[0].naive(i, sine(p));
            self.b[1].naive(i, tri(p));
            self.b[2].naive(i, saw(p));
            // Minus its own mean, so width modulation doesn't pump dc.
            self.b[3].naive(i, pulse(p, pw) - (2.0 * pw - 1.0));
            out[5][i] = p;
        }
        self.finish(inp[1], false, out);
    }

    fn reset(&mut self) {
        self.p = self.p0;
        self.pm = 0.0;
        self.pw = 0.5;
        self.sync = 0.0;
        self.drift = Drift::new(self.seed, self.sr);
        self.b.iter_mut().for_each(Blep::clear);
    }

    fn telemetry(&self, out: &mut [f32]) -> usize {
        let v = [self.p, self.hz];
        let n = out.len().min(v.len());
        out[..n].copy_from_slice(&v[..n]);
        n
    }
}

#[cfg(test)]
mod tests {
    use crate::osc::measure::*;
    use crate::testkit::*;
    use crate::{Config, SamplePool};

    const SR: f32 = 48_000.0;

    fn osc(inputs: &[(&str, &[f32])], n: usize) -> Vec<Vec<f32>> {
        let mut k = make("osc", &Config::default(), SR, &SamplePool::default());
        run("osc", k.as_mut(), inputs, n)
    }

    #[test]
    fn aliases_stay_inaudible() {
        for hz in [110.3f32, 441.7, 1318.5, 2637.1, 4978.0] {
            let o = osc(
                &[("hz", &[hz]), ("drift", &[0.0]), ("width", &[0.31])],
                70_000,
            );
            for (k, name) in [(1, "sine"), (2, "tri"), (3, "saw"), (4, "pulse")] {
                let a = alias_db(&o[k][4000..], hz, SR);
                println!("{hz} {name}: {a:.1} dB");
                assert!(a < -75.0, "{name} at {hz}: {a}");
            }
        }
    }

    #[test]
    fn sync_is_band_limited() {
        for (master, slave) in [(220.0f32, 517.3f32), (880.0, 1930.0), (1760.0, 4100.0)] {
            let m = osc(&[("hz", &[master]), ("drift", &[0.0])], 70_000);
            let o = osc(
                &[("hz", &[slave]), ("drift", &[0.0]), ("sync", &m[3])],
                70_000,
            );
            for k in 1..5 {
                let a = alias_db(&o[k][4000..], master, SR);
                println!("sync {master}/{slave} out {k}: {a:.1} dB");
                assert!(a < -58.0, "sync {master}/{slave} out {k}: {a}");
            }
        }
    }

    #[test]
    fn width_and_through_zero_modulation_stay_clean() {
        let n = 70_000;
        let lfo = sine(100.0, 1.0, SR, n);
        let w: Vec<f32> = lfo.iter().map(|x| 0.5 + 0.35 * x).collect();
        let o = osc(&[("hz", &[700.0]), ("drift", &[0.0]), ("width", &w)], n);
        let a = alias_db(&o[4][4000..], 100.0, SR);
        println!("pwm: {a:.1}");
        assert!(a < -60.0, "{a}");
        let fm = sine(300.0, 2.5, SR, n);
        let o = osc(&[("hz", &[600.0]), ("drift", &[0.0]), ("fm", &fm)], n);
        for k in 1..5 {
            let a = alias_db(&o[k][4000..], 300.0, SR);
            println!("through-zero fm {k}: {a:.1}");
            assert!(a < -58.0, "{k}: {a}");
        }
    }

    #[test]
    fn in_tune_and_level() {
        for note in (24..=108).step_by(12) {
            let hz = crate::math::note_to_hz(note as f32);
            let o = osc(&[("hz", &[hz])], 96_000);
            let c = cents_off(&o[0], hz, SR);
            assert!(c.abs() < 1.5, "{note}: {c}");
        }
        for s in [0.0, 1.0, 2.0, 3.0] {
            let o = osc(&[("shape", &[s])], 48_000);
            assert!((db(rms(&o[0][100..])) + 12.0).abs() < 0.3);
        }
        // Half-way morphs reinforce instead of cancelling.
        for s in [0.5, 1.5, 2.5] {
            let o = osc(&[("shape", &[s])], 48_000);
            assert!(db(rms(&o[0][100..])) > -13.5, "{s}");
        }
    }
}
