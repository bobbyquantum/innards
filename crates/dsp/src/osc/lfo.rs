//! Low-frequency oscillator.

use super::util::{Edge, bi, fin, hash, lane_seed};
use crate::kernel::{BLOCK, Batch, Job, Kernel, KernelDef, MakeCtx, port};
use crate::math::{hermite, sin2pi};
use crate::simd::{F4, turn};

pub const DEF: KernelDef = KernelDef {
    kind: "lfo",
    title: "LFO",
    group: "modulation",
    doc: "Slow movement in many shapes. Runs at `hz`, or locked to the song: wire the transport to `beats` and set `cycle` to a length in beats. Locked random shapes repeat identically every time the song plays.",
    inputs: &[
        port("hz", 1.0, 0.01, 30.0, "speed when `cycle` is 0"),
        port("beats", 0.0, 0.0, 1024.0, "song position, for locked use"),
        port(
            "cycle",
            0.0,
            0.0,
            16.0,
            "length of a cycle in beats; 0 runs freely at hz",
        ),
        port(
            "shape",
            0.0,
            0.0,
            6.0,
            "0 sine, 1 triangle, 2 rising, 3 square, 4 falling, 5 random steps, 6 random curve; blends in between",
        ),
        port("phase", 0.0, 0.0, 1.0, "starting point in the cycle"),
        port(
            "trig",
            0.0,
            0.0,
            1.0,
            "restarts the cycle (when free) and the fade-in",
        ),
        port("fade", 0.0, 0.0, 5.0, "seconds to fade in after a trigger"),
        port("smooth", 0.001, 0.0, 0.5, "rounds off corners, seconds"),
    ],
    outputs: &["out", "unipolar", "phase"],
    telemetry: "phase (0..1), value (−1..1)",
    make: |c, _| Box::new(Lfo::new(c)),
};

struct Lfo {
    sr: f32,
    seed: u64,
    p: f64,
    cycle: i64,
    fade: f32,
    y: f32,
    fresh: bool,
    edge: Edge,
    shown: [f32; 2],
    /// Smoothing time and its coefficient.
    smooth: (f32, f32),
}

impl Lfo {
    fn new(c: &MakeCtx) -> Self {
        Self {
            sr: c.sample_rate,
            seed: lane_seed(c),
            p: 0.0,
            cycle: 0,
            fade: 0.0,
            y: 0.0,
            fresh: true,
            edge: Edge::default(),
            shown: [0.0; 2],
            smooth: (0.0, 1.0),
        }
    }

    fn shape(&self, kind: u32, p: f32, cycle: i64) -> f32 {
        match kind {
            0 => sin2pi(p),
            1 => {
                let t = p + 0.25;
                1.0 - 4.0 * (t - t.floor() - 0.5).abs()
            }
            2 => 2.0 * p - 1.0,
            3 => {
                if p < 0.5 {
                    1.0
                } else {
                    -1.0
                }
            }
            4 => 1.0 - 2.0 * p,
            5 => hash(self.seed, cycle),
            _ => {
                let at = |k: i64| hash(self.seed, cycle + k);
                hermite(at(-1), at(0), at(1), at(2), p).clamp(-1.0, 1.0)
            }
        }
    }
}

/// Ports that have to stand still for the short way: all but the speed and
/// the song position.
const SETTINGS: u32 = 0b1111_1100;

/// One block of the wave before smoothing.
struct Wave {
    p: [f32; BLOCK],
    v: [f32; BLOCK],
}

impl Lfo {
    /// The usual case, a block without a trigger in which nobody turns a
    /// knob. Returns false, with nothing done, if it's another.
    fn wave(&mut self, steady: u32, inp: &[&[f32]], w: &mut Wave) -> bool {
        let time = fin(inp[7][0], 0.0, 100.0);
        if steady & SETTINGS != SETTINGS || self.fresh || time != self.smooth.0 || { self.edge }.rise(inp[5][0]) {
            return false;
        }
        self.edge.rise(inp[5][0]);
        let n = inp[0].len().min(BLOCK);
        let length = fin(inp[2][0], 0.0, 1e6);
        let phase = bi(inp[4][0], 1e4) as f64;
        let mut turns = [0.0f64; BLOCK];
        // The free phase runs on even while the song leads.
        for (t, hz) in turns[..n].iter_mut().zip(inp[0]) {
            *t = self.cycle as f64 + self.p + phase;
            self.p += (bi(*hz, self.sr) / self.sr) as f64;
            if !(0.0..1.0).contains(&self.p) {
                let w = self.p.floor();
                self.p -= w;
                self.cycle += w as i64;
            }
        }
        if length > 0.0 {
            for (t, beats) in turns[..n].iter_mut().zip(inp[1]) {
                *t = bi(*beats, 1e7) as f64 / length as f64 + phase;
            }
        }
        let mut cycle = [0i64; BLOCK];
        for k in 0..n {
            let whole = turns[k].floor();
            w.p[k] = (turns[k] - whole) as f32;
            cycle[k] = whole as i64;
        }
        let s = fin(inp[3][0], 0.0, 6.0);
        let kind = s as u32;
        self.shapes(kind, &w.p[..n], &cycle, &mut w.v);
        let t = s - kind as f32;
        if t > 0.0 {
            let mut next = [0.0; BLOCK];
            self.shapes(kind + 1, &w.p[..n], &cycle, &mut next);
            for (v, x) in w.v.iter_mut().zip(next) {
                *v += (x - *v) * t;
            }
        }
        true
    }

