//! Zero-latency convolution with an even load.
//!
//! The impulse response is cut up: the first 128 samples run as a plain
//! FIR, the rest as FFT partitions of 64, 512 and 2048 samples. A partition
//! size B only serves the response from 2B onwards, so there is a whole
//! block of time to compute each result. That work is a list of small
//! resumable steps, of which an equal share is done every 16 frames: no
//! block of audio costs noticeably more than any other.

use super::ir;
use super::parts::*;
use crate::kernel::{Config, MakeCtx};

effect! { Convolve, "convolve", "Convolution", "space",
    "Puts the sound in a sampled or imagined place. Config sample: any impulse response. Config text: a place to synthesise, such as `cathedral`, `chapel`, `tunnel`, `tin can`, `forest`, `canyon`, `cave`, `bathroom`, `stairwell`, `warehouse`, `car`, `pipe`, `underwater`, with words like `huge`, `small`, `dark`, `bright`, `long 9s`; any other word invents a place of its own.",
    "response level over time, 32 values, 0..1 for -60..0 dB";
    PREDELAY = "predelay", 0.0, 0.0, 0.5, "seconds";
    DECAY = "decay", 1.0, 0.2, 1.0, "shortens the response; 1 leaves it as it is";
    WIDTH = "width", 1.0, 0.0, 1.5, "0 mono, 1 natural, more is wider";
    LOW_CUT = "low cut", 70.0, 20.0, 1000.0, "Hz, on the reverb only";
    HIGH_CUT = "high cut", 14_000.0, 1000.0, 20_000.0, "Hz, on the reverb only";
    MIX = "mix", 0.3, 0.0, 1.0, "dry to wet";
}

/// Partition sizes. Each must be a multiple of [`PERIOD`].
const BLOCKS: [usize; 3] = [64, 512, 2048];
/// Taps of the direct part: twice the first partition size.
const HEAD: usize = 2 * BLOCKS[0];

/// Radix-2 FFT that can stop and resume between any two butterflies.
struct Plan {
    n: usize,
    /// Twiddles of each stage, contiguous: stage with half-length h starts
    /// at h − 1.
    cos: Vec<f32>,
    sin: Vec<f32>,
    rev: Vec<u32>,
}

impl Plan {
    fn new(n: usize) -> Self {
        let bits = n.trailing_zeros();
        let (mut cos, mut sin) = (Vec::with_capacity(n), Vec::with_capacity(n));
        for s in 0..bits {
            let half = 1usize << s;
            for k in 0..half {
                let a = -std::f64::consts::PI * k as f64 / half as f64;
                cos.push(a.cos() as f32);
                sin.push(a.sin() as f32);
            }
        }
        let rev = (0..n as u32).map(|i| i.reverse_bits() >> (32 - bits)).collect();
        Self { n, cos, sin, rev }
    }
    fn stages(&self) -> usize {
        self.n.trailing_zeros() as usize
    }
    /// Butterflies `from..from + m` (of n/2) of one stage on data that was
    /// put in bit-reversed order.
    fn pass(&self, stage: usize, re: &mut [f32], im: &mut [f32], from: usize, m: usize) {
        let half = 1usize << stage;
        let (mut b, end) = (from, from + m);
        while b < end {
            let k = b % half;
            let run = (half - k).min(end - b);
            let start = b / half * 2 * half;
            let (ra, rb) = re[start..start + 2 * half].split_at_mut(half);
            let (ia, ib) = im[start..start + 2 * half].split_at_mut(half);
            let w = half - 1 + k;
            butterflies(
                [&mut ra[k..k + run], &mut rb[k..k + run]],
                [&mut ia[k..k + run], &mut ib[k..k + run]],
                &self.cos[w..w + run],
                &self.sin[w..w + run],
            );
            b += run;
        }
    }
}

#[inline(always)]
fn butterflies([ra, rb]: [&mut [f32]; 2], [ia, ib]: [&mut [f32]; 2], cos: &[f32], sin: &[f32]) {
    let n = cos.len();
    let (ra, rb, ia, ib, sin) = (&mut ra[..n], &mut rb[..n], &mut ia[..n], &mut ib[..n], &sin[..n]);
    for i in 0..n {
        let tr = rb[i] * cos[i] - ib[i] * sin[i];
        let ti = rb[i] * sin[i] + ib[i] * cos[i];
        rb[i] = ra[i] - tr;
        ib[i] = ia[i] - ti;
        ra[i] += tr;
        ia[i] += ti;
    }
}

