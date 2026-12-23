//! Freeze, blur, denoise, partial shifter, morph, robot.

use super::fast::Fast;
use super::shifter::Shifter;
use super::stft::{Shape, Spectrum, Stft, size_for};
use super::tools::{Envelope, Onsets, Peaks, box_blur, log_bins, log2_rough, sample_at};
use crate::kernel::{Kernel, MakeCtx, Rng};
use crate::math::{db_to_gain, exp2, note_to_hz, sin2pi, smooth_coef};
use crate::pitch::util::{audio, ctl};

fn seed(c: &MakeCtx) -> u64 {
    c.seed ^ (c.lane as u64 + 1).wrapping_mul(0x9e37_79b9_7f4a_7c15)
}

/// (cos, sin) of an angle in cycles.
#[inline(always)]
fn turn(cycles: f32) -> (f32, f32) {
    (sin2pi(cycles + 0.25), sin2pi(cycles))
}

/// Holds the last moment for as long as you like.
pub(super) struct Freeze {
    stft: Stft<1>,
    peaks: Peaks,
    power: Vec<f32>,
    prev: Spectrum,
    held: Spectrum,
    /// Phase advance per hop of the region each bin belongs to, cycles.
    advance: Vec<f32>,
    /// Accumulated drift per bin, cycles.
    drift: Vec<f32>,
    frozen: bool,
    seed: u64,
    rng: Rng,
}

impl Freeze {
    pub fn new(c: &MakeCtx) -> Self {
        let stft = Stft::new(Shape::even(size_for(c.sample_rate, 4096), 4));
        let bins = stft.bins();
        let seed = seed(c);
        Self {
            stft,
            peaks: Peaks::new(bins),
            power: vec![0.0; bins],
            prev: Spectrum::new(bins),
            held: Spectrum::new(bins),
            advance: vec![0.0; bins],
            drift: vec![0.0; bins],
            frozen: false,
            seed,
            rng: Rng::new(seed),
        }
    }
}

/// Remember this spectrum and how fast its partials turn.
fn capture(
    held: &mut Spectrum,
    prev: &Spectrum,
    now: &Spectrum,
    peaks: &mut Peaks,
    power: &mut [f32],
    advance: &mut [f32],
) {
    held.copy_from(now);
    now.power(power);
    peaks.find(power);
    for i in 0..peaks.len() {
        let r = peaks.region(i);
        let p = r.peak;
        let (mut re, mut im) = (0.0, 0.0);
        for c in 0..2 {
            re += now.re[c][p] * prev.re[c][p] + now.im[c][p] * prev.im[c][p];
            im += now.im[c][p] * prev.re[c][p] - now.re[c][p] * prev.im[c][p];
        }
        let cycles = if re == 0.0 && im == 0.0 {
            0.0
        } else {
            im.atan2(re) / std::f32::consts::TAU
        };
        advance[r.from..r.to].fill(cycles);
    }
}

impl Kernel for Freeze {
    fn process(&mut self, i: &[&[f32]], o: &mut [&mut [f32]]) {
        for s in 0..o[0].len() {
            let x = [audio(i[0][s]), audio(i[1][s])];
            let want = i[2][s] > 0.5;
            let amount = ctl(i[3][s], 0.0, 1.0, 0.0);
            let Self {
                stft,
                peaks,
                power,
                prev,
                held,
                advance,
                drift,
                frozen,
                rng,
                ..
            } = self;
            let y = stft.run([x], |spec| {
                let now = &mut spec[0];
                if !want {
                    *frozen = false;
                    prev.copy_from(now);
                    now.clear();
                    return;
                }
                if !*frozen {
                    *frozen = true;
                    capture(held, prev, now, peaks, power, advance);
                    drift.fill(0.0);
                }
                for r in (0..peaks.len()).map(|i| peaks.region(i)) {
                    let wander = 0.35 * amount * rng.bipolar();
                    let t = drift[r.from] + advance[r.from] + wander;
                    drift[r.from..r.to].fill(t - t.round());
                }
                for c in 0..2 {
                    for k in 0..drift.len() {
                        let (a, b) = turn(drift[k]);
                        now.re[c][k] = held.re[c][k] * a - held.im[c][k] * b;
                        now.im[c][k] = held.re[c][k] * b + held.im[c][k] * a;
                    }
                }
            });
            let (level, dry) = (ctl(i[4][s], 0.0, 2.0, 1.0), ctl(i[5][s], 0.0, 2.0, 1.0));
            for c in 0..2 {
                o[c][s] = x[c] * dry + y[c] * level;
            }
        }
    }

