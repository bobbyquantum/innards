//! The offline workbench: buffers, ringing modes, shaped noise, filters, and
//! the studio's own kernels without a real-time limit.

use std::f64::consts::TAU;

use innards_dsp::fft::Fft;
use innards_dsp::{BLOCK, Config, KernelSpec, MakeCtx, Rng, Sample, SamplePool, math};

/// All factory samples are made at this rate.
pub const SR: f32 = 48_000.0;
/// Peak of a finished sample: −1 dBFS.
pub const PEAK: f32 = 0.891;

pub fn frames(seconds: f32) -> usize {
    (seconds * SR).round() as usize
}

/// Time of frame `i`.
pub fn at(i: usize) -> f32 {
    i as f32 / SR
}

/// Falls by 60 dB in `t60` seconds.
pub fn ring(t: f32, t60: f32) -> f32 {
    (-6.907_755 * t / t60.max(1e-4)).exp()
}

/// 0 → 1 with time constant `tau`.
pub fn rise(t: f32, tau: f32) -> f32 {
    1.0 - (-t / tau.max(1e-6)).exp()
}

pub fn semitones(s: f32) -> f32 {
    math::exp2(s / 12.0)
}

pub fn gain(db: f32) -> f32 {
    math::db_to_gain(db)
}

/// Piecewise linear over the logarithm of x, for spectra and sweeps.
pub fn curve(points: &[(f32, f32)], x: f32) -> f32 {
    let (Some(first), Some(last)) = (points.first(), points.last()) else { return 0.0 };
    if x <= first.0 {
        return first.1;
    }
    for w in points.windows(2) {
        if x <= w[1].0 {
            let t = (x / w[0].0).ln() / (w[1].0 / w[0].0).ln();
            return w[0].1 + (w[1].1 - w[0].1) * t;
        }
    }
    last.1
}

/// A buffer filled from a function of time in seconds.
pub fn fill(n: usize, mut f: impl FnMut(f32) -> f32) -> Vec<f32> {
    (0..n).map(|i| f(at(i))).collect()
}

pub fn white(n: usize, seed: u64) -> Vec<f32> {
    let mut r = Rng::new(seed);
    (0..n).map(|_| r.bipolar()).collect()
}

/// A sine whose frequency follows `hz(t)`, starting at a zero crossing.
pub fn sweep(n: usize, hz: impl Fn(f32) -> f32) -> Vec<f32> {
    let mut phase = 0.0f64;
    fill(n, |t| {
        let y = math::sin2pi(phase as f32);
        phase = (phase + hz(t) as f64 / SR as f64).fract();
        y
    })
}

/// Multiply by a function of time.
pub fn shape(x: &mut [f32], f: impl Fn(f32) -> f32) {
    for (i, v) in x.iter_mut().enumerate() {
        *v *= f(at(i));
    }
}

pub fn add(to: &mut [f32], from: &[f32], gain: f32) {
    for (a, b) in to.iter_mut().zip(from) {
        *a += b * gain;
    }
}

/// Soft saturation; `db` into the curve, small signals keep their level.
pub fn warm(x: &mut [f32], db: f32) {
    let g = gain(db);
    for v in x {
        *v = math::tanh(*v * g) / g;
    }
}

// ---- stereo buffers -------------------------------------------------------

#[derive(Clone, Default)]
pub struct Stereo {
    pub l: Vec<f32>,
    pub r: Vec<f32>,
}

impl Stereo {
    pub fn new(n: usize) -> Self {
        Self { l: vec![0.0; n], r: vec![0.0; n] }
    }
    pub fn mono(x: Vec<f32>) -> Self {
        Self { r: x.clone(), l: x }
    }
    pub fn len(&self) -> usize {
        self.l.len()
    }
    pub fn is_empty(&self) -> bool {
        self.l.is_empty()
    }
    pub fn resize(&mut self, n: usize) {
        self.each(|c| c.resize(n, 0.0));
    }
    pub fn each(&mut self, mut f: impl FnMut(&mut Vec<f32>)) {
        f(&mut self.l);
        f(&mut self.r);
    }
    pub fn peak(&self) -> f32 {
        self.l.iter().chain(&self.r).fold(0.0, |m, x| m.max(x.abs()))
    }
    pub fn scale(&mut self, g: f32) {
        self.each(|c| c.iter_mut().for_each(|x| *x *= g));
    }
    /// Bring the peak to 1.
    pub fn level(mut self) -> Self {
        let p = self.peak();
        self.scale(if p > 0.0 { 1.0 / p } else { 0.0 });
        self
    }
    /// Mix in `x` starting at frame `from`; what doesn't fit is dropped.
    pub fn add(&mut self, x: &Stereo, from: usize, g: f32) {
        if from < self.len() {
            add(&mut self.l[from..], &x.l, g);
            add(&mut self.r[from..], &x.r, g);
        }
    }
    /// Mix in a mono signal, `pan` −1..1.
    pub fn place(&mut self, x: &[f32], from: usize, g: f32, pan: f32) {
        if from < self.len() {
            add(&mut self.l[from..], x, g * (1.0 - pan.max(0.0)));
            add(&mut self.r[from..], x, g * (1.0 + pan.min(0.0)));
        }
    }
    pub fn filter(&mut self, kind: Filter, hz: f32, q: f32) {
        self.each(|c| filter(c, kind, hz, q));
    }
    pub fn shape(&mut self, f: impl Fn(f32) -> f32) {
        self.each(|c| shape(c, &f));
    }
    /// Pull the sides together: 0 mono, 1 as it is, more is wider.
    pub fn width(&mut self, w: f32) {
        for (l, r) in self.l.iter_mut().zip(&mut self.r) {
            let (m, s) = ((*l + *r) * 0.5, (*l - *r) * 0.5 * w);
            (*l, *r) = (m + s, m - s);
        }
    }
    pub fn reverse(&mut self) {
        self.each(|c| c.reverse());
    }