/// Split-complex spectra, left and right.
struct Spectra {
    re: [Vec<f32>; 2],
    im: [Vec<f32>; 2],
}

impl Spectra {
    fn new(len: usize) -> Self {
        let v = || [vec![0.0; len], vec![0.0; len]];
        Self { re: v(), im: v() }
    }
    fn clear(&mut self) {
        self.re.iter_mut().chain(&mut self.im).for_each(|v| v.fill(0.0));
    }
}

/// The steps of one partitioned block, in order.
#[derive(Clone, Copy)]
enum Step {
    /// Input window into bit-reversed order, left as real, right as
    /// imaginary part.
    Load,
    Forward(usize),
    /// Separate the two channels' spectra.
    Split,
    /// Multiply one past block with one partition and accumulate.
    Multiply(usize),
    /// Both channels' products back into one complex spectrum.
    /// From here on, once for each end of the block.
    Join(usize),
    Inverse(usize, usize),
    /// Keep the valid half.
    Store(usize),
}

/// All partitions of one size.
struct Level {
    block: usize,
    plan: Plan,
    parts: usize,
    response: Spectra,
    /// Past input spectra, a ring over `parts`.
    history: Spectra,
    newest: usize,
    /// Three blocks of input: two being transformed, one being filled.
    input: [Vec<f32>; 2],
    filling: usize,
    re: Vec<f32>,
    im: Vec<f32>,
    /// Products with the fade at the start and at the end of the block.
    sum: [Spectra; 2],
    /// Being played, and being computed.
    out: [Vec<f32>; 2],
    next: [Vec<f32>; 2],
    /// Extra decay (nepers per second) at both ends of the block being
    /// computed. Where they differ the block is computed for both and
    /// crossfaded, so the response reshapes without steps.
    fade: [f32; 2],
    /// (step, number of items, cost per item in rough nanoseconds)
    steps: Vec<(Step, usize, f32)>,
    share: f32,
    at: usize,
    item: usize,
    credit: f32,
    /// Seconds from the start of the response to each partition.
    start: f32,
    seconds: f32,
    pos: usize,
}

impl Level {
    /// `ir` is the piece of the response this level is in charge of, which
    /// starts at `offset` samples.
    fn new(block: usize, ir: [&[f32]; 2], offset: usize, sr: f32) -> Self {
        let n = 2 * block;
        let bins = block + 1;
        let plan = Plan::new(n);
        let parts = ir[0].len().div_ceil(block);
        let mut response = Spectra::new(parts * bins);
        let (mut re, mut im) = (vec![0.0; n], vec![0.0; n]);
        for p in 0..parts {
            for (c, h) in ir.iter().enumerate() {
                re.fill(0.0);
                im.fill(0.0);
                for (i, v) in h[p * block..].iter().take(block).enumerate() {
                    re[plan.rev[i] as usize] = v / n as f32;
                }
                for s in 0..plan.stages() {
                    plan.pass(s, &mut re, &mut im, 0, block);
                }
                response.re[c][p * bins..(p + 1) * bins].copy_from_slice(&re[..bins]);
                response.im[c][p * bins..(p + 1) * bins].copy_from_slice(&im[..bins]);
            }
        }
        let mut steps = vec![(Step::Load, n, 1.2)];
        steps.extend((0..plan.stages()).map(|s| (Step::Forward(s), block, if s < 2 { 2.0 } else { 0.8 })));
        steps.push((Step::Split, bins, 2.0));
        steps.extend((0..parts).map(|p| (Step::Multiply(p), bins, 0.8)));
        for end in 0..2 {
            steps.push((Step::Join(end), bins, 2.5));
            steps.extend((0..plan.stages()).map(|s| (Step::Inverse(end, s), block, if s < 2 { 2.0 } else { 0.8 })));
            steps.push((Step::Store(end), block, 0.6));
        }
        let total: f32 = steps.iter().map(|s| s.1 as f32 * s.2).sum();
        let two = |len: usize| [vec![0.0; len], vec![0.0; len]];
        Self {
            block,
            parts,
            response,
            history: Spectra::new(parts * bins),
            newest: 0,
            input: two(3 * block),
            filling: 0,
            re,
            im,
            sum: [Spectra::new(bins), Spectra::new(bins)],
            fade: [0.0; 2],
            out: two(block),
            next: two(block),
            share: total * PERIOD as f32 / block as f32,
            at: steps.len(),
            steps,
            item: 0,
            credit: 0.0,
            start: offset as f32 / sr,
            seconds: block as f32 / sr,
            plan,
            pos: 0,
        }
    }

