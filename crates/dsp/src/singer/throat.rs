//! The `throat` kernel: tongue, jaw, lips and nose as inputs. Whatever goes
//! in comes out as if a mouth had said it.

use crate::kernel::{BLOCK, Kernel, KernelDef, port};
use crate::math::{clean, db_to_gain, exp2, log2, note_to_hz, smooth_coef};

use super::kernel::{MOST, Ramp};
use super::mouth;
use super::tract::{Rate, Shape, Tract, ring_db};

pub const DEF: KernelDef = KernelDef {
    kind: "throat",
    title: "Throat",
    group: "voice",
    doc: "A mouth with its parts as inputs: jaw, tongue and lips set the first three resonances of a complete vocal tract. Made for \
          `cords`, and just as happy with a saw, a guitar or a drum loop. Wire `open` and `note` from the cords for a throat that \
          breathes with them and opens up for high notes.",
    inputs: &[
        port("in", 0.0, -1.0, 1.0, "what the throat shapes: vocal cords, or anything"),
        port("open", 0.0, 0.0, 1.0, "how far the cords are open right now, from `cords`"),
        port("note", 0.0, 0.0, 96.0, "sung note: the jaw opens far enough for it; 0 leaves the jaw alone"),
        port("jaw", 0.5, 0.0, 1.0, "shut to wide open: first resonance, 250 Hz to 1 kHz"),
        port("tongue", 0.66, 0.0, 1.0, "back to front: second resonance, 600 Hz to 2.4 kHz"),
        port("lips", 0.64, 0.0, 1.0, "pursed to spread: third resonance, 1.6 to 3.2 kHz"),
        port("nose", 0.0, 0.0, 1.0, "how much sound goes through the nose"),
        port("shut", 0.0, 0.0, 1.0, "1 closes the mouth: only a hum gets out"),
        port("consonants", 0.0, -1.0, 1.0, "hiss from the front of the mouth, from `words`"),
        port("size", -0.5, -1.0, 1.0, "−1 giant, −0.5 man, 0.5 woman, 1 child"),
        port("ring", 0.3, 0.0, 1.0, "gathers the third to fifth resonance so the voice carries over a band"),
        port("bright", 0.0, -1.0, 1.0, "tilt of the highs"),
        port("focus", 0.0, 0.0, 1.0, "joins the second and third resonance to one that whistles: overtone singing"),
    ],
    outputs: &["out"],
    telemetry: "0–4 F1–F5 in Hz, 5 jaw, 6 tongue, 7 lips, 8 nose, 9 shut, 10 loudness of the last moments",
    make: |c, _| Box::new(Throat::new(c.sample_rate)),
};

mod inp {
    pub const IN: usize = 0;
    pub const OPEN: usize = 1;
    pub const NOTE: usize = 2;
    pub const JAW: usize = 3;
    pub const TONGUE: usize = 4;
    pub const LIPS: usize = 5;
    pub const NOSE: usize = 6;
    pub const SHUT: usize = 7;
    pub const HISS: usize = 8;
    pub const SIZE: usize = 9;
    pub const RING: usize = 10;
    pub const BRIGHT: usize = 11;
    pub const FOCUS: usize = 12;
    pub const COUNT: usize = 13;
}

struct Throat {
    host_sr: f32,
    /// Host samples and internal samples per control step.
    every: usize,
    inner: usize,
    down: Rate,
    up: Rate,
    /// What came in since the last step, and what is ready to go out.
    heard: [[f32; MOST]; 2],
    ready: [f32; MOST],
    used: usize,
    tract: Tract,
    size: f32,
    low: [f32; 2],
    low_k: f32,
    shut: Ramp,
    shelf: f32,
    shelf_k: f32,
    shelf_gain: Ramp,
    dc: [f32; 2],
    dc_k: f32,
    /// How far the cords opened lately.
    widest: f32,
    forget: f32,
    quiet: usize,
    steps: usize,
    fresh: bool,
    /// For pictures: resonances, mouth, and how loud it was lately.
    seen: [f32; 11],
}

