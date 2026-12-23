//! Multi-voice chorus in the manner of bucket-brigade pedals and racks.

use super::parts::*;
use crate::kernel::{Config, MakeCtx};
use crate::math::{sin2pi, tanh};

effect! { Chorus, "chorus", "Chorus", "time",
    "Lush chorus: up to 8 drifting copies through a warm bucket-brigade style line, spread over the stereo field. Few voices sound like a pedal, many like a choir.",
    "delay of each voice in ms (8 values)";
    RATE = "rate", 0.45, 0.01, 10.0, "Hz";
    DEPTH = "depth", 0.45, 0.0, 1.0, "how far the copies are detuned";
    DELAY = "delay", 9.0, 1.0, 40.0, "centre delay in milliseconds";
    VOICES = "voices", 4.0, 1.0, 8.0, "number of copies, fades smoothly";
    SPREAD = "spread", 0.85, 0.0, 1.0, "stereo width of the copies";
    FEEDBACK = "feedback", 0.0, -0.9, 0.9, "resonance; negative sounds hollow";
    WARMTH = "warmth", 0.3, 0.0, 1.0, "bucket-brigade saturation";
    TONE = "tone", 9000.0, 1000.0, 20_000.0, "high cut of the copies in Hz";
    LOW_CUT = "low cut", 90.0, 20.0, 1000.0, "keeps the bass solid: lows below this (Hz) stay dry";
    MIX = "mix", 0.5, 0.0, 1.0, "dry to wet";
}

const VOICE: usize = 8;

/// Per-voice LFO speed relative to `rate`: close enough to feel like one
/// movement, different enough never to line up again.
const SPEED: [f32; VOICE] = [1.0, 1.07, 0.93, 1.13, 0.89, 1.19, 0.83, 1.27];
/// Stereo seats, outermost first so that few voices are already wide.
const SEAT: [f32; VOICE] = [-1.0, 1.0, -0.45, 0.45, 0.75, -0.75, 0.15, -0.15];

struct Chorus {
    sr: f32,
    rings: [Ring; 2],
    phase: [f32; VOICE],
    /// Delay in samples per voice.
    delay: Ramp<VOICE>,
    gain: [Ramp<VOICE>; 2],
    centre: f32,
    before: Svf,
    after: Svf,
    low: Svf,
    back: Frame,
}

fn start_phase(i: usize) -> f32 {
    (i as f32 * 0.618_034).fract()
}

impl Fx<N> for Chorus {
    const MIX: Option<usize> = Some(MIX);
    fn new(c: &MakeCtx, _: &Config) -> Self {
        let sr = c.sample_rate;
        let ring = || Ring::seconds(0.09, sr);
        Self {
            sr,
            rings: [ring(), ring()],
            phase: std::array::from_fn(start_phase),
            delay: Ramp::new(),
            gain: [Ramp::new(), Ramp::new()],
            centre: -1.0,
            before: Svf::default(),
            after: Svf::default(),
            low: Svf::default(),
            back: [0.0; 2],
        }
    }

    fn update(&mut self, c: &Ctl<N>) {
        // Moving the centre is a tape-like glide of its own.
        let k = period_coef(0.08, self.sr);
        let t = c.target(DELAY);
        self.centre = if self.centre < 0.0 { t } else { self.centre + (t - self.centre) * k };

        // Depth is a pitch deviation, so slow rates need larger sweeps; the
        // sweep is limited by the centre delay.
        let sweep = (c.v[DEPTH] * 5.0 / (0.35 + c.v[RATE])).min(8.0).min(0.92 * self.centre);
        let mut delay = [0.0; VOICE];
        let mut gain = [[0.0; VOICE]; 2];
        let mut power = 0.0;
        for i in 0..VOICE {
            let p = &mut self.phase[i];
            *p = (*p + c.v[RATE] * SPEED[i] * PERIOD as f32 / self.sr).fract();
            // A sine with a little third harmonic: rounder than a triangle,
            // steadier detune than a plain sine.
            let lfo = 1.08 * sin2pi(*p) - 0.08 * sin2pi(3.0 * *p);
            let stagger = 1.0 + 0.06 * i as f32;
            delay[i] = ((self.centre * stagger + sweep * lfo) * 0.001 * self.sr).max(2.0);
            let on = (c.v[VOICES] - i as f32).clamp(0.0, 1.0);
            let pan = 0.125 + 0.125 * SEAT[i] * c.v[SPREAD];
            gain[0][i] = on * sin2pi(0.25 - pan);
            gain[1][i] = on * sin2pi(pan);
            power += on * on;
        }
        let norm = 1.35 / power.max(1.0).sqrt();
        gain.iter_mut().flatten().for_each(|g| *g *= norm);
        self.delay.aim(&delay);
        self.gain[0].aim(&gain[0]);
        self.gain[1].aim(&gain[1]);
        self.before.set((c.v[TONE] * 1.3).min(0.45 * self.sr), BUTTERWORTH, self.sr);
        self.after.set(c.v[TONE], BUTTERWORTH, self.sr);
        self.low.set(c.v[LOW_CUT], BUTTERWORTH, self.sr);
    }

    fn run(&mut self, c: &mut Ctl<N>, x: &[Frame], y: &mut [Frame]) {
        for (x, y) in x.iter().zip(y) {
            c.tick();
            self.delay.tick();
            self.gain[0].tick();
            self.gain[1].tick();
            let input = self.before.low(self.low.high(*x));
            let g = 0.3 + 1.7 * c.v[WARMTH];
            let fb = c.v[FEEDBACK];
            for i in 0..2 {
                // Unity for small signals whatever the warmth.
                self.rings[i].push(tanh(g * (input[i] + fb * self.back[i])) / g);
            }
            let mut wet = [0.0; 2];
            for (i, d) in self.delay.v.iter().enumerate() {
                let g = [self.gain[0].v[i], self.gain[1].v[i]];
                if g[0] + g[1] > 1e-4 {
                    // Mostly its own side, some of the other, so that wide
                    // material still gets voices everywhere.
                    let (l, r) = (self.rings[0].read(*d as f64), self.rings[1].read(*d as f64));
                    wet[0] += g[0] * (0.8 * l + 0.2 * r);
                    wet[1] += g[1] * (0.8 * r + 0.2 * l);
                }
            }
            let first = self.delay.v[0] as f64;
            self.back = [self.rings[0].read(first), self.rings[1].read(first)];
            *y = blend(*x, self.after.low(wet), c.v[MIX]);
        }
    }

    fn rest(&mut self, c: &Ctl<N>) {
        for (p, speed) in self.phase.iter_mut().zip(SPEED) {
            *p = (*p + c.v[RATE] * speed * PERIOD as f32 / self.sr).fract();
        }
    }

    fn forget(&mut self) {
        let phase = self.phase;
        self.reset();
        self.phase = phase;
    }

    fn reset(&mut self) {
        self.rings.iter_mut().for_each(Ring::clear);
        self.phase = std::array::from_fn(start_phase);
        self.delay = Ramp::new();
        self.gain = [Ramp::new(), Ramp::new()];
        self.centre = -1.0;
        self.before.clear();
        self.after.clear();
        self.low.clear();
        self.back = [0.0; 2];
    }

    fn telemetry(&self, out: &mut [f32]) -> usize {
        fill(out, &self.delay.v.map(|d| d * 1000.0 / self.sr))
    }
}