    /// Once per period: at a block boundary hand over the finished block and
    /// begin the next, then do this period's share of the work. `fade` is
    /// the wanted extra decay.
    fn work(&mut self, fade: f32) {
        if self.pos == self.block {
            self.pos = 0;
            // Normally done already; the shares add up to the whole.
            self.advance(f32::INFINITY);
            self.fade = [self.fade[1], fade];
            std::mem::swap(&mut self.out, &mut self.next);
            self.filling = (self.filling + 1) % 3;
            self.newest = (self.newest + self.parts - 1) % self.parts;
            (self.at, self.item, self.credit) = (0, 0, 0.0);
        }
        self.advance(self.share);
    }

    fn advance(&mut self, credit: f32) {
        self.credit += credit;
        while self.credit > 0.0 && self.at < self.steps.len() {
            let (step, items, cost) = self.steps[self.at];
            let left = items - self.item;
            let m = ((self.credit / cost) as usize).saturating_add(1).min(left);
            // A steady response needs no second version.
            let second = matches!(step, Step::Join(1) | Step::Inverse(1, _) | Step::Store(1));
            if !second || self.moving() {
                self.perform(step, self.item, m);
            }
            self.credit -= m as f32 * cost;
            self.item += m;
            if self.item == items {
                self.at += 1;
                self.item = 0;
            }
        }
    }

    fn moving(&self) -> bool {
        self.fade[0] != self.fade[1]
    }

    fn perform(&mut self, step: Step, from: usize, m: usize) {
        let (n, block, bins) = (self.plan.n, self.block, self.block + 1);
        let range = from..from + m;
        match step {
            Step::Load => {
                // The window ends with the block just filled.
                let first = (self.filling + 1) % 3 * block;
                for i in range {
                    let src = (first + i) % (3 * block);
                    let dst = self.plan.rev[i] as usize;
                    self.re[dst] = self.input[0][src];
                    self.im[dst] = self.input[1][src];
                }
            }
            Step::Forward(s) => self.plan.pass(s, &mut self.re, &mut self.im, from, m),
            Step::Split => {
                let base = self.newest * bins;
                for k in range {
                    let j = (n - k) % n;
                    let (a, b, c, d) = (self.re[k], self.im[k], self.re[j], self.im[j]);
                    self.history.re[0][base + k] = 0.5 * (a + c);
                    self.history.im[0][base + k] = 0.5 * (b - d);
                    self.history.re[1][base + k] = 0.5 * (b + d);
                    self.history.im[1][base + k] = 0.5 * (c - a);
                }
            }
            Step::Multiply(p) => {
                let past = (self.newest + p) % self.parts * bins;
                let h = p * bins;
                let ends = if self.moving() { 2 } else { 1 };
                for (sum, fade) in self.sum.iter_mut().zip(self.fade).take(ends) {
                    let gain = (-fade * (self.start + p as f32 * self.seconds)).exp();
                    for c in 0..2 {
                        multiply_add(
                            [&mut sum.re[c][range.clone()], &mut sum.im[c][range.clone()]],
                            [&self.history.re[c][past + from..][..m], &self.history.im[c][past + from..][..m]],
                            [&self.response.re[c][h + from..][..m], &self.response.im[c][h + from..][..m]],
                            gain,
                            p == 0,
                        );
                    }
                }
            }
            Step::Join(end) => {
                let sum = &self.sum[end];
                for k in range {
                    let (lr, li) = (sum.re[0][k], sum.im[0][k]);
                    let (rr, ri) = (sum.re[1][k], sum.im[1][k]);
                    let (a, b) = (self.plan.rev[k] as usize, self.plan.rev[(n - k) % n] as usize);
                    self.re[b] = lr + ri;
                    self.im[b] = rr - li;
                    self.re[a] = lr - ri;
                    self.im[a] = li + rr;
                }
            }
            // Swapping the parts turns the transform around.
            Step::Inverse(_, s) => self.plan.pass(s, &mut self.im, &mut self.re, from, m),
            Step::Store(0) => {
                self.next[0][range.clone()].copy_from_slice(&self.re[block + from..][..m]);
                self.next[1][range].copy_from_slice(&self.im[block + from..][..m]);
            }
            Step::Store(_) => {
                for i in range {
                    let t = i as f32 / block as f32;
                    self.next[0][i] += t * (self.re[block + i] - self.next[0][i]);
                    self.next[1][i] += t * (self.im[block + i] - self.next[1][i]);
                }
            }
        }
    }