    fn reset(&mut self) {
        self.stft.reset();
        self.prev.clear();
        self.frozen = false;
        self.rng = Rng::new(self.seed);
    }
}

/// Smears sound in time and frequency.
pub(super) struct Blur {
    stft: Stft<1>,
    smear: Smear,
}

struct Smear {
    prev: Spectrum,
    /// Unit phasors being played, and their last rotation per hop.
    phase: Spectrum,
    spin: Spectrum,
    mag: [Vec<f32>; 2],
    soft: Vec<f32>,
    work: Vec<f32>,
    seconds_per_hop: f32,
    bin_hz: f32,
    seed: u64,
    rng: Rng,
}

impl Blur {
    pub fn new(c: &MakeCtx) -> Self {
        let shape = Shape::even(size_for(c.sample_rate, 2048), 4);
        let bins = shape.n / 2 + 1;
        let seed = seed(c);
        let smear = Smear {
            prev: Spectrum::new(bins),
            phase: Spectrum::new(bins),
            spin: Spectrum::new(bins),
            mag: [vec![0.0; bins], vec![0.0; bins]],
            soft: vec![0.0; bins],
            work: vec![0.0; bins],
            seconds_per_hop: shape.hop as f32 / c.sample_rate,
            bin_hz: c.sample_rate / shape.n as f32,
            seed,
            rng: Rng::new(seed),
        };
        Self {
            stft: Stft::new(shape),
            smear,
        }
    }
}

impl Smear {
    /// `keep`: how much of the past survives a hop; `spread` in bins.
    fn run(&mut self, x: &mut Spectrum, keep: f32, spread: usize) {
        let jitter_seed = self.rng;
        for c in 0..2 {
            // The same wander on both sides keeps the image.
            let mut rng = jitter_seed;
            let (xr, xi) = (&mut x.re[c], &mut x.im[c]);
            let (qr, qi) = (&mut self.prev.re[c], &mut self.prev.im[c]);
            let (pr, pi) = (&mut self.phase.re[c], &mut self.phase.im[c]);
            let (sr, si) = (&mut self.spin.re[c], &mut self.spin.im[c]);
            let mag = &mut self.mag[c];
            for k in 0..mag.len() {
                let size = (xr[k] * xr[k] + xi[k] * xi[k]).sqrt();
                mag[k] = size + (mag[k] - size) * keep;
                if mag[k] < 1e-12 {
                    mag[k] = 0.0;
                }
                if size > 0.2 * mag[k] {
                    let r = xr[k] * qr[k] + xi[k] * qi[k];
                    let i = xi[k] * qr[k] - xr[k] * qi[k];
                    let n = (r * r + i * i).sqrt();
                    if n > 1e-20 {
                        (sr[k], si[k]) = (r / n, i / n);
                    }
                }
                let (jr, ji) = turn(0.06 * keep * rng.bipolar());
                let (ar, ai) = (sr[k] * jr - si[k] * ji, sr[k] * ji + si[k] * jr);
                let pull = (1.0 - keep) / (size + 1e-12);
                let r = (pr[k] * ar - pi[k] * ai) * keep + xr[k] * pull;
                let i = (pr[k] * ai + pi[k] * ar) * keep + xi[k] * pull;
                let n = (r * r + i * i).sqrt();
                (pr[k], pi[k]) = if n > 1e-9 { (r / n, i / n) } else { (1.0, 0.0) };
                (qr[k], qi[k]) = (xr[k], xi[k]);
            }
            self.soft.copy_from_slice(mag);
            if spread > 0 {
                box_blur(&mut self.soft, &mut self.work, spread);
                box_blur(&mut self.soft, &mut self.work, spread / 2);
            }
            for k in 0..mag.len() {
                xr[k] = self.soft[k] * pr[k];
                xi[k] = self.soft[k] * pi[k];
            }
            self.rng = rng;
        }
    }
}

