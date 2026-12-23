//! Tape-style flanger that can sweep through zero.

use super::parts::*;
use crate::kernel::{Config, MakeCtx};
use crate::math::{exp2, sin2pi, tanh};

effect! { Flanger, "flanger", "Flanger", "time",
    "Jet-plane comb filter. `through zero` delays the dry signal too, so the sweep passes the point where both line up, as with two tape machines. Negative feedback sounds hollow. `mod` moves the sweep from outside.",
    "wet delay left (ms), wet delay right (ms), dry delay (ms)";
    RATE = "rate", 0.18, 0.0, 10.0, "Hz; 0 stops the built-in LFO";
    DEPTH = "depth", 0.8, 0.0, 1.0, "sweep range, up to two octaves each way";
    DELAY = "delay", 1.6, 0.1, 10.0, "centre of the sweep in milliseconds";
    FEEDBACK = "feedback", 0.55, -0.97, 0.97, "resonance; negative inverts it";
    THROUGH = "through zero", 0.0, 0.0, 1.0, "how far the dry signal is delayed towards the sweep centre";
    SPREAD = "spread", 0.25, 0.0, 1.0, "LFO offset between left and right; 1 is opposite";
    MOD = "mod", 0.0, -1.0, 1.0, "external sweep, added to the LFO";
    TONE = "tone", 12_000.0, 1000.0, 20_000.0, "high cut of the wet signal in Hz";
    MIX = "mix", 0.5, 0.0, 1.0, "0.5 gives the deepest notches, 1 is vibrato";
}

struct Flanger {
    sr: f32,
    rings: [Ring; 2],
    /// The dry signal has no feedback in it, so it needs its own memory.
    dry: [Ring; 2],
    phase: f32,
    /// LFO left and right, centre delay in samples.
    sweep: Ramp<3>,
    centre: f32,
    /// Smoothed external modulation (1 ms: fast, but without steps).
    moved: f32,
    fast: f32,
    /// Sweep positions in samples, for display.
    shown: [f32; 3],
    tone: Svf,
    dc: Svf,
    back: Frame,
}

impl Fx<N> for Flanger {
    const RAW: &'static [usize] = &[MOD];

    fn new(c: &MakeCtx, _: &Config) -> Self {
        let sr = c.sample_rate;
        let ring = || Ring::seconds(0.045, sr);
        let mut dc = Svf::default();
        dc.set(25.0, BUTTERWORTH, sr);
        Self {
            sr,
            rings: [ring(), ring()],
            dry: [ring(), ring()],
            phase: 0.0,
            sweep: Ramp::new(),
            centre: -1.0,
            moved: 0.0,
            fast: crate::math::smooth_coef(0.001, sr),
            shown: [0.0; 3],
            tone: Svf::default(),
            dc,
            back: [0.0; 2],
        }
    }

    fn update(&mut self, c: &Ctl<N>) {
        let t = c.target(DELAY) * 0.001 * self.sr;
        let k = period_coef(0.06, self.sr);
        self.centre = if self.centre < 0.0 { t } else { self.centre + (t - self.centre) * k };
        self.phase = (self.phase + c.v[RATE] * PERIOD as f32 / self.sr).fract();
        let opposite = self.phase + 0.5 * c.v[SPREAD];
        self.sweep.aim(&[sin2pi(self.phase), sin2pi(opposite), self.centre]);
        self.tone.set(c.v[TONE], BUTTERWORTH, self.sr);
    }

    fn run(&mut self, c: &mut Ctl<N>, x: &[Frame], y: &mut [Frame]) {
        for (x, y) in x.iter().zip(y) {
            c.tick();
            self.sweep.tick();
            let centre = self.sweep.v[2];
            self.moved += (c.v[MOD] - self.moved) * self.fast;
            let fb = c.v[FEEDBACK];
            for i in 0..2 {
                // Limits the resonance to about +6 dBFS.
                let back = 2.0 * tanh(fb * self.back[i] * 0.5);
                self.rings[i].push(x[i] + back);
                self.dry[i].push(x[i]);
            }
            let mut wet = [0.0; 2];
            for i in 0..2 {
                let sweep = (self.sweep.v[i] * c.v[DEPTH] + self.moved).clamp(-1.0, 1.0);
                let d = centre * exp2(2.0 * sweep);
                self.shown[i] = d;
                wet[i] = self.rings[i].read(d as f64);
            }
            let aligned = (centre * c.v[THROUGH]) as f64;
            self.shown[2] = aligned as f32;
            let dry = [self.dry[0].read(aligned), self.dry[1].read(aligned)];
            self.back = self.dc.high(wet);
            let wet = self.tone.low(wet);
            // The comb loses level, resonance adds some: even both out.
            let m = c.v[MIX];
            let trim = 1.0 + 1.2 * m * (1.0 - m) - 0.35 * fb.abs() * m;
            *y = lerp(dry, wet, m).map(|v| v * trim);
        }
    }

    fn reset(&mut self) {
        self.rings.iter_mut().chain(&mut self.dry).for_each(Ring::clear);
        self.phase = 0.0;
        self.sweep = Ramp::new();
        self.centre = -1.0;
        self.moved = 0.0;
        self.tone.clear();
        self.back = [0.0; 2];
        self.dc.clear();
    }

    fn telemetry(&self, out: &mut [f32]) -> usize {
        fill(out, &self.shown.map(|d| d * 1000.0 / self.sr))
    }
}