    /// Send it through one of the studio's effects, delay compensated.
    /// `text` is the kernel's config text.
    pub fn through(&mut self, kind: &str, text: Option<&str>, knobs: &[(&str, f32)]) {
        let config = Config { text: text.map(String::from), ..Default::default() };
        let n = self.len();
        let held: Vec<(&str, [f32; 1])> = knobs.iter().map(|(k, v)| (*k, [*v])).collect();
        let mut ports: Vec<(&str, &[f32])> = vec![("left", &self.l), ("right", &self.r)];
        ports.extend(held.iter().map(|(k, v)| (*k, &v[..])));
        let mut out = play(kind, &config, n, 1, &ports);
        self.r = out.swap_remove(1);
        self.l = out.swap_remove(0);
    }

    /// Turn a dry sound into itself plus `wet` of an effect that is all wet.
    pub fn room(&mut self, size: f32, decay: f32, distance: f32, mix: f32) {
        let mut wet = self.clone();
        wet.through(
            "room",
            None,
            &[("size", size), ("decay", decay), ("distance", distance), ("mix", 1.0), ("low cut", 90.0), ("motion", 0.0)],
        );
        self.add(&wet, 0, mix);
    }
}

/// Run a kernel over whole buffers. A port gets a signal, or a slice of one
/// value that is held. Its latency is taken out.
pub fn play(kind: &str, config: &Config, n: usize, seed: u64, ports: &[(&str, &[f32])]) -> Vec<Vec<f32>> {
    let def = KernelSpec::new(kind).def().unwrap_or_else(|| panic!("no kernel `{kind}`"));
    for (name, _) in ports {
        assert!(def.inputs.iter().any(|p| p.name == *name), "{kind} has no input `{name}`");
    }
    let samples = SamplePool::default();
    let mut k = (def.make)(&MakeCtx { sample_rate: SR, lane: 0, seed, samples: &samples }, config);
    let late = k.latency();
    let total = n + late;
    let held = |name: &str, default: f32| match ports.iter().find(|p| p.0 == name) {
        Some((_, s)) if s.len() == 1 => vec![s[0]; total],
        Some((_, s)) => {
            let mut v = s.to_vec();
            v.resize(total, 0.0);
            v
        }
        None => vec![default; total],
    };
    let ins: Vec<Vec<f32>> = def.inputs.iter().map(|p| held(p.name, p.default)).collect();
    let mut outs = vec![vec![0.0f32; total]; def.outputs.len()];
    let mut from = 0;
    while from < total {
        let to = (from + BLOCK).min(total);
        let i: Vec<&[f32]> = ins.iter().map(|v| &v[from..to]).collect();
        let mut o: Vec<&mut [f32]> = outs.iter_mut().map(|v| &mut v[from..to]).collect();
        k.process(&i, &mut o);
        from = to;
    }
    for o in &mut outs {
        o.drain(..late);
    }
    outs
}

/// One trigger on the first frame.
pub fn strike(n: usize) -> Vec<f32> {
    let mut t = vec![0.0; n];
    t[..48.min(n)].fill(1.0);
    t
}

// ---- filters --------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Filter {
    Low,
    High,
    Band,
    /// dB at the centre.
    Bell(f32),
    LowShelf(f32),
    HighShelf(f32),
}

pub struct Biquad {
    b: [f64; 3],
    a: [f64; 2],
    z: [f64; 2],
}

