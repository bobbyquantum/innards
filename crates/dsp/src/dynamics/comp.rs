//! Level detection shared by the dynamics kernels, and the two compressors.

use crate::filter::parts::{Tpt2, audio, flush, lim, prewarp, time_coef, to_db};
use crate::kernel::{BLOCK, Kernel};
use crate::time::parts::Linger;
use crate::math::db_to_gain;

/// Averaging time of the RMS detector.
const RMS_SECONDS: f32 = 0.01;
/// How slowly the second release stage of `auto` fills and drains.
const AUTO_CHARGE: f32 = 0.35;
const AUTO_DRAIN: f32 = 1.2;

/// Peak meter with a fast attack and a readable fall.
#[derive(Clone, Copy)]
pub struct Meter {
    peak: f32,
    fall: f32,
}

impl Meter {
    pub fn new(sr: f32) -> Self {
        Self { peak: 0.0, fall: -10.0 / sr }
    }
    /// Take in one block's peak.
    pub fn block(&mut self, peak: f32, frames: usize) {
        self.peak = (self.peak * crate::math::exp2(self.fall * frames as f32)).max(peak);
    }
    pub fn db(&self) -> f32 {
        to_db(self.peak).max(-120.0)
    }
    pub fn reset(&mut self) {
        self.peak = 0.0;
    }
}

/// Stereo-linked level detector: sidechain high-pass, then a blend of peak
/// and RMS.
pub struct Detector {
    hp: Tpt2<2>,
    power: f32,
    rms_coef: f32,
}

impl Detector {
    pub fn new(sr: f32) -> Self {
        Self {
            hp: Tpt2::default(),
            power: 0.0,
            rms_coef: time_coef(RMS_SECONDS, sr),
        }
    }
    /// Level in dB. `g` is the prewarped high-pass cutoff, used when `cut`.
    #[inline(always)]
    pub fn level(&mut self, mut x: [f32; 2], g: f32, cut: bool, rms: f32) -> f32 {
        if cut {
            x = self.hp.run(x, g, std::f32::consts::SQRT_2).0;
        }
        let peak = x[0].abs().max(x[1].abs());
        self.power += self.rms_coef * (peak * peak - self.power);
        let mean = (2.0 * self.power).sqrt();
        to_db(peak + (mean - peak) * lim(rms, 0.0, 1.0))
    }

    /// [`Self::level`] for a block with resting knobs.
    fn levels(&mut self, x: &[[f32; 2]], g: f32, cut: bool, rms: f32, out: &mut [f32; BLOCK]) {
        let mut peak = [0.0f32; BLOCK];
        let mut power = [0.0f32; BLOCK];
        for ((x, peak), power) in x.iter().zip(&mut peak).zip(&mut power) {
            let x = if cut { self.hp.run(*x, g, std::f32::consts::SQRT_2).0 } else { *x };
            *peak = x[0].abs().max(x[1].abs());
            self.power += self.rms_coef * (*peak * *peak - self.power);
            *power = self.power;
        }
        let rms = lim(rms, 0.0, 1.0);
        for ((out, peak), power) in out.iter_mut().zip(&peak).zip(&power) {
            let mean = (2.0 * power).sqrt();
            *out = to_db(peak + (mean - peak) * rms);
        }
    }
    fn still(&self) -> bool {
        self.power == 0.0 && self.hp.still()
    }
    pub fn flush(&mut self) {
        self.hp.flush();
        flush(&mut self.power);
    }
    pub fn reset(&mut self) {
        self.hp = Tpt2::default();
        self.power = 0.0;
    }
}

/// Smooths gain reduction in dB. Release runs before attack ("decoupled"),
/// so the reduction rides the peaks of the waveform instead of sagging
/// between them, and static curves come out exact.
#[derive(Default)]
struct Ballistics {
    held: f32,
    slow: f32,
    out: f32,
}

impl Ballistics {
    #[inline(always)]
    fn run(&mut self, target: f32, attack: f32, release: f32, auto: f32, charge: f32, drain: f32) -> f32 {
        self.held = target.max(self.held + release * (target - self.held));
        let c = if self.held > self.slow { charge } else { drain };
        self.slow += c * (self.held - self.slow);
        let goal = self.held.max(self.slow * auto);
        self.out += attack * (goal - self.out);
        self.out
    }
    fn flush(&mut self) {
        flush(&mut self.held);
        flush(&mut self.slow);
        flush(&mut self.out);
    }
}