    /// [`Self::shape`] for a block.
    fn shapes(&self, kind: u32, p: &[f32], cycle: &[i64; BLOCK], v: &mut [f32; BLOCK]) {
        match kind {
            0 => v.iter_mut().zip(p).for_each(|(v, p)| *v = sin2pi(*p)),
            1..=4 => v.iter_mut().zip(p).for_each(|(v, p)| *v = self.shape(kind, *p, 0)),
            _ => {
                // Random numbers belong to cycles, which are long.
                let mut at = 0;
                while at < p.len() {
                    let c = cycle[at];
                    let end = at + cycle[at..p.len()].iter().take_while(|x| **x == c).count();
                    let h = |k: i64| hash(self.seed, c + k);
                    if kind == 5 {
                        v[at..end].fill(h(0));
                    } else {
                        let h = [h(-1), h(0), h(1), h(2)];
                        for (v, p) in v[at..end].iter_mut().zip(&p[at..end]) {
                            *v = hermite(h[0], h[1], h[2], h[3], *p).clamp(-1.0, 1.0);
                        }
                    }
                    at = end;
                }
            }
        }
    }

    /// Fade in and hand out, once `w.v` has been smoothed.
    fn finish(&mut self, w: &Wave, fade: f32, out: &mut [&mut [f32]]) {
        let n = out[0].len();
        self.y = w.v[n - 1];
        if self.fade == 1.0 {
            out[0].copy_from_slice(&w.v[..n]);
        } else {
            let step = 1.0 / (fin(fade, 0.0, 1000.0) * self.sr).max(1.0);
            for (o, y) in out[0].iter_mut().zip(&w.v) {
                self.fade = (self.fade + step).min(1.0);
                *o = y * self.fade * self.fade * (3.0 - 2.0 * self.fade);
            }
        }
        for i in 0..n {
            out[1][i] = 0.5 + 0.5 * out[0][i];
        }
        out[2].copy_from_slice(&w.p[..n]);
        self.shown = [w.p[n - 1], out[0][n - 1]];
    }

    fn batch(jobs: &mut [Job]) {
        for jobs in jobs.chunks_mut(4) {
            let mut waves = [const { Wave { p: [0.0; BLOCK], v: [0.0; BLOCK] } }; 4];
            let (mut ready, mut y, mut k) = ([false; 4], [0.0; 4], [0.0; 4]);
            let n = jobs[0].outputs[0].len();
            for (l, j) in jobs.iter_mut().enumerate() {
                let (steady, inputs) = (j.steady, j.inputs);
                if let Some(o) = j.get::<Self>() {
                    ready[l] = o.wave(steady, &inputs, &mut waves[l]);
                    (y[l], k[l]) = (o.y, o.smooth.1);
                }
            }
            let (mut y, k) = (F4::new(y), F4::new(k));
            let [a, b, c, d] = &mut waves;
            for at in (0..n).step_by(4) {
                let mut v = turn([F4::load(&a.v[at..]), F4::load(&b.v[at..]), F4::load(&c.v[at..]), F4::load(&d.v[at..])]);
                for v in &mut v[..(n - at).min(4)] {
                    y += (*v - y) * k;
                    *v = y;
                }
                let v = turn(v);
                v[0].store(&mut a.v[at..]);
                v[1].store(&mut b.v[at..]);
                v[2].store(&mut c.v[at..]);
                v[3].store(&mut d.v[at..]);
            }
            for (l, j) in jobs.iter_mut().enumerate() {
                if !ready[l] {
                    j.alone(8, 3);
                    continue;
                }
                let Job { kernel, inputs, outputs, .. } = j;
                if let Some(o) = kernel.as_any_mut().and_then(|k| k.downcast_mut::<Self>()) {
                    o.finish(&waves[l], inputs[6][0], &mut outputs[..3]);
                }
            }
        }
    }
}