    #[inline(always)]
    fn tick(&mut self, x: Frame) -> Frame {
        let at = self.filling * self.block + self.pos;
        self.input[0][at] = x[0];
        self.input[1][at] = x[1];
        let y = [self.out[0][self.pos], self.out[1][self.pos]];
        self.pos += 1;
        y
    }

    fn clear(&mut self) {
        self.history.clear();
        self.input.iter_mut().chain(&mut self.out).chain(&mut self.next).for_each(|v| v.fill(0.0));
        self.newest = 0;
        self.filling = 0;
        self.fade = [0.0; 2];
        self.at = self.steps.len();
        self.item = 0;
        self.credit = 0.0;
        self.pos = 0;
    }
}

/// `sum += gain · x · h`, or `=` for the first partition.
#[inline(always)]
fn multiply_add([sr, si]: [&mut [f32]; 2], [xr, xi]: [&[f32]; 2], [hr, hi]: [&[f32]; 2], gain: f32, first: bool) {
    let n = sr.len();
    let (si, xr, xi, hr, hi) = (&mut si[..n], &xr[..n], &xi[..n], &hr[..n], &hi[..n]);
    if first {
        sr.fill(0.0);
        si.fill(0.0);
    }
    for i in 0..n {
        sr[i] += gain * (xr[i] * hr[i] - xi[i] * hi[i]);
        si[i] += gain * (xr[i] * hi[i] + xi[i] * hr[i]);
    }
}

/// Direct FIR over the first [`HEAD`] taps. History is stored twice so that
/// it is always contiguous.
struct Head {
    /// Reversed responses.
    taps: [[f32; HEAD]; 2],
    past: [[f32; 2 * HEAD]; 2],
    w: usize,
}

impl Head {
    #[inline(always)]
    fn tick(&mut self, x: Frame) -> Frame {
        let w = self.w;
        self.w = (w + 1) % HEAD;
        let mut y = [0.0; 2];
        for c in 0..2 {
            self.past[c][w] = x[c];
            self.past[c][w + HEAD] = x[c];
            let window = &self.past[c][w + 1..w + 1 + HEAD];
            // Eight partial sums let the compiler use vector registers.
            let mut sum = [0.0f32; 8];
            for (a, b) in window.chunks_exact(8).zip(self.taps[c].chunks_exact(8)) {
                for i in 0..8 {
                    sum[i] += a[i] * b[i];
                }
            }
            y[c] = sum.iter().sum();
        }
        y
    }
}

struct Convolve {
    sr: f32,
    head: Box<Head>,
    levels: Vec<Level>,
    before: [Ring; 2],
    door: TapBank<1>,
    predelay: f32,
    cuts: Cuts,
    /// Natural decay time of the response in seconds.
    natural: f32,
    fade: f32,
    fresh: bool,
    /// Frames of response, and frames since the last sound went in.
    len: usize,
    quiet: usize,
    /// Frames into the control period.
    phase: usize,
    picture: [f32; 32],
}