/// dB above the threshold with a soft knee: 0 below, `over` above, a parabola
/// in between.
#[inline(always)]
fn knee(over: f32, width: f32) -> f32 {
    let t = lim(over + 0.5 * width, 0.0, width);
    t * t / (2.0 * width + 1e-6) + (over - 0.5 * width).max(0.0)
}

/// Everything a compressor keeps besides its character.
struct Core {
    sr: f32,
    det: Detector,
    env: Ballistics,
    charge: f32,
    drain: f32,
    meters: [Meter; 2],
}

impl Core {
    fn new(sr: f32) -> Self {
        Self {
            sr,
            det: Detector::new(sr),
            env: Ballistics::default(),
            charge: time_coef(AUTO_CHARGE, sr),
            drain: time_coef(AUTO_DRAIN, sr),
            meters: [Meter::new(sr); 2],
        }
    }
    /// Read both channels; the peak of them.
    fn listen(i: &[&[f32]], x: &mut [[f32; 2]; BLOCK]) -> f32 {
        let mut peak = 0.0f32;
        for (x, (l, r)) in x.iter_mut().zip(i[0].iter().zip(i[1])) {
            *x = [audio(*l), audio(*r)];
            peak = peak.max(x[0].abs()).max(x[1].abs());
        }
        peak
    }
    /// Nothing to compress and no reduction left to let go of.
    fn still(&self) -> bool {
        self.det.still() && self.env.held == 0.0 && self.env.slow == 0.0 && self.env.out == 0.0
    }
    fn finish(&mut self, peaks: [f32; 2], frames: usize) {
        self.det.flush();
        self.env.flush();
        for (m, p) in self.meters.iter_mut().zip(peaks) {
            m.block(p, frames);
        }
    }
    fn reset(&mut self) {
        self.det.reset();
        self.env = Ballistics::default();
        self.meters.iter_mut().for_each(Meter::reset);
    }
    fn telemetry(&self, out: &mut [f32]) -> usize {
        write_meters(out, [self.env.out, self.meters[0].db(), self.meters[1].db()])
    }
}

pub fn write_meters<const N: usize>(out: &mut [f32], v: [f32; N]) -> usize {
    let n = out.len().min(N);
    out[..n].copy_from_slice(&v[..n]);
    n
}

/// Pick the signal the detector listens to.
#[inline(always)]
pub fn key_signal(i: &[&[f32]], s: usize, main: [f32; 2]) -> [f32; 2] {
    if i[4][s] > 0.5 {
        [audio(i[2][s]), audio(i[3][s])]
    } else {
        main
    }
}

pub struct Comp(Core);

impl Comp {
    pub fn new(sr: f32) -> Self {
        Self(Core::new(sr))
    }
}

/// The peak of a stereo block.
fn loudest(o: &[&mut [f32]]) -> f32 {
    o[0].iter().zip(&*o[1]).fold(0.0, |p, (l, r)| p.max(l.abs()).max(r.abs()))
}

impl Comp {
    /// Bits of all ports but the audio.
    const KNOBS: u32 = 0b111_1111_1111_0000;
}