impl Kernel for Blur {
    fn process(&mut self, i: &[&[f32]], o: &mut [&mut [f32]]) {
        let Self { stft, smear } = self;
        for s in 0..o[0].len() {
            let y = stft.run([[audio(i[0][s]), audio(i[1][s])]], |spec| {
                let time = ctl(i[2][s], 0.0, 20.0, 0.0);
                let keep = if time < 1e-3 {
                    0.0
                } else {
                    (-smear.seconds_per_hop / time).exp()
                };
                let spread = ctl(i[3][s], 0.0, 4000.0, 0.0) / smear.bin_hz;
                smear.run(&mut spec[0], keep, spread as usize);
            });
            let dry = stft.dry();
            let mix = ctl(i[4][s], 0.0, 1.0, 1.0);
            for c in 0..2 {
                o[c][s] = dry[c] + (y[c] - dry[c]) * mix;
            }
        }
    }

    fn reset(&mut self) {
        self.stft.reset();
        let k = &mut self.smear;
        for s in [&mut k.prev, &mut k.phase, &mut k.spin] {
            s.clear();
        }
        k.mag.iter_mut().for_each(|m| m.fill(0.0));
        k.rng = Rng::new(k.seed);
    }

    fn latency(&self) -> usize {
        self.stft.latency()
    }
}

/// Bands shown by the denoiser.
const GATE_VIEW: usize = 32;

/// Per-partial gate with a learnable noise profile.
pub(super) struct Gate {
    stft: Stft<1>,
    denoise: Denoise,
}

struct Denoise {
    power: Vec<f32>,
    work: Vec<f32>,
    /// Noise power per bin, and how many frames it was learnt from.
    noise: Vec<f32>,
    learnt: u32,
    gain: Vec<f32>,
    /// Power of a full-scale sine's peak bin.
    full: f32,
    hop_seconds: f32,
}

impl Gate {
    pub fn new(c: &MakeCtx) -> Self {
        let shape = Shape::sharp(size_for(c.sample_rate, 1024), 4);
        let bins = shape.n / 2 + 1;
        let peak = shape.windows().0.iter().sum::<f32>() * 0.5;
        let mut denoise = Denoise {
            power: vec![0.0; bins],
            work: vec![0.0; bins],
            noise: vec![0.0; bins],
            learnt: 0,
            gain: vec![0.0; bins],
            full: peak * peak,
            hop_seconds: shape.hop as f32 / c.sample_rate,
        };
        denoise.forget();
        Self {
            stft: Stft::new(shape),
            denoise,
        }
    }
}

impl Denoise {
    /// Before learning: a flat floor at −60 dBFS per partial.
    fn forget(&mut self) {
        self.noise.fill(self.full * 1e-6);
        self.learnt = 0;
    }

    fn edit(&mut self, x: &mut Spectrum, learn: bool, threshold: f32, floor: f32, release: f32) {
        x.power(&mut self.power);
        // Averaging neighbours tames the isolated bins that chirp.
        box_blur(&mut self.power, &mut self.work, 1);
        if learn {
            self.learnt = self.learnt.saturating_add(1);
            let k = (1.0 / self.learnt as f32).max(0.01);
            for (n, p) in self.noise.iter_mut().zip(&self.power) {
                *n += (p - *n) * k;
            }
        } else {
            // The next lesson starts afresh.
            self.learnt = 0;
        }
        for k in 0..self.power.len() {
            let over = self.power[k] / (self.noise[k] * threshold + 1e-20);
            let over = over.min(1e6);
            let cube = over * over * over;
            let open = cube / (1.0 + cube);
            let want = floor + (1.0 - floor) * open;
            let g = &mut self.gain[k];
            *g = want.max(*g + (want - *g) * release);
        }
        self.work.copy_from_slice(&self.gain);
        for k in 0..self.gain.len() {
            let side = |j: usize| self.work[j.min(self.gain.len() - 1)];
            let g = 0.25 * (side(k.saturating_sub(1)) + side(k + 1)) + 0.5 * self.work[k];
            for c in 0..2 {
                x.re[c][k] *= g;
                x.im[c][k] *= g;
            }
        }
    }
}