impl Convolve {
    /// Nothing went in for so long that nothing can come out: skip the work.
    /// Devices can then keep several places ready and feed only one.
    fn asleep(&self) -> bool {
        self.quiet > self.len + 4 * BLOCKS[BLOCKS.len() - 1]
    }

    /// Start over from silence, in step with the control period.
    fn wake(&mut self) {
        if self.asleep() {
            self.clear();
            for l in &mut self.levels {
                l.pos = self.phase;
                l.fade = [self.fade; 2];
            }
        }
        self.quiet = 0;
    }

    fn clear(&mut self) {
        self.head.past = [[0.0; 2 * HEAD]; 2];
        self.head.w = 0;
        self.levels.iter_mut().for_each(Level::clear);
    }
}

impl Fx<N> for Convolve {
    fn new(c: &MakeCtx, cfg: &Config) -> Self {
        let sr = c.sample_rate;
        let sampled = cfg.sample.as_ref().and_then(|n| c.samples.get(n)).filter(|s| !s.is_empty());
        let ir = match sampled {
            Some(s) => ir::from_sample(s, sr),
            None => ir::imagine(cfg.text.as_deref().unwrap_or("cathedral"), sr),
        };
        let len = ir[0].len();
        let mut taps = [[0.0; HEAD]; 2];
        for (t, h) in taps.iter_mut().zip(&ir) {
            for (i, v) in h.iter().take(HEAD).enumerate() {
                t[HEAD - 1 - i] = *v;
            }
        }
        let mut levels = Vec::new();
        for (i, &block) in BLOCKS.iter().enumerate() {
            let from = 2 * block;
            let to = BLOCKS.get(i + 1).map_or(len, |b| 2 * b).min(len);
            if from < to {
                levels.push(Level::new(block, [&ir[0][from..to], &ir[1][from..to]], from, sr));
            }
        }
        Self {
            sr,
            head: Box::new(Head { taps, past: [[0.0; 2 * HEAD]; 2], w: 0 }),
            levels,
            before: [Ring::seconds(0.5, sr), Ring::seconds(0.5, sr)],
            door: TapBank::new(0.04, sr),
            predelay: f32::NAN,
            cuts: Cuts::default(),
            natural: ir::decay_time(&ir[0], sr),
            fade: 0.0,
            fresh: true,
            len,
            quiet: usize::MAX / 2,
            phase: 0,
            picture: ir::picture(&ir[0]),
        }
    }

    fn update(&mut self, c: &Ctl<N>) {
        let predelay = c.target(PREDELAY);
        if self.door.idle() && predelay != self.predelay {
            self.predelay = predelay;
            self.door.change(|t| t.push(predelay * self.sr, [1.0; 2]));
        }
        let fade = 6.908 / self.natural * (1.0 / c.target(DECAY) - 1.0);
        let k = if self.fresh || (fade - self.fade).abs() < 1e-4 { 1.0 } else { period_coef(0.05, self.sr) };
        self.fade += (fade - self.fade) * k;
        self.fresh = false;
        self.phase = 0;
        if !self.asleep() {
            self.levels.iter_mut().for_each(|l| l.work(self.fade));
        }
        self.cuts.set(c.v[LOW_CUT], c.v[HIGH_CUT], self.sr);
    }

    fn run(&mut self, c: &mut Ctl<N>, x: &[Frame], y: &mut [Frame]) {
        for x in x {
            self.before[0].push(x[0]);
            self.before[1].push(x[1]);
        }
        let mut into = [[0.0; 2]; PERIOD];
        self.door.run(&self.before, &mut into[..x.len()]);
        for ((x, y), into) in x.iter().zip(y).zip(into) {
            c.tick();
            let mut wet = [0.0; 2];
            if into != [0.0; 2] {
                self.wake();
            }
            if !self.asleep() {
                wet = self.head.tick(into);
                for l in &mut self.levels {
                    let v = l.tick(into);
                    wet = [wet[0] + v[0], wet[1] + v[1]];
                }
            }
            self.quiet = self.quiet.saturating_add(1);
            self.phase += 1;
            let wet = widen(self.cuts.tick(wet), c.v[WIDTH]);
            *y = blend(*x, wet, c.v[MIX]);
        }
    }