impl Kernel for Comp {
    fn process_steady(&mut self, steady: u32, i: &[&[f32]], o: &mut [&mut [f32]]) {
        let n = o[0].len();
        if steady & Self::KNOBS != Self::KNOBS || n > BLOCK {
            return self.process(i, o);
        }
        let c = &mut self.0;
        let mut x = [[0.0; 2]; BLOCK];
        let peak = Core::listen(i, &mut x);
        let mut key = x;
        if i[4][0] > 0.5 {
            Core::listen(&i[2..4], &mut key);
        }
        let g = prewarp(&i[12][..1], 1.0 / c.sr, 5.0)[0];
        let mut level = [0.0; BLOCK];
        c.det.levels(&key[..n], g, i[12][0] > 20.0, i[13][0], &mut level);
        let threshold = lim(i[5][0], -120.0, 24.0);
        let slope = 1.0 - 1.0 / lim(i[6][0], 1.0, 1000.0);
        let width = lim(i[7][0], 0.0, 48.0);
        let (attack, release) = (time_coef(i[8][0], c.sr), time_coef(i[9][0], c.sr));
        let auto = lim(i[14][0], 0.0, 1.0);
        let mut db = level.map(|l| slope * knee(l - threshold, width));
        for db in &mut db[..n] {
            *db = c.env.run(*db, attack, release, auto, c.charge, c.drain);
        }
        let makeup = lim(i[10][0], -60.0, 60.0);
        let mix = lim(i[11][0], 0.0, 1.0);
        for s in 0..n {
            o[2][s] = db_to_gain(makeup - db[s]);
        }
        for s in 0..n {
            let amount = 1.0 + mix * (o[2][s] - 1.0);
            o[0][s] = x[s][0] * amount;
            o[1][s] = x[s][1] * amount;
        }
        c.finish([peak, loudest(o)], n);
    }
    fn process(&mut self, i: &[&[f32]], o: &mut [&mut [f32]]) {
        let c = &mut self.0;
        let n = o[0].len();
        let g = prewarp(i[12], 1.0 / c.sr, 5.0);
        let mut peaks = [0.0f32; 2];
        for s in 0..n {
            let x = [audio(i[0][s]), audio(i[1][s])];
            let level = c.det.level(key_signal(i, s, x), g[s], i[12][s] > 20.0, i[13][s]);
            let over = level - lim(i[5][s], -120.0, 24.0);
            let slope = 1.0 - 1.0 / lim(i[6][s], 1.0, 1000.0);
            let want = slope * knee(over, lim(i[7][s], 0.0, 48.0));
            let gr = c.env.run(
                want,
                time_coef(i[8][s], c.sr),
                time_coef(i[9][s], c.sr),
                lim(i[14][s], 0.0, 1.0),
                c.charge,
                c.drain,
            );
            let gain = db_to_gain(lim(i[10][s], -60.0, 60.0) - gr);
            let amount = 1.0 + lim(i[11][s], 0.0, 1.0) * (gain - 1.0);
            o[0][s] = x[0] * amount;
            o[1][s] = x[1] * amount;
            o[2][s] = gain;
            peaks[0] = peaks[0].max(x[0].abs()).max(x[1].abs());
            peaks[1] = peaks[1].max(o[0][s].abs()).max(o[1][s].abs());
        }
        c.finish(peaks, n);
    }
    fn reset(&mut self) {
        self.0.reset();
    }
    fn telemetry(&self, out: &mut [f32]) -> usize {
        self.0.telemetry(out)
    }
}

const GLUE_KNEE: f32 = 8.0;

pub struct Glue {
    c: Core,
    /// Previous sample per channel, for the antialiased output stage.
    x1: [f32; 2],
    linger: Linger,
}

impl Glue {
    pub fn new(sr: f32) -> Self {
        Self { c: Core::new(sr), x1: [0.0; 2], linger: Linger::default() }
    }

    /// With the mix at zero for long: pass the signal, reduce nothing.
    fn bypass(&mut self, i: &[&[f32]], o: &mut [&mut [f32]]) -> bool {
        let n = o[0].len();
        let sr = self.c.sr;
        let closed = i[11].iter().all(|m| *m <= 0.0);
        let (c, x1) = (&mut self.c, &mut self.x1);
        let forget = || {
            c.reset();
            *x1 = [0.0; 2];
        };
        if !self.linger.asleep(closed, n, sr, forget) {
            return false;
        }
        for (o, i) in o.iter_mut().zip(i) {
            o.iter_mut().zip(*i).for_each(|(o, i)| *o = audio(*i));
        }
        let peak = loudest(o);
        o[2].fill(1.0);
        self.c.finish([peak; 2], n);
        true
    }
}

impl Glue {
    /// Bits of all ports but the audio.
    const KNOBS: u32 = 0b11_1111_1111_0000;
}