impl Kernel for Gate {
    fn process(&mut self, i: &[&[f32]], o: &mut [&mut [f32]]) {
        let Self { stft, denoise } = self;
        for s in 0..o[0].len() {
            let y = stft.run([[audio(i[0][s]), audio(i[1][s])]], |spec| {
                let threshold = db_to_gain(2.0 * ctl(i[3][s], -60.0, 80.0, 0.0));
                let floor = db_to_gain(-ctl(i[4][s], 0.0, 120.0, 0.0));
                let release = smooth_coef(
                    ctl(i[5][s], 1.0, 5000.0, 80.0) * 1e-3,
                    1.0 / denoise.hop_seconds,
                );
                denoise.edit(&mut spec[0], i[2][s] > 0.5, threshold, floor, release);
            });
            o[0][s] = y[0];
            o[1][s] = y[1];
        }
    }

    fn reset(&mut self) {
        self.stft.reset();
        self.denoise.gain.fill(0.0);
        self.denoise.forget();
    }

    fn latency(&self) -> usize {
        self.stft.latency()
    }

    fn telemetry(&self, out: &mut [f32]) -> usize {
        let n = out.len().min(GATE_VIEW);
        let gain = &self.denoise.gain;
        let top = (gain.len() - 1) as f32;
        for (b, o) in out[..n].iter_mut().enumerate() {
            // Log-spaced from about 50 Hz to the top.
            let at = top.powf(0.1 + 0.9 * b as f32 / (GATE_VIEW - 1) as f32);
            *o = sample_at(gain, at.min(top - 1.0));
        }
        n
    }
}

/// Moves and spreads partials, and tilts the spectrum.
pub(super) struct Partials {
    stft: Stft<1>,
    shifter: Shifter,
    onsets: Onsets,
    half: i64,
    bin_hz: f32,
    octaves: Vec<f32>,
    tilt: Vec<f32>,
    tilted: f32,
}

/// Partials here stay put when stretching, and tilts pivot here; Hz.
const STRETCH_PIVOT: f32 = 110.0;
const TILT_PIVOT: f32 = 1000.0;

impl Partials {
    pub fn new(c: &MakeCtx) -> Self {
        let shape = Shape::sharp(size_for(c.sample_rate, 2048), 8);
        let bins = shape.n / 2 + 1;
        let bin_hz = c.sample_rate / shape.n as f32;
        Self {
            stft: Stft::new(shape),
            shifter: Shifter::new(shape, c.sample_rate),
            onsets: Onsets::new(c.sample_rate),
            half: shape.span as i64 / 2,
            bin_hz,
            octaves: log_bins(bins, bin_hz),
            tilt: vec![1.0; bins],
            tilted: 0.0,
        }
    }
}

impl Kernel for Partials {
    fn process(&mut self, i: &[&[f32]], o: &mut [&mut [f32]]) {
        let Self {
            stft,
            shifter,
            onsets,
            half,
            bin_hz,
            octaves,
            tilt,
            tilted,
        } = self;
        for s in 0..o[0].len() {
            let x = [audio(i[0][s]), audio(i[1][s])];
            onsets.push(0.5 * (x[0] + x[1]));
            let y = stft.run([x], |spec| {
                let shift = ctl(i[2][s], -20_000.0, 20_000.0, 0.0) / *bin_hz;
                let stretch = 1.0 + ctl(i[3][s], -1.0, 1.0, 0.0);
                let pivot = STRETCH_PIVOT / *bin_hz;
                let map = |f: f32| {
                    let f = if stretch == 1.0 || f <= 0.0 {
                        f
                    } else {
                        pivot * exp2(stretch * crate::math::log2(f / pivot))
                    };
                    // Beyond the top it is dropped, not wrapped.
                    f.min(1e7) + shift
                };
                let ahead = *half - onsets.age();
                let attack = (ahead > 0 && ahead < *half).then_some(ahead as f32);
                shifter.run(&mut spec[0], map, None, attack);
                let slope = ctl(i[4][s], -24.0, 24.0, 0.0);
                if slope != *tilted {
                    *tilted = slope;
                    let pivot = TILT_PIVOT.log2();
                    for (t, oct) in tilt.iter_mut().zip(octaves.iter()) {
                        *t = exp2(((oct - pivot) * slope / 6.020_6).clamp(-10.0, 5.0));
                    }
                }
                if slope != 0.0 {
                    let x = &mut spec[0];
                    for v in x.re.iter_mut().chain(&mut x.im) {
                        v.iter_mut().zip(tilt.iter()).for_each(|(v, t)| *v *= t);
                    }
                }
            });
            let dry = stft.dry();
            let mix = ctl(i[5][s], 0.0, 1.0, 1.0);
            for c in 0..2 {
                o[c][s] = dry[c] + (y[c] - dry[c]) * mix;
            }
        }
    }