    fn reset(&mut self) {
        self.clear();
        self.quiet = usize::MAX / 2;
        self.phase = 0;
        self.before.iter_mut().for_each(Ring::clear);
        self.door.reset();
        self.predelay = f32::NAN;
        self.cuts.clear();
        self.fresh = true;
        self.fade = 0.0;
    }

    fn telemetry(&self, out: &mut [f32]) -> usize {
        fill(out, &self.picture)
    }
}

#[cfg(test)]
mod tests {
    use crate::testkit::*;

    /// A second burst after a long pause sounds like the first one, although
    /// the kernel slept in between and wakes at an odd moment.
    #[test]
    fn sleeps_without_a_trace() {
        let cfg = Config { text: Some("tin can".into()), ..Default::default() };
        let mut k = make("convolve", &cfg, 48_000.0, &SamplePool::default());
        let burst: Vec<f32> = {
            let mut rng = Rng::new(8);
            (0..500).map(|_| rng.bipolar()).collect()
        };
        let (gap, len) = (480_037, 60_000);
        let mut x = vec![0.0; gap + len];
        x[..500].copy_from_slice(&burst);
        x[gap..gap + 500].copy_from_slice(&burst);
        let y = run("convolve", k.as_mut(), &[("left", &x), ("right", &x), ("mix", &[1.0])], x.len());
        assert!(rms(&y[0][..len]) > 1e-3);
        // The cuts are updated on a different grid, hence not bit for bit.
        let err: Vec<f32> = (0..len).map(|i| y[0][i] - y[0][gap + i]).collect();
        assert!(rms(&err) < 1e-3 * rms(&y[0][..len]), "{}", rms(&err) / rms(&y[0][..len]));
    }
    use crate::{Config, Rng, Sample, SamplePool};
    use std::sync::Arc;

    /// Against a plain sum of products, across all partition sizes.
    #[test]
    fn equals_direct_convolution_without_latency() {
        let mut rng = Rng::new(4);
        let n = 9000;
        let mut side = || -> Vec<f32> { (0..n).map(|i| rng.bipolar() * (1.0 - i as f32 / n as f32)).collect() };
        let (l, r) = (side(), side());
        let mut pool = SamplePool::default();
        pool.insert("ir", Arc::new(Sample::stereo("ir", 48_000.0, l.clone(), r.clone())));
        let cfg = Config { sample: Some("ir".into()), ..Default::default() };
        let mut x = vec![0.0; 12_000];
        for (i, v) in [(0, 1.0), (1, -0.5), (777, 0.8), (2600, -0.3)] {
            x[i] = v;
        }
        let open = [("low cut", &[20.0f32][..]), ("high cut", &[20_000.0]), ("mix", &[1.0])];
        let mut ins = vec![("left", &x[..]), ("right", &x[..])];
        ins.extend(open);
        let mut k = make("convolve", &cfg, 48_000.0, &pool);
        let y = run("convolve", k.as_mut(), &ins, x.len());
        // The cuts colour both the same way: send the expected result
        // through a convolution with a single tap.
        let direct = |h: &[f32]| -> Vec<f32> {
            (0..x.len()).map(|t| [0usize, 1, 777, 2600].iter().filter(|s| t >= **s && t - **s < n).map(|s| x[*s] * h[t - s]).sum()).collect()
        };
        let (el, er) = (direct(&l), direct(&r));
        pool.insert("one", Arc::new(Sample::mono("one", 48_000.0, vec![1.0])));
        let cfg = Config { sample: Some("one".into()), ..Default::default() };
        let mut one = make("convolve", &cfg, 48_000.0, &pool);
        let mut ins = vec![("left", &el[..]), ("right", &er[..])];
        ins.extend(open);
        let e = run("convolve", one.as_mut(), &ins, x.len());
        for c in 0..2 {
            // The response is normalised, so compare shapes.
            let g = rms(&y[c]) / rms(&e[c]);
            let err: Vec<f32> = y[c].iter().zip(&e[c]).map(|(a, b)| a - g * b).collect();
            assert!(rms(&err) < 3e-4 * rms(&y[c]), "channel {c}: error {}", rms(&err) / rms(&y[c]));
        }
    }
}