impl Throat {
    fn new(sample_rate: f32) -> Self {
        let host_sr = sample_rate.clamp(8000.0, 384_000.0);
        let every = 4 * ((host_sr / 24_000.0).round() as usize).max(1);
        let up = Rate::new(host_sr);
        let inner = every * up.per4 / 4;
        let sr = inner as f32 * host_sr / every as f32;
        let hz = |f: f32| smooth_coef(1.0 / (std::f32::consts::TAU * f), sr);
        Self {
            host_sr,
            every,
            inner,
            down: up.back(),
            up,
            heard: [[0.0; MOST]; 2],
            ready: [0.0; MOST],
            used: 0,
            tract: Tract::new(sr),
            size: mouth::MAN,
            low: [0.0; 2],
            low_k: hz(330.0),
            shut: Ramp::default(),
            shelf: 0.0,
            shelf_k: hz(3200.0),
            shelf_gain: Ramp::default(),
            dc: [0.0; 2],
            dc_k: 1.0 - hz(45.0),
            widest: 0.0,
            forget: 1.0 - smooth_coef(0.03, host_sr),
            quiet: 0,
            steps: 0,
            fresh: true,
            seen: [0.0; 11],
        }
    }

    /// Take on the mouth of this moment, then run a step of sound through it.
    fn step(&mut self, c: [f32; inp::COUNT]) {
        let n = self.inner as f32;
        // Nobody changes size at once; the tube would ring.
        let k = if self.fresh { 1.0 } else { smooth_coef(0.04, self.host_sr / self.every as f32) };
        self.size += k * (c[inp::SIZE].clamp(-1.5, 1.6) - self.size);
        let shape = self.shape(&c);
        self.tract.set(&shape, n);
        self.shut.to(c[inp::SHUT].clamp(0.0, 1.0), n);
        self.shelf_gain.to(db_to_gain(3.0 + 9.0 * c[inp::BRIGHT].clamp(-2.0, 2.0)) - 1.0, n);
        let f = shape.freq;
        self.seen = [f[0], f[1], f[2], f[3], f[4], c[3], c[4], c[5], c[6], c[7], self.seen[10]];
        self.steps += 1;
        if self.steps.is_multiple_of(64) {
            self.tract.check();
        }
        self.sound();
    }

    fn shape(&self, c: &[f32; inp::COUNT]) -> Shape {
        let g = self.size - mouth::MAN;
        let place = |k: usize| c[k].clamp(-0.1, 1.15);
        let want = mouth::formants([place(inp::JAW), place(inp::TONGUE), place(inp::LIPS)], self.size);
        let above = |x: f32, floor: f32, width: f32| {
            let d = ((x - floor) / width).clamp(-60.0, 60.0);
            floor + width * log2(1.0 + exp2(d))
        };
        // High voices open the mouth so that the first resonance stays above
        // the sung pitch.
        let floor = if c[inp::NOTE] > 1.0 { log2(note_to_hz(c[inp::NOTE].min(127.0))) } else { 6.6 };
        let f1 = above(want[0], floor, 0.10);
        let f2 = above(want[1], f1 + 0.42, 0.08);
        let focus = c[inp::FOCUS].clamp(0.0, 1.0);
        let f3 = above(want[2], f2 + 0.18, 0.05);
        let f3 = exp2(f3 + focus * (f2 + 0.09 - f3));
        let (f1, f2) = (exp2(f1), exp2(f2));

        let size = exp2(mouth::SIZE_OCTAVES * g);
        let ring = 0.75 * c[inp::RING].clamp(0.0, 1.0);
        let center = 2850.0 * exp2(0.17 * g);
        let fourth = (3400.0 * size).max(f3 + 350.0);
        let fifth = (4350.0 * size).max(fourth + 500.0);
        let third = f3 + ring * (1.0 - focus) * 0.5 * (center - 260.0 - f3).max(0.0);
        let f4 = (fourth + ring * (center + 180.0 - fourth)).max(third + 250.0);
        let f5 = fifth + ring * 0.8 * (center + 700.0 - fifth);

        let nose = c[inp::NOSE].clamp(0.0, 1.0);
        let wide = 1.0 + 0.12 * g;
        let bw = [
            52.0 + 0.045 * f1,
            (62.0 + 0.022 * f2) * (1.0 - 0.8 * focus) + 90.0 * nose * nose,
            (50.0 + 0.040 * f3) * (1.0 - 0.7 * focus) + 80.0 * nose * nose,
            190.0,
            260.0,
        ];
        // The closed mouth swallows a band that depends on where the tongue
        // closes it: low for m, higher for n, highest for ng.
        let trap = (900.0 * exp2(2.05 * log2(f2 / (1100.0 * size)))).clamp(500.0, 3600.0) * size;
        let deep = ((nose - 0.35) / 0.6).clamp(0.0, 1.0);
        Shape {
            freq: [f1, f2, third, f4, f5],
            bw: bw.map(|b| b * wide),
            size,
            nasal: nose,
            zero: [trap, 0.85 * deep],
            ring: [center, ring_db(c[inp::RING].clamp(0.0, 1.0), 0.5, f2 / size)],
            noise: [[2000.0, 500.0, 0.0]; 2],
            flat: 0.0,
        }
    }