impl Kernel for Glue {
    fn process_steady(&mut self, steady: u32, i: &[&[f32]], o: &mut [&mut [f32]]) {
        let n = o[0].len();
        if steady & Self::KNOBS != Self::KNOBS || n > BLOCK {
            return self.process(i, o);
        }
        if self.bypass(i, o) {
            return;
        }
        let c = &mut self.c;
        let makeup = lim(i[10][0], -60.0, 60.0);
        let mut x = [[0.0; 2]; BLOCK];
        let peak = Core::listen(i, &mut x);
        let external = i[4][0] > 0.5;
        if peak == 0.0 && !external && self.x1 == [0.0; 2] && c.still() {
            o[0].fill(0.0);
            o[1].fill(0.0);
            o[2].fill(db_to_gain(makeup));
            return c.finish([0.0; 2], n);
        }
        let mut key = x;
        if external {
            Core::listen(&i[2..4], &mut key);
        }
        let g = prewarp(&i[12][..1], 1.0 / c.sr, 5.0)[0];
        let mut level = [0.0; BLOCK];
        c.det.levels(&key[..n], g, i[12][0] > 20.0, 0.5, &mut level);

        // As in `process`, where it is explained.
        let ratio = lim(i[6][0], 1.0, 100.0);
        let (slope, speed, width) =
            if external { (1.0 - 1.0 / ratio, 1.0, GLUE_KNEE) } else { (ratio - 1.0, 1.0 / ratio, GLUE_KNEE / ratio) };
        let threshold = lim(i[5][0], -120.0, 24.0);
        let (attack, release) = (time_coef(i[7][0], c.sr) * speed, time_coef(i[8][0], c.sr));
        let auto = lim(i[9][0], 0.0, 1.0);
        for level in &mut level[..n] {
            let seen = if external { *level } else { *level - c.env.out };
            let want = (slope * knee(seen - threshold, width)).min(120.0);
            *level = c.env.run(want, attack, release, auto, c.charge, c.drain);
        }
        for (gain, gr) in o[2].iter_mut().zip(&level) {
            *gain = db_to_gain(makeup - gr);
        }
        let color = lim(i[13][0], 0.0, 1.0);
        let mix = lim(i[11][0], 0.0, 1.0);
        for l in 0..2 {
            // One longer: starts with the last sample of the block before.
            let mut v = [0.0; BLOCK + 1];
            v[0] = self.x1[l];
            for s in 0..n {
                v[s + 1] = x[s][l] * o[2][s];
            }
            self.x1[l] = v[n];
            let mut root = [0.0; BLOCK + 1];
            for (r, v) in root.iter_mut().zip(&v) {
                let a = v * color;
                *r = (1.0 + a * a).sqrt();
            }
            for s in 0..n {
                let sum = v[s + 1] + v[s];
                let wet = v[s + 1] + sum / (root[s + 1] + root[s]) - 0.5 * sum;
                o[l][s] = x[s][l] + mix * (wet - x[s][l]);
            }
        }
        self.c.finish([peak, loudest(o)], n);
    }
    fn process(&mut self, i: &[&[f32]], o: &mut [&mut [f32]]) {
        if self.bypass(i, o) {
            return;
        }
        let c = &mut self.c;
        let n = o[0].len();
        let g = prewarp(i[12], 1.0 / c.sr, 5.0);
        let mut peaks = [0.0f32; 2];
        for s in 0..n {
            let x = [audio(i[0][s]), audio(i[1][s])];
            let level = c.det.level(key_signal(i, s, x), g[s], i[12][s] > 20.0, 0.5);
            let ratio = lim(i[6][s], 1.0, 100.0);
            // Feedback: judge the level after the gain already applied. The
            // loop multiplies the envelope's speed by the ratio, so divide
            // the attack by it. An external key never hears the gain, so it
            // gets the equivalent feed-forward curve.
            let external = i[4][s] > 0.5;
            let (seen, slope, speed) = if external {
                (level, 1.0 - 1.0 / ratio, 1.0)
            } else {
                (level - c.env.out, ratio - 1.0, 1.0 / ratio)
            };
            let width = if external { GLUE_KNEE } else { GLUE_KNEE / ratio };
            let want = (slope * knee(seen - lim(i[5][s], -120.0, 24.0), width)).min(120.0);
            let gr = c.env.run(
                want,
                time_coef(i[7][s], c.sr) * speed,
                time_coef(i[8][s], c.sr),
                lim(i[9][s], 0.0, 1.0),
                c.charge,
                c.drain,
            );
            let gain = db_to_gain(lim(i[10][s], -60.0, 60.0) - gr);
            let color = lim(i[13][s], 0.0, 1.0);
            let mix = lim(i[11][s], 0.0, 1.0);
            for l in 0..2 {
                // Only the distortion is delayed by the antialiasing, so the
                // signal itself passes untouched.
                let v = x[l] * gain;
                let (a, b) = (v * color, self.x1[l] * color);
                let shaped = (v + self.x1[l]) / ((1.0 + a * a).sqrt() + (1.0 + b * b).sqrt());
                let wet = v + shaped - 0.5 * (v + self.x1[l]);
                self.x1[l] = v;
                o[l][s] = x[l] + mix * (wet - x[l]);
            }
            o[2][s] = gain;
            peaks[0] = peaks[0].max(x[0].abs()).max(x[1].abs());
            peaks[1] = peaks[1].max(o[0][s].abs()).max(o[1][s].abs());
        }
        c.finish(peaks, n);
    }
    fn reset(&mut self) {
        self.c.reset();
        self.x1 = [0.0; 2];
        self.linger = Linger::default();
    }
    fn telemetry(&self, out: &mut [f32]) -> usize {
        self.c.telemetry(out)
    }
}