impl Biquad {
    /// The well-known audio EQ cookbook shapes.
    pub fn new(kind: Filter, hz: f32, q: f32) -> Self {
        let w = TAU * (hz as f64 / SR as f64).clamp(1e-5, 0.49);
        let (s, c) = w.sin_cos();
        let al = s / (2.0 * q.max(0.05) as f64);
        let amp = |db: f32| 10f64.powf(db as f64 / 40.0);
        let (b, a) = match kind {
            Filter::Low => ([(1.0 - c) / 2.0, 1.0 - c, (1.0 - c) / 2.0], [1.0 + al, -2.0 * c, 1.0 - al]),
            Filter::High => ([(1.0 + c) / 2.0, -1.0 - c, (1.0 + c) / 2.0], [1.0 + al, -2.0 * c, 1.0 - al]),
            Filter::Band => ([al, 0.0, -al], [1.0 + al, -2.0 * c, 1.0 - al]),
            Filter::Bell(db) => {
                let g = amp(db);
                ([1.0 + al * g, -2.0 * c, 1.0 - al * g], [1.0 + al / g, -2.0 * c, 1.0 - al / g])
            }
            Filter::LowShelf(db) | Filter::HighShelf(db) => {
                let g = amp(db);
                // A high shelf is a low shelf mirrored around the pivot.
                let c = if matches!(kind, Filter::LowShelf(_)) { c } else { -c };
                let k = 2.0 * g.sqrt() * al;
                let (p, m) = (g + 1.0, g - 1.0);
                let b = [g * (p - m * c + k), 2.0 * g * (m - p * c), g * (p - m * c - k)];
                let a = [p + m * c + k, -2.0 * (m + p * c), p + m * c - k];
                if matches!(kind, Filter::LowShelf(_)) {
                    (b, a)
                } else {
                    ([b[0], -b[1], b[2]], [a[0], -a[1], a[2]])
                }
            }
        };
        Self { b: b.map(|x| x / a[0]), a: [a[1] / a[0], a[2] / a[0]], z: [0.0; 2] }
    }
    #[inline]
    pub fn run(&mut self, x: f32) -> f32 {
        let x = x as f64;
        let y = self.b[0] * x + self.z[0];
        self.z[0] = self.b[1] * x - self.a[0] * y + self.z[1];
        self.z[1] = self.b[2] * x - self.a[1] * y;
        y as f32
    }
}

pub fn filter(x: &mut [f32], kind: Filter, hz: f32, q: f32) {
    let mut f = Biquad::new(kind, hz, q);
    x.iter_mut().for_each(|v| *v = f.run(*v));
}

/// Noise bent into a spectrum: (Hz, dB) points. Repeats seamlessly after
/// the power of two that holds `n`, which is also its length.
pub fn hiss(n: usize, spectrum: &[(f32, f32)], seed: u64) -> Vec<f32> {
    let size = n.next_power_of_two().max(2);
    let mut rng = Rng::new(seed);
    let (mut re, mut im) = (vec![0.0f32; size], vec![0.0f32; size]);
    let bin = SR / size as f32;
    for k in 1..size / 2 {
        let hz = k as f32 * bin;
        // Below the first point it falls by 18 dB per octave: no rumble.
        let under = (hz / spectrum[0].0).min(1.0).powi(3);
        let a = under * gain(curve(spectrum, hz));
        let p = rng.unit();
        // Uneven magnitudes are what separates noise from a chord.
        let a = a * (-rng.unit().max(1e-6).ln()).sqrt();
        (re[k], im[k]) = (a * math::sin2pi(p + 0.25), a * math::sin2pi(p));
        (re[size - k], im[size - k]) = (re[k], -im[k]);
    }
    Fft::new(size).inverse(&mut re, &mut im);
    let rms = (re.iter().map(|x| x * x).sum::<f32>() / size as f32).sqrt().max(1e-12);
    re.iter_mut().for_each(|x| *x *= 0.3 / rms);
    re
}

// ---- ringing modes ----------------------------------------------------------

/// One resonance of a struck body.
#[derive(Clone, Copy, Debug)]
pub struct Mode {
    pub hz: f32,
    pub amp: f32,
    pub t60: f32,
    /// Starting phase in cycles; 0 starts from silence.
    pub phase: f32,
    /// Phase difference between the sides, cycles.
    pub width: f32,
}

impl Mode {
    pub const fn new(hz: f32, amp: f32, t60: f32) -> Self {
        Self { hz, amp, t60, phase: 0.0, width: 0.0 }
    }
}

const LANES: usize = 8;