    fn reset(&mut self) {
        self.stft.reset();
        self.shifter.reset();
        self.onsets.reset();
    }

    fn latency(&self) -> usize {
        self.stft.latency()
    }
}

/// Blends two sounds partial by partial, and their bodies separately.
pub(super) struct Morph {
    stft: Stft<2>,
    blend: Blend,
}

struct Blend {
    envelope: Envelope,
    mag: Vec<f32>,
    env: [Vec<f32>; 2],
}

impl Morph {
    pub fn new(c: &MakeCtx) -> Self {
        let shape = Shape::sharp(size_for(c.sample_rate, 1024), 4);
        let bins = shape.n / 2 + 1;
        Self {
            stft: Stft::new(shape),
            blend: Blend {
                envelope: Envelope::new(bins, c.sample_rate / shape.n as f32),
                mag: vec![0.0; bins],
                env: [vec![0.0; bins], vec![0.0; bins]],
            },
        }
    }
}

impl Blend {
    /// `fine` 0..1 from the partials of A to those of B, `body` likewise
    /// for the spectral envelopes.
    fn run(&mut self, x: &mut [Spectrum; 2], fine: f32, body: f32) {
        let mut power = [0.0f32; 2];
        for (j, x) in x.iter().enumerate() {
            x.power(&mut self.mag);
            power[j] = self.mag.iter().sum();
            self.mag.iter_mut().for_each(|m| *m = m.sqrt());
            self.envelope.run(&self.mag, &mut self.env[j]);
        }
        let [a, b] = x;
        let [ea, eb] = &self.env;
        let mut after = 0.0;
        for c in 0..2 {
            let (ar, ai) = (&mut a.re[c], &mut a.im[c]);
            let (br, bi) = (&b.re[c], &b.im[c]);
            for k in 0..ar.len() {
                // Logs of body and of fine structure relative to it.
                let (la, lb) = (log2_rough(ea[k] + 1e-9), log2_rough(eb[k] + 1e-9));
                let ma = (ar[k] * ar[k] + ai[k] * ai[k]).sqrt() + 1e-12;
                let mb = (br[k] * br[k] + bi[k] * bi[k]).sqrt() + 1e-12;
                let (fa, fb) = (log2_rough(ma) - la, log2_rough(mb) - lb);
                let size = exp2(fa + (fb - fa) * fine + la + (lb - la) * body);
                // Direction: whichever side dominates here.
                let (wa, wb) = ((1.0 - fine) / ma * exp2(fa), fine / mb * exp2(fb));
                let (r, i) = (ar[k] * wa + br[k] * wb, ai[k] * wa + bi[k] * wb);
                let g = size / ((r * r + i * i).sqrt() + 1e-12);
                (ar[k], ai[k]) = (r * g, i * g);
                after += (r * r + i * i) * g * g;
            }
        }
        // Partials that only one side has are thinned out; keep the loudness
        // on a line between the two.
        let [pa, pb] = power.map(|p| 0.5 * log2_rough(p + 1e-12));
        let want = exp2(pa + (pb - pa) * fine.max(body.min(0.5)));
        let g = (want / (after.sqrt() + 1e-9)).min(8.0);
        for v in a.re.iter_mut().chain(&mut a.im) {
            v.iter_mut().for_each(|v| *v *= g);
        }
    }
}

impl Kernel for Morph {
    fn process(&mut self, i: &[&[f32]], o: &mut [&mut [f32]]) {
        let Self { stft, blend } = self;
        for s in 0..o[0].len() {
            let x = [
                [audio(i[0][s]), audio(i[1][s])],
                [audio(i[2][s]), audio(i[3][s])],
            ];
            let y = stft.run(x, |spec| {
                blend.run(
                    spec,
                    ctl(i[4][s], 0.0, 1.0, 0.5),
                    ctl(i[5][s], 0.0, 1.0, 0.5),
                );
            });
            o[0][s] = y[0];
            o[1][s] = y[1];
        }
    }