    fn sound(&mut self) {
        let mut x = [0.0; MOST];
        self.down.convert(&self.heard[0][..self.every], &mut x[..self.inner]);
        if x[..self.inner].iter().any(|v| v.abs() > 1e-7) {
            self.quiet = 0;
        } else {
            self.quiet += self.every;
        }
        // Once the mouth has rung out there is nothing to compute.
        if self.quiet as f32 > 0.1 * self.host_sr {
            if !self.fresh {
                self.tract.clear();
                (self.low, self.dc, self.shelf) = ([0.0; 2], [0.0; 2], 0.0);
                self.fresh = true;
            }
            self.up.convert(&[0.0; MOST][..self.inner], &mut self.ready[..self.every]);
            return;
        }
        self.fresh = false;
        for i in 0..self.inner {
            let v = x[i];
            self.low[0] += self.low_k * (v - self.low[0]);
            self.low[1] += self.low_k * (self.low[0] - self.low[1]);
            let v = v + self.shut.next() * (self.low[1] - v);
            let open = self.heard[1][i * self.every / self.inner];
            let y = self.tract.voice(v, open);
            self.shelf += self.shelf_k * (y - self.shelf);
            let y = y + (y - self.shelf) * self.shelf_gain.next();
            let hp = y - self.dc[0] + self.dc_k * self.dc[1];
            self.dc = [y, clean(hp)];
            x[i] = self.dc[1];
        }
        self.up.convert(&x[..self.inner], &mut self.ready[..self.every]);
    }
}

impl Kernel for Throat {
    fn process(&mut self, inputs: &[&[f32]], outputs: &mut [&mut [f32]]) {
        let [out] = outputs else {
            return;
        };
        debug_assert!(out.len() <= BLOCK);
        let read = |k: usize, i: usize| {
            let p = &DEF.inputs[k];
            let v = inputs.get(k).map_or(p.default, |x| x[i]);
            if v.is_finite() { v } else { p.default }
        };
        for i in 0..out.len() {
            let open = read(inp::OPEN, i).clamp(0.0, 1.0);
            self.heard[0][self.used] = read(inp::IN, i).clamp(-20.0, 20.0);
            self.heard[1][self.used] = open;
            // Buzzing consonants: their noise comes in puffs, too. Cords that
            // stand still, or none at all, let it through.
            self.widest = open.max(self.widest * self.forget);
            let hiss = read(inp::HISS, i) * (1.0 - 0.75 * (self.widest - open));
            out[i] = self.ready[self.used] + hiss;
            self.used += 1;
            if self.used == self.every {
                self.used = 0;
                self.step(std::array::from_fn(|k| read(k, i)));
            }
        }
        let peak = out.iter().fold(0.0f32, |m, v| m.max(v.abs()));
        let fallen = self.seen[10] * exp2(-(out.len() as f32) / (0.015 * self.host_sr));
        self.seen[10] = if fallen > 1e-6 { peak.max(fallen) } else { peak };
    }

    fn reset(&mut self) {
        *self = Self::new(self.host_sr);
    }

    fn telemetry(&self, out: &mut [f32]) -> usize {
        let n = self.seen.len().min(out.len());
        out[..n].copy_from_slice(&self.seen[..n]);
        n
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tells_how_loud_it_is() {
        let mut t = Throat::new(48_000.0);
        let mut told = |sound: bool| {
            let x: [f32; BLOCK] = std::array::from_fn(|i| if sound { i as f32 / BLOCK as f32 - 0.5 } else { 0.0 });
            let mut peak = 0.0f32;
            for _ in 0..48_000 / 4 / BLOCK {
                let mut out = [0.0; BLOCK];
                t.process(&[&x[..]], &mut [&mut out[..]]);
                peak = out.iter().fold(peak, |m, v| m.max(v.abs()));
            }
            let mut v = [0.0; 16];
            assert_eq!(t.telemetry(&mut v), 11);
            (v[10], peak)
        };
        assert_eq!(told(false).0, 0.0);
        let (loud, peak) = told(true);
        assert!(loud > 0.05 && loud <= peak, "{loud} {peak}");
        assert!(told(false).0 < 1e-3, "falls silent with the voice");
    }
}