impl Kernel for Lfo {
    fn process_steady(&mut self, steady: u32, inp: &[&[f32]], out: &mut [&mut [f32]]) {
        let mut w = Wave { p: [0.0; BLOCK], v: [0.0; BLOCK] };
        if !self.wave(steady, inp, &mut w) {
            return self.process(inp, out);
        }
        let (mut y, k) = (self.y, self.smooth.1);
        for v in &mut w.v[..out[0].len()] {
            y += (*v - y) * k;
            *v = y;
        }
        self.finish(&w, inp[6][0], out);
    }
    fn batch(&self) -> Option<Batch> {
        Some(Self::batch)
    }
    fn as_any_mut(&mut self) -> Option<&mut dyn std::any::Any> {
        Some(self)
    }
    fn process(&mut self, inp: &[&[f32]], out: &mut [&mut [f32]]) {
        for i in 0..out[0].len() {
            let trig = self.edge.rise(inp[5][i]);
            let length = fin(inp[2][i], 0.0, 1e6);
            if trig {
                self.fade = 0.0;
            }
            let phase = bi(inp[4][i], 1e4) as f64;
            let turns = if length > 0.0 {
                bi(inp[1][i], 1e7) as f64 / length as f64 + phase
            } else {
                if trig {
                    self.p = 0.0;
                    self.cycle += 1;
                }
                self.cycle as f64 + self.p + phase
            };
            let whole = turns.floor();
            let (p, cycle) = ((turns - whole) as f32, whole as i64);
            let s = fin(inp[3][i], 0.0, 6.0);
            let k = s as u32;
            let mut v = self.shape(k, p, cycle);
            let t = s - k as f32;
            if t > 0.0 {
                v += (self.shape(k + 1, p, cycle) - v) * t;
            }
            let time = fin(inp[7][i], 0.0, 100.0);
            if time != self.smooth.0 {
                let k = if time > 0.0 {
                    1.0 - (-2.0 / (time * self.sr)).exp()
                } else {
                    1.0
                };
                self.smooth = (time, k);
            }
            let k = if self.fresh || trig && length == 0.0 {
                1.0
            } else {
                self.smooth.1
            };
            self.fresh = false;
            self.y += (v - self.y) * k;
            let fade = fin(inp[6][i], 0.0, 1000.0);
            self.fade = (self.fade + 1.0 / (fade * self.sr).max(1.0)).min(1.0);
            let y = self.y * self.fade * self.fade * (3.0 - 2.0 * self.fade);
            out[0][i] = y;
            out[1][i] = 0.5 + 0.5 * y;
            out[2][i] = p;
            self.shown = [p, y];
            self.p += (bi(inp[0][i], self.sr) / self.sr) as f64;
            let w = self.p.floor();
            self.p -= w;
            self.cycle += w as i64;
        }
    }
    fn reset(&mut self) {
        self.p = 0.0;
        self.cycle = 0;
        self.fade = 0.0;
        self.fresh = true;
        self.edge = Edge::default();
    }
    fn telemetry(&self, out: &mut [f32]) -> usize {
        let n = out.len().min(2);
        out[..n].copy_from_slice(&self.shown[..n]);
        n
    }
}

#[cfg(test)]
mod tests {
    use crate::osc::measure::*;
    use crate::testkit::*;
    use crate::{Config, SamplePool};
    const SR: f32 = 48_000.0;

    fn lfo(inputs: &[(&str, &[f32])], n: usize) -> Vec<Vec<f32>> {
        let mut k = make("lfo", &Config::default(), SR, &SamplePool::default());
        run("lfo", k.as_mut(), inputs, n)
    }

    #[test]
    fn free_and_locked_rates() {
        let o = lfo(&[("hz", &[4.0])], 96_000);
        assert!((tone(&o[0], 4.0, SR) - 1.0).abs() < 0.01);
        // 120 bpm, a cycle every half beat: 4 Hz again, and phase-locked.
        let beats: Vec<f32> = (0..96_000).map(|i| i as f32 / 24_000.0).collect();
        let l = lfo(
            &[("beats", &beats), ("cycle", &[0.5]), ("smooth", &[0.0])],
            96_000,
        );
        assert!((tone(&l[0], 4.0, SR) - 1.0).abs() < 0.01);
        assert!(l[2][12_000] < 1e-3 || l[2][12_000] > 0.999);
    }

    #[test]
    fn shapes_fade_and_repeat() {
        for s in [0.0, 1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 4.5] {
            let o = lfo(&[("shape", &[s]), ("hz", &[5.0])], 192_000);
            let (lo, hi) = o[0]
                .iter()
                .fold((9.0f32, -9.0f32), |(a, b), v| (a.min(*v), b.max(*v)));
            println!("shape {s}: {lo:.2}..{hi:.2}");
            assert!(hi <= 1.001 && lo >= -1.001 && hi - lo > 0.8);
        }
        // Random curve has no jumps; locked random is a function of position.
        let o = lfo(&[("shape", &[6.0]), ("hz", &[5.0])], 96_000);
        assert!(max_step(&o[0]) < 0.001);
        let beats: Vec<f32> = (0..9600).map(|i| 8.0 + i as f32 / 24_000.0).collect();
        let a = lfo(
            &[("beats", &beats), ("cycle", &[0.1]), ("shape", &[5.0])],
            9600,
        );
        let b = lfo(
            &[("beats", &beats), ("cycle", &[0.1]), ("shape", &[5.0])],
            9600,
        );
        assert_eq!(a[0], b[0]);
        let o = lfo(
            &[("shape", &[3.0]), ("hz", &[50.0]), ("fade", &[1.0])],
            48_000,
        );
        assert!(peak(&o[0][..4800]) < 0.05 && peak(&o[0][43_000..]) > 0.95);
    }
}