    fn reset(&mut self) {
        self.stft.reset();
    }

    fn latency(&self) -> usize {
        self.stft.latency()
    }
}

/// Rebuilds a voice from its spectral envelope on a steady buzz or breath.
pub(super) struct Robot {
    n: usize,
    hop: usize,
    fft: Fast,
    window: Vec<f32>,
    input: Vec<f32>,
    pos: usize,
    until: usize,
    re: Vec<f32>,
    im: Vec<f32>,
    mag: Vec<f32>,
    raw_env: Vec<f32>,
    env: Vec<f32>,
    envelope: Envelope,
    /// One response of the vocal tract, centred, and its energy.
    pulse: Vec<f32>,
    /// Phase of the response per bin (cos, sin): a short downward chirp. All
    /// partials peaking at once would be a needle with no headroom left.
    chirp: Vec<(f32, f32)>,
    energy: f32,
    /// Mean square of the input frame.
    loud: f32,
    /// How noisy the input is right now, 0..1.
    hiss: f32,
    /// Output ring of two frames and the slot being played.
    out: Vec<f32>,
    play: usize,
    phase: f32,
    window_power: f32,
    bin_hz: f32,
    sr: f32,
    seed: u64,
    rng: Rng,
}

impl Robot {
    pub fn new(c: &MakeCtx) -> Self {
        let n = size_for(c.sample_rate, 1024);
        let bins = n / 2 + 1;
        let window = crate::fft::hann(n);
        let seed = seed(c);
        let bin_hz = c.sample_rate / n as f32;
        Self {
            n,
            hop: n / 4,
            fft: Fast::new(n),
            window_power: window.iter().map(|w| w * w).sum(),
            window,
            input: vec![0.0; n],
            pos: 0,
            until: n / 4,
            re: vec![0.0; n],
            im: vec![0.0; n],
            mag: vec![0.0; bins],
            raw_env: vec![0.0; bins],
            env: vec![0.0; bins],
            envelope: Envelope::new(bins, bin_hz),
            pulse: vec![0.0; n],
            chirp: (0..bins)
                .map(|k| {
                    let sweep = 0.008 * c.sample_rate / n as f32;
                    let x = k as f32 / bins as f32;
                    // Group delay runs from +half to −half the sweep; the
                    // alternating sign puts the pulse in mid-frame.
                    turn((0.5 * sweep * (x - x * x) * bins as f32 + 0.5 * k as f32).fract())
                })
                .collect(),
            energy: 1.0,
            loud: 0.0,
            hiss: 0.0,
            out: vec![0.0; 2 * n],
            play: 0,
            phase: 0.0,
            bin_hz,
            sr: c.sample_rate,
            seed,
            rng: Rng::new(seed),
        }
    }

    fn analyse(&mut self, formant: f32, whisper: f32) {
        let (new, old) = self.input.split_at(self.pos);
        for (i, (x, w)) in old.iter().chain(new).zip(&self.window).enumerate() {
            self.re[i] = x * w;
        }
        self.im.fill(0.0);
        self.loud = self.re.iter().map(|x| x * x).sum::<f32>() / self.window_power;
        self.fft.forward(&mut self.re, &mut self.im);
        for (k, m) in self.mag.iter_mut().enumerate() {
            *m = (self.re[k] * self.re[k] + self.im[k] * self.im[k]).sqrt();
        }
        let split = ((3000.0 / self.bin_hz) as usize).min(self.mag.len());
        let sum = |x: &[f32]| x.iter().map(|m| m * m).sum::<f32>();
        let (low, high) = (sum(&self.mag[..split]), sum(&self.mag[split..]));
        self.hiss = if high > low {
            1.0
        } else {
            (high / (low + 1e-12)).powi(2)
        };
        self.envelope.run(&self.mag, &mut self.raw_env);
        for (k, e) in self.env.iter_mut().enumerate() {
            *e = sample_at(&self.raw_env, k as f32 / formant);
        }
        self.breathe(self.hiss.max(whisper).sqrt());
        self.shape_pulse();
    }