/// Add the sum of decaying sines to `out`. Thousands are fine.
pub fn modes(modes: &[Mode], out: &mut Stereo) {
    let n = out.len();
    let mut ms: Vec<Mode> =
        modes.iter().copied().filter(|m| m.hz > 0.0 && m.hz < 0.46 * SR && m.amp.abs() > 1e-7).collect();
    ms.sort_by(|a, b| b.t60.total_cmp(&a.t60));
    for g in ms.chunks(LANES) {
        // z rotates and shrinks; left hears its imaginary part, right the
        // same turned by the width.
        let mut s = [[0.0f32; LANES]; 6];
        for (k, m) in g.iter().enumerate() {
            let (ps, pc) = (TAU * m.phase as f64).sin_cos();
            let (ws, wc) = (TAU * m.width as f64).sin_cos();
            let (cs, cc) = (TAU * m.hz as f64 / SR as f64).sin_cos();
            let fall = (-6.907_755 / (m.t60.max(1e-4) as f64 * SR as f64)).exp();
            let vals = [m.amp as f64 * pc, m.amp as f64 * ps, fall * cc, fall * cs, wc, ws];
            for (row, v) in s.iter_mut().zip(vals) {
                row[k] = v as f32;
            }
        }
        let [mut re, mut im, cr, ci, wr, wi] = s;
        let life = g.iter().map(|m| m.t60 * (6.0 + m.amp.abs().log10()).max(0.0) / 3.0).fold(0.0, f32::max);
        for i in 0..n.min(frames(life) + 1) {
            let (mut l, mut r) = ([0.0f32; LANES], [0.0f32; LANES]);
            for k in 0..LANES {
                l[k] = im[k];
                r[k] = im[k] * wr[k] + re[k] * wi[k];
                let next = re[k] * cr[k] - im[k] * ci[k];
                im[k] = re[k] * ci[k] + im[k] * cr[k];
                re[k] = next;
            }
            out.l[i] += l.iter().sum::<f32>();
            out.r[i] += r.iter().sum::<f32>();
        }
    }
}

/// Modes whose pitch moves together: `bend(t)` multiplies every frequency.
pub fn bent(modes: &[Mode], n: usize, bend: impl Fn(f32) -> f32) -> Vec<f32> {
    // The common part of every phase, in seconds of unbent time.
    let mut time = 0.0f64;
    let warped: Vec<f64> = (0..n)
        .map(|i| {
            let now = time;
            time += bend(at(i)) as f64 / SR as f64;
            now
        })
        .collect();
    let mut out = vec![0.0f32; n];
    for m in modes {
        let fall = (-6.907_755 / (m.t60.max(1e-4) * SR)).exp();
        let mut a = m.amp;
        for (o, t) in out.iter_mut().zip(&warped) {
            let p = (t * m.hz as f64 + m.phase as f64).fract() as f32;
            *o += a * math::sin2pi(p);
            a *= fall;
        }
    }
    out
}

// ---- finishing ----------------------------------------------------------------

/// Turn a buffer into a one-shot: no offset, no lead-in, −1 dBFS, a tail that
/// ends in silence.
pub fn one_shot(name: &str, mut x: Stereo) -> Sample {
    x.filter(Filter::High, 18.0, 0.7);
    let peak = x.peak().max(1e-9);
    let loud = |i: usize, db: f32| x.l[i].abs().max(x.r[i].abs()) > peak * gain(db);
    let first = (0..x.len()).find(|&i| loud(i, -41.0)).unwrap_or(0).saturating_sub(4);
    let last = (0..x.len()).rev().find(|&i| loud(i, -66.0)).map_or(x.len(), |i| i + 1);
    let n = last - first;
    let out = frames(0.004).max(n / 8).min(n);
    x.each(|c| {
        c.truncate(last);
        c.drain(..first);
        for (i, v) in c.iter_mut().take(6).enumerate() {
            *v *= i as f32 / 6.0;
        }
        for (i, v) in c.iter_mut().rev().take(out).enumerate() {
            let t = i as f32 / out as f32;
            *v *= t * t * (3.0 - 2.0 * t);
        }
    });
    sample(name, x)
}

/// Like [`one_shot`], but turned down (by 6 dB at most) if it is denser than
/// `most`, measured as in [`super::measure::loudness`].
pub fn balanced(name: &str, x: Stereo, most: f32) -> Sample {
    let mut s = one_shot(name, x);
    let over = super::measure::loudness(&super::measure::mono(&s)) - most;
    let g = gain(-over.clamp(0.0, 6.0));
    s.channels.iter_mut().flatten().for_each(|v| *v *= g);
    s
}

/// Bring a pitched sample to `level` ([`super::measure::loudness`]), so that
/// the roots of an instrument match, without passing the usual peak.
pub fn matched(mut s: Sample, level: f32) -> Sample {
    let g = gain(level - super::measure::loudness(&super::measure::mono(&s))).min(PEAK / s.peak().max(1e-9));
    s.channels.iter_mut().flatten().for_each(|v| *v *= g);
    s
}

/// Level the peak and wrap up. Identical sides are stored once.
pub fn sample(name: &str, x: Stereo) -> Sample {
    let mut x = x.level();
    x.scale(PEAK);
    if x.l == x.r { Sample::mono(name, SR, x.l) } else { Sample::stereo(name, SR, x.l, x.r) }
}