    /// Overlap-add noise with the voice's envelope.
    fn breathe(&mut self, amount: f32) {
        let (n, half) = (self.n, self.n / 2);
        let total: f32 = self.env.iter().map(|e| e * e).sum::<f32>() * 2.0 + 1e-12;
        // Four overlapping Hann windows of uncorrelated noise add in power
        // to 1.5; Parseval gives the frame's power.
        let gain = amount * (self.loud / 1.5 / total).sqrt() * n as f32;
        for k in 0..=half {
            let (c, s) = turn(self.rng.unit());
            let (r, i) = (self.env[k] * c * gain, self.env[k] * s * gain);
            (self.re[k], self.im[k]) = (r, i);
            (self.re[(n - k) & (n - 1)], self.im[(n - k) & (n - 1)]) = (r, -i);
        }
        (self.im[0], self.im[half]) = (0.0, 0.0);
        self.fft.inverse(&mut self.re, &mut self.im);
        let mask = self.out.len() - 1;
        for i in 0..n {
            self.out[(self.play + i) & mask] += self.re[i] * self.window[i];
        }
    }

    fn shape_pulse(&mut self) {
        let (n, half) = (self.n, self.n / 2);
        for k in 0..=half {
            let (c, d) = self.chirp[k];
            let (r, i) = (self.env[k] * c, self.env[k] * d);
            (self.re[k], self.im[k]) = (r, i);
            (self.re[(n - k) & (n - 1)], self.im[(n - k) & (n - 1)]) = (r, -i);
        }
        (self.im[0], self.im[half]) = (0.0, 0.0);
        self.fft.inverse(&mut self.re, &mut self.im);
        for ((p, x), w) in self.pulse.iter_mut().zip(&self.re).zip(&self.window) {
            *p = x * w;
        }
        self.energy = self.pulse.iter().map(|x| x * x).sum::<f32>() + 1e-12;
    }

    /// Lay a pulse down so its centre comes out half a frame from now,
    /// `late` (0..1) samples after the grid.
    fn strike(&mut self, late: f32, gain: f32) {
        let mask = self.out.len() - 1;
        let mut before = 0.0;
        for (i, p) in self.pulse.iter().enumerate() {
            // The pulse is smooth and faded at both ends: a linear
            // interpolation between samples only costs the very top.
            let x = p + (before - p) * late;
            before = *p;
            self.out[(self.play + i) & mask] += x * gain;
        }
    }
}

impl Kernel for Robot {
    fn process(&mut self, i: &[&[f32]], o: &mut [&mut [f32]]) {
        for s in 0..o[0].len() {
            let whisper = ctl(i[2][s], 0.0, 1.0, 0.0);
            self.input[self.pos] = audio(i[0][s]);
            self.pos = (self.pos + 1) & (self.n - 1);
            self.until -= 1;
            if self.until == 0 {
                self.until = self.hop;
                let formant = exp2(ctl(i[3][s], -12.0, 12.0, 0.0) / 12.0);
                self.analyse(formant, whisper);
            }
            let step = note_to_hz(ctl(i[1][s], 0.0, 120.0, 45.0)) / self.sr;
            self.phase += step;
            if self.phase >= 1.0 {
                self.phase -= self.phase.floor();
                let buzz = (1.0 - self.hiss.max(whisper)).max(0.0).sqrt();
                if buzz > 0.0 {
                    let gain = buzz * (self.loud / (step * self.energy)).sqrt();
                    self.strike(1.0 - self.phase / step, gain);
                }
            }
            o[0][s] = std::mem::take(&mut self.out[self.play]);
            self.play = (self.play + 1) & (self.out.len() - 1);
        }
    }

    fn reset(&mut self) {
        self.input.fill(0.0);
        self.out.fill(0.0);
        self.pulse.fill(0.0);
        (self.pos, self.play, self.until) = (0, 0, self.hop);
        (self.energy, self.loud, self.hiss, self.phase) = (1.0, 0.0, 0.0, 0.0);
        self.rng = Rng::new(self.seed);
    }

    fn latency(&self) -> usize {
        // Half a frame to see a sound centred, half to play its pulse.
        self.n - self.n / 8
    }
}
